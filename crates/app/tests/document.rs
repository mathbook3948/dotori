#![allow(
    clippy::disallowed_methods,
    reason = "tests start programs as they are, with no window to keep closed"
)]

use std::path::Path;
use std::path::PathBuf;
use std::process::Command;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::sandbox::Sandbox;
use dotori_connectors::tool::basic::BasicTools;
use dotori_connectors::tool::basic::Commands;
use dotori_connectors::tool::basic::Files;
use dotori_connectors::tool::basic::WithBasic;
use dotori_connectors::tool::document::Documents;
use dotori_connectors::tool::document::Parser;
use dotori_connectors::tool::document::ReadDocument;
use dotori_core::BoxFuture;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_reach::Bases;
use dotori_reach::Private;
use dotori_reach::Reach;
use serde_json::Value;
use serde_json::json;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Err(ToolError::new(format!("no {}", call.name))) })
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

    fn reader(&self, parser: Parser) -> ReadDocument {
        ReadDocument {
            files: Files {
                folder: self.folder.join("work"),
                reach: Reach::new(
                    Some(Private {
                        folder: self.folder.clone(),
                        open: self.folder.join("work"),
                    }),
                    &Bases::default(),
                ),
            },
            documents: Documents {
                cache: self.cache(),
                parser,
            },
        }
    }

    fn basic(&self) -> WithBasic {
        WithBasic {
            basic: BasicTools {
                edits: Default::default(),
                folder: self.folder.join("work"),
                limit: Duration::from_secs(10),
                patience: Duration::from_secs(30),
                commands: Commands::default(),
                hidden_env: Vec::new(),
                reach: Reach::new(None, &Bases::default()),
                sandbox: None,
                documents: Documents {
                    cache: self.cache(),
                    parser: dotori(),
                },
                vault: None,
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
        sandbox: None,
    }
}

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../document/fixtures")
        .join(name);
    std::fs::read(path).expect("fixture")
}

async fn ask(reader: &ReadDocument, input: Value) -> Result<String, String> {
    reader.call(input).await
}

async fn call(tools: &WithBasic, name: &str, input: Value) -> Result<String, String> {
    tools
        .run(ToolCall {
            id: ToolCallId::new("c"),
            name: name.to_owned(),
            input: input.to_string(),
        })
        .await
        .map(|output| output.text)
        .map_err(|error| Told::from(error).text())
}

#[tokio::test]
async fn a_pdf_is_parsed_only_as_far_as_the_read_goes_and_kept() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let tools = place.reader(dotori());
    let second = ask(
        &tools,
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
    let whole = ask(&tools, json!({ "path": "three.pdf" }))
        .await
        .expect("read");
    assert!(whole.contains("--- 3쪽 ---\n# Part 3"), "{whole}");
    assert!(whole.ends_with("(the end; 3 pages in all)\n"), "{whole}");
    assert_eq!(place.kept(), [1, 2, 3]);
}

#[tokio::test]
async fn a_scanned_pdf_is_read_and_searched_within_the_parser_limits() {
    let place = Place::new();
    place.with("scanned.pdf", &fixture("scanned.pdf"));
    let reader = place.reader(dotori());
    let read = ask(&reader, json!({ "path": "scanned.pdf" }))
        .await
        .expect("read");
    assert!(read.contains("도서관 이용 안내"), "{read}");
    assert!(read.ends_with("(the end; 2 pages in all)\n"), "{read}");
    assert_eq!(place.kept(), [1, 2]);
    let found = ask(
        &reader,
        json!({ "path": "scanned.pdf", "find": "회의실 예약" }),
    )
    .await
    .expect("found");
    assert!(found.contains("2쪽 "), "{found}");
}

#[tokio::test]
async fn a_document_parses_inside_the_parser_sandbox() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let sandbox = Arc::new(Sandbox::new(&Private {
        folder: place.folder.clone(),
        open: place.folder.join("work"),
    }));
    if !matches!(sandbox.ready().await, Ok(Some(_))) {
        eprintln!("skipped: this PC has no sandbox for the parser to run in");
        return;
    }
    let mut confined = dotori();
    confined.sandbox = Some(sandbox);
    let whole = ask(&place.reader(confined), json!({ "path": "three.pdf" }))
        .await
        .expect("read");
    assert!(whole.contains("--- 3쪽 ---\n# Part 3"), "{whole}");
}

