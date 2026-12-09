use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::tool::basic::BasicTools;
use dotori_connectors::tool::basic::WithBasic;
use dotori_connectors::tool::document::Documents;
use dotori_connectors::tool::document::Parser;
use dotori_core::BoxFuture;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use serde_json::Value;
use serde_json::json;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<String, ToolError>> {
        Box::pin(async move {
            Err(ToolError {
                detail: format!("no {}", call.name),
            })
        })
    }
}

struct Place {
    folder: PathBuf,
}

impl Place {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let folder =
            std::env::temp_dir().join(format!("dotori-read-document-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("work")).expect("made");
        Self { folder }
    }

    fn with(&self, name: &str, bytes: &[u8]) -> &Self {
        std::fs::write(self.folder.join("work").join(name), bytes).expect("written");
        self
    }

    fn cache(&self) -> PathBuf {
        self.folder.join("documents.sqlite3")
    }

    fn tools(&self, parser: Parser) -> WithBasic {
        WithBasic {
            basic: BasicTools {
                folder: self.folder.join("work"),
                limit: Duration::from_secs(10),
                hidden_env: Vec::new(),
                private: None,
                sandbox: None,
                documents: Some(Documents {
                    cache: self.cache(),
                    parser,
                }),
            },
            rest: Arc::new(Nothing),
        }
    }

    fn kept(&self) -> Vec<u32> {
        let connection = rusqlite::Connection::open(self.cache()).expect("opened");
        connection
            .prepare("SELECT n FROM pages ORDER BY n")
            .expect("prepared")
            .query_map([], |row| row.get(0))
            .expect("queried")
            .collect::<Result<_, _>>()
            .expect("read")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn dotori() -> Parser {
    Parser {
        program: PathBuf::from(env!("CARGO_BIN_EXE_dotori")),
        args: vec![String::from("document")],
        limit: Duration::from_secs(60),
        memory: dotori_document::MEMORY,
    }
}

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../document/fixtures")
        .join(name);
    std::fs::read(path).expect("fixture")
}

async fn call(tools: &WithBasic, name: &str, input: Value) -> Result<String, String> {
    tools
        .run(ToolCall {
            id: ToolCallId::new("c"),
            name: name.to_owned(),
            input: input.to_string(),
        })
        .await
        .map_err(|error| error.detail)
}

#[tokio::test]
async fn a_pdf_is_parsed_only_as_far_as_the_read_goes_and_kept() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let tools = place.tools(dotori());
    let second = call(
        &tools,
        "read_document",
        json!({ "path": "three.pdf", "page": 2, "limit": 3 }),
    )
    .await
    .expect("read");
    assert!(second.starts_with("--- 2쪽 ---\n# Part 2\n"), "{second}");
    assert!(
        second.ends_with("(3 pages in all; read on with page 2, offset 4)\n"),
        "{second}"
    );
    assert_eq!(place.kept(), [2]);
    let whole = call(&tools, "read_document", json!({ "path": "three.pdf" }))
        .await
        .expect("read");
    assert!(whole.contains("--- 3쪽 ---\n# Part 3"), "{whole}");
    assert!(whole.ends_with("(the end; 3 pages in all)\n"), "{whole}");
    assert_eq!(place.kept(), [1, 2, 3]);
}

#[tokio::test]
async fn pages_read_before_come_from_the_cache_without_the_parser() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let first = call(
        &place.tools(dotori()),
        "read_document",
        json!({ "path": "three.pdf" }),
    )
    .await
    .expect("read");
    let mut gone = dotori();
    gone.program = place.folder.join("no-such-parser");
    let again = call(
        &place.tools(gone),
        "read_document",
        json!({ "path": "three.pdf" }),
    )
    .await
    .expect("read from the cache");
    assert_eq!(first, again);
}

#[tokio::test]
async fn a_docx_is_read_whole_and_every_page_is_kept() {
    let place = Place::new();
    place.with("pages.docx", &fixture("pages.docx"));
    let tools = place.tools(dotori());
    let read = call(
        &tools,
        "read_document",
        json!({ "path": "pages.docx", "limit": 1 }),
    )
    .await
    .expect("read");
    assert_eq!(
        read,
        "--- 1쪽 ---\n# Notice\n(2 pages in all; read on with page 1, offset 2)\n"
    );
    assert_eq!(place.kept(), [1, 2]);
    let second = call(
        &tools,
        "read_document",
        json!({ "path": "pages.docx", "page": 2 }),
    )
    .await
    .expect("read");
    assert_eq!(
        second,
        "--- 2쪽 ---\nThe second page.\n\nAnother line.\n(the end; 2 pages in all)\n"
    );
}

#[tokio::test]
async fn a_document_without_text_says_so() {
    let place = Place::new();
    place.with("blank.pdf", &fixture("blank.pdf"));
    let read = call(
        &place.tools(dotori()),
        "read_document",
        json!({ "path": "blank.pdf" }),
    )
    .await
    .expect("read");
    assert!(read.contains("has no text in its 1 page"), "{read}");
}

#[tokio::test]
async fn files_that_are_not_documents_are_named_and_not_parsed() {
    let place = Place::new();
    place
        .with("old.doc", &fixture("old.doc"))
        .with("notes.txt", b"plain text")
        .with("named.pdf", b"plain text in a file called a PDF");
    let tools = place.tools(dotori());
    let old = call(&tools, "read_document", json!({ "path": "old.doc" }))
        .await
        .expect_err("refused");
    assert!(old.contains("an old Word document (DOC)"), "{old}");
    for text in ["notes.txt", "named.pdf"] {
        let refused = call(&tools, "read_document", json!({ "path": text }))
            .await
            .expect_err("refused");
        assert!(
            refused.contains("read a text file with read_file"),
            "{refused}"
        );
    }
    assert!(!place.cache().exists());
}

#[tokio::test]
async fn read_file_points_a_document_to_read_document() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let refused = call(
        &place.tools(dotori()),
        "read_file",
        json!({ "path": "three.pdf" }),
    )
    .await
    .expect_err("refused");
    assert!(
        refused.ends_with("is a PDF document, not a text file; read it with read_document"),
        "{refused}"
    );
}

#[tokio::test]
async fn a_parser_past_its_memory_ends_and_the_read_fails() {
    let place = Place::new();
    let mut big = b"%PDF-1.7\n".to_vec();
    big.resize(48 * 1024 * 1024, b' ');
    place.with("big.pdf", &big);
    let mut small = dotori();
    small.memory = 16 * 1024 * 1024;
    let failed = call(
        &place.tools(small),
        "read_document",
        json!({ "path": "big.pdf" }),
    )
    .await
    .expect_err("failed");
    assert!(
        failed.contains("more memory than reading a document may take"),
        "{failed}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_parser_that_runs_too_long_is_stopped() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let slow = Parser {
        program: PathBuf::from("/bin/sh"),
        args: vec![String::from("-c"), String::from("sleep 30")],
        limit: Duration::from_millis(300),
        memory: dotori_document::MEMORY,
    };
    let started = std::time::Instant::now();
    let failed = call(
        &place.tools(slow),
        "read_document",
        json!({ "path": "three.pdf" }),
    )
    .await
    .expect_err("failed");
    assert!(failed.contains("took longer than 300ms"), "{failed}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn the_parser_does_not_start_without_its_memory_cap() {
    let status = Command::new(env!("CARGO_BIN_EXE_dotori"))
        .arg("document")
        .env_remove("MIMALLOC_RESERVE_OS_MEMORY")
        .env_remove("MIMALLOC_DISALLOW_OS_ALLOC")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("ran");
    assert!(!status.success());
}