#[tokio::test]
async fn pages_read_before_come_from_the_cache_without_the_parser() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let first = ask(&place.reader(dotori()), json!({ "path": "three.pdf" }))
        .await
        .expect("read");
    let mut gone = dotori();
    gone.program = place.folder.join("no-such-parser");
    let again = ask(&place.reader(gone), json!({ "path": "three.pdf" }))
        .await
        .expect("read from the cache");
    assert_eq!(first, again);
}

#[tokio::test]
async fn a_docx_is_read_whole_and_every_page_is_kept() {
    let place = Place::new();
    place.with("pages.docx", &fixture("pages.docx"));
    let tools = place.reader(dotori());
    let read = ask(&tools, json!({ "path": "pages.docx", "limit": 1 }))
        .await
        .expect("read");
    assert_eq!(
        read,
        "--- 1쪽 ---\n# Notice\n(2 pages in all; read on with page 1, offset 2)\n"
    );
    assert_eq!(place.kept(), [1, 2]);
    let second = ask(&tools, json!({ "path": "pages.docx", "page": 2 }))
        .await
        .expect("read");
    assert_eq!(
        second,
        "--- 2쪽 ---\nThe second page.\n\nAnother line.\n(the end; 2 pages in all)\n"
    );
}

#[tokio::test]
async fn a_doc_is_read_whole_like_a_docx() {
    let place = Place::new();
    place.with("pages.doc", &fixture("pages.doc"));
    let tools = place.reader(dotori());
    let read = ask(&tools, json!({ "path": "pages.doc", "limit": 1 }))
        .await
        .expect("read");
    assert_eq!(
        read,
        "--- 1쪽 ---\n# Notice\n(2 pages in all; read on with page 1, offset 2)\n"
    );
    assert_eq!(place.kept(), [1, 2]);
    let second = ask(&tools, json!({ "path": "pages.doc", "page": 2 }))
        .await
        .expect("read");
    assert_eq!(
        second,
        "--- 2쪽 ---\nThe second page.\n\nAnother line.\n(the end; 2 pages in all)\n"
    );
}

#[tokio::test]
async fn an_hwp_and_an_hwpx_are_read_whole() {
    let place = Place::new();
    place
        .with("hello.hwp", &fixture("hello.hwp"))
        .with("sample.hwpx", &fixture("sample.hwpx"));
    let tools = place.reader(dotori());
    let hwp = ask(&tools, json!({ "path": "hello.hwp" }))
        .await
        .expect("read");
    assert_eq!(
        hwp,
        "--- 1쪽 ---\n안녕하세요.\n\n이것은 샘플입니다.\n(the end; 1 page in all)\n"
    );
    let hwpx = ask(&tools, json!({ "path": "sample.hwpx" }))
        .await
        .expect("read");
    assert!(hwpx.contains("우리는  이다."), "{hwpx}");
    let unfilled_click_here_guide = "수학";
    assert!(!hwpx.contains(unfilled_click_here_guide), "{hwpx}");
}

#[tokio::test]
async fn an_hwp_3_document_is_named_and_not_parsed() {
    let place = Place::new();
    place.with(
        "old.hwp",
        b"HWP Document File V3.00 \x1A\x01\x02\x03\x04\x05",
    );
    let refused = ask(&place.reader(dotori()), json!({ "path": "old.hwp" }))
        .await
        .expect_err("refused");
    assert!(
        refused.contains("is an HWP 3 document, and only PDF, DOCX, DOC, HWP, or HWPX documents"),
        "{refused}"
    );
    assert!(!place.cache().exists());
}

#[tokio::test]
async fn a_document_without_text_says_so() {
    let place = Place::new();
    place.with("blank.pdf", &fixture("blank.pdf"));
    let read = ask(&place.reader(dotori()), json!({ "path": "blank.pdf" }))
        .await
        .expect("read");
    assert!(read.contains("has no text in its 1 page"), "{read}");
}

#[tokio::test]
async fn files_that_are_not_documents_are_named_and_not_parsed() {
    let place = Place::new();
    place
        .with("sheet.xls", &fixture("sheet.xls"))
        .with("notes.txt", b"plain text")
        .with("named.pdf", b"plain text in a file called a PDF");
    let tools = place.reader(dotori());
    let sheet = ask(&tools, json!({ "path": "sheet.xls" }))
        .await
        .expect_err("refused");
    assert!(sheet.contains("an old Excel workbook (XLS)"), "{sheet}");
    for text in ["notes.txt", "named.pdf"] {
        let refused = ask(&tools, json!({ "path": text }))
            .await
            .expect_err("refused");
        assert!(
            refused.contains("<next>Read a text file with read_file.</next>"),
            "{refused}"
        );
    }
    assert!(!place.cache().exists());
}

#[tokio::test]
async fn every_kind_of_document_is_read_by_the_basic_tools_whatever_pc_the_call_names() {
    let place = Place::new();
    for name in [
        "three.pdf",
        "pages.docx",
        "pages.doc",
        "hello.hwp",
        "sample.hwpx",
    ] {
        place.with(name, &fixture(name));
        let read = call(
            &place.basic(),
            "read_document",
            json!({ "pc": "desk", "path": name, "limit": 5 }),
        )
        .await
        .expect(name);
        assert!(read.contains("--- 1쪽 ---"), "{name}: {read}");
    }
}

#[tokio::test]
async fn read_file_points_a_document_to_read_document() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let refused = call(&place.basic(), "read_file", json!({ "path": "three.pdf" }))
        .await
        .expect_err("refused");
    assert!(
        refused.ends_with(
            "is a PDF document, not a text file\n<next>Read it with read_document.</next>"
        ),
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
    let failed = ask(&place.reader(small), json!({ "path": "big.pdf" }))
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
        sandbox: None,
    };
    let started = std::time::Instant::now();
    let failed = ask(&place.reader(slow), json!({ "path": "three.pdf" }))
        .await
        .expect_err("failed");
    assert!(failed.contains("took longer than 300ms"), "{failed}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[cfg(unix)]
#[tokio::test]
async fn past_half_its_time_a_read_leaves_the_next_page_to_a_later_read() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let page = "printf 'P\\001\\000\\000\\000\\000\\000\\000\\000x'";
    let slow = Parser {
        program: PathBuf::from("/bin/sh"),
        args: vec![
            String::from("-c"),
            format!(
                "printf 'O\\004\\000\\000\\000\\000\\000\\000\\000\\003\\000\\000\\000'; \
                 sleep 3.1; {page}; {page}; {page}; sleep 30"
            ),
        ],
        limit: Duration::from_secs(6),
        memory: dotori_document::MEMORY,
        sandbox: None,
    };
    let reader = place.reader(slow);
    let first = ask(&reader, json!({ "path": "three.pdf" }))
        .await
        .expect("read");
    assert_eq!(
        first,
        "--- 1쪽 ---\nx\n(3 pages in all; read on with page 2)\n"
    );
    assert_eq!(place.kept(), [1]);
    let next = ask(&reader, json!({ "path": "three.pdf" }))
        .await
        .expect("read");
    assert_eq!(
        next,
        "--- 1쪽 ---\nx\n--- 2쪽 ---\nx\n(3 pages in all; read on with page 3)\n"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_parser_that_answers_what_cannot_be_read_is_stopped_at_once() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let garbled = Parser {
        program: PathBuf::from("/bin/sh"),
        args: vec![
            String::from("-c"),
            String::from("printf 'Z\\000\\000\\000\\000\\000\\000\\000\\000'; sleep 30"),
        ],
        limit: Duration::from_secs(60),
        memory: dotori_document::MEMORY,
        sandbox: None,
    };
    let started = std::time::Instant::now();
    let failed = ask(&place.reader(garbled), json!({ "path": "three.pdf" }))
        .await
        .expect_err("failed");
    assert!(failed.contains("sent what could not be read"), "{failed}");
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

#[tokio::test]
async fn find_searches_every_page_and_names_where_each_match_is() {
    let place = Place::new();
    place.with("three.pdf", &fixture("three.pdf"));
    let reader = place.reader(dotori());
    let found = ask(&reader, json!({ "path": "three.pdf", "find": "Line 2 of" }))
        .await
        .expect("found");
    assert!(
        found.contains("2쪽 ") && found.contains("줄: Line 2 of page 2."),
        "{found}"
    );
    assert!(found.ends_with("(3 matches in 3 pages)\n"), "{found}");
    assert_eq!(place.kept(), [1, 2, 3]);
}
