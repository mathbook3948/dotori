use std::io::Write;
use std::path::Path;
use std::time::SystemTime;

use dotori_connectors::tool::basic::READ_FILE;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place as MessagePlace;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::Told;
use dotori_core::tool::Toolbox;
use dotori_document::received;
use dotori_document::received::Partial;
use dotori_mcp::browser::UPLOAD;

use super::*;
use crate::pc_tools::tests::Pc;
use crate::pc_tools::tests::call;
use crate::pc_tools::tests::office_and_home;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really";

fn on(pc: Option<&str>, path: &Path) -> Named {
    Named {
        path: path.to_string_lossy().into_owned(),
        pc: pc.map(str::to_owned),
    }
}

fn heard(files: Vec<Attachment>) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new("m1"),
            address: Address {
                channel: ChannelId::parse("app").expect("a channel"),
                place: MessagePlace::new("owner"),
            },
            sender: Sender {
                id: ExternalUserId::new("owner"),
                name: String::from("Owner"),
                role: Role::Owner,
            },
            content: Content::with_attachments("look", files).expect("files"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
    }
}

fn request(conversation: Vec<Entry>) -> ModelRequest {
    ModelRequest {
        conversation,
        tools: Vec::new(),
        context: None,
        attached: Vec::new(),
        time_zone: None,
        topic: None,
        files: FilesHere::default(),
    }
}

fn told(error: ToolError) -> String {
    Told::from(error).text()
}

fn write(pc: &Pc, name: &str, bytes: &[u8]) -> PathBuf {
    let path = pc.folder.join(name);
    std::fs::write(&path, bytes).expect("written");
    path
}

#[tokio::test]
async fn a_file_goes_from_the_pc_it_is_on_to_the_one_that_needs_it() {
    let (office, home) = office_and_home("bring", false).await;
    let report = write(&office, "report.pdf", b"%PDF office");
    let note = write(&home, "note.txt", b"home");

    let unsaid = home.tools.bring(on(None, &report), None).await;
    assert!(told(unsaid.expect_err("no PC is named")).contains("bring-office"));

    let brought = home
        .tools
        .bring(on(Some("bring-office"), &report), None)
        .await
        .expect("brought");
    assert_eq!(brought.pc, None);
    assert_ne!(Path::new(&brought.path), report);
    assert_eq!(std::fs::read(&brought.path).expect("here"), b"%PDF office");

    let sent = home
        .tools
        .bring(on(Some("bring-home"), &note), Some(&office.linked.own))
        .await
        .expect("kept there");
    assert!(Path::new(&sent.path).starts_with(&office.folder));
    assert_eq!(std::fs::read(&sent.path).expect("there"), b"home");

    let there = home
        .tools
        .bring(on(Some("bring-office"), &report), Some(&office.linked.own))
        .await
        .expect("there already");
    assert_eq!(Path::new(&there.path), report);
    assert_eq!(there.pc.as_deref(), Some("bring-office"));
}

#[tokio::test]
async fn a_file_that_is_not_there_says_which_pc_was_looked_on() {
    let (office, home) = office_and_home("gone", false).await;
    let report = write(&office, "report.pdf", b"%PDF");

    let gone = home.folder.join("report.pdf");
    let here = home.tools.look_at(on(Some("gone-home"), &gone)).await;
    let here = told(here.expect_err("it is on the office PC"));
    assert!(here.contains("on gone-home"), "{here}");
    assert!(here.contains("gone-office"), "{here}");

    let found = home.tools.look_at(on(Some("GONE-OFFICE"), &report)).await;
    let found = found.expect("found there");
    assert_eq!((found.pc.as_deref(), found.size), (Some("gone-office"), 4));
}

#[tokio::test]
async fn an_upload_names_its_files_where_the_browser_is() {
    let (office, home) = office_and_home("upload", false).await;
    let report = write(&office, "report.pdf", b"%PDF");
    let upload = |file: Value| call(UPLOAD, json!({ "site": "example.com", "files": [file] }));
    let path = report.to_string_lossy();

    assert!(home.tools.refuses_files(&upload(json!(path))).is_some());
    assert!(
        home.tools
            .refuses_files(&upload(json!({ "path": path, "pc": "Attic" })))
            .is_some()
    );
    let named = upload(json!({ "path": path, "pc": "upload-office" }));
    assert!(home.tools.refuses_files(&named).is_none());

    let here = home
        .tools
        .with_files_on(None, named)
        .await
        .expect("brought");
    let input: Value = serde_json::from_str(&here.input).expect("JSON");
    let kept = input["files"][0].as_str().expect("a path");
    assert_eq!(std::fs::read(kept).expect("here"), b"%PDF");
    assert_eq!(input["site"], "example.com");
}

#[tokio::test]
async fn the_model_sees_where_each_file_is_and_a_picture_of_another_pc() {
    let (office, home) = office_and_home("seen", false).await;
    let shot = write(&office, "shot.png", PNG);
    let note = write(&home, "note.txt", b"home");
    let mut picture = attachment::describe(&shot).expect("a file");
    picture.pc = Some(String::from("seen-office"));
    let note = attachment::describe(&note).expect("a file");
    let mut request = request(vec![heard(vec![picture, note])]);

    home.tools.place_files(&mut request, Room::DEFAULT).await;

    let pcs: Vec<_> = files_of(&request.conversation[0])
        .iter()
        .map(|file| file.pc.as_deref())
        .collect();
    assert_eq!(pcs, [Some("seen-office"), Some("seen-home")]);
    assert_eq!(request.files.pc.as_deref(), Some("seen-home"));
    let [copy] = request.files.copies.as_slice() else {
        panic!("one copy: {:?}", request.files.copies);
    };
    assert_eq!(copy.pc, "seen-office");
    assert_eq!(std::fs::read(&copy.here).expect("here"), PNG);
}

struct Kept(Vec<Marked>);

impl RecordStore for Kept {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        Box::pin(async { panic!("only the marked records are read") })
    }

    fn load_marked(&self) -> BoxFuture<'_, Result<Vec<Marked>, RecordError>> {
        Box::pin(async { Ok(self.0.clone()) })
    }

    fn append(&self, _: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn a_file_in_a_record_of_another_pc_is_on_that_pc() {
    let (office, home) = office_and_home("made", false).await;
    let note = write(&office, "note.txt", b"x");
    let marked = |here, device: &str| Marked {
        record: Record {
            at: SystemTime::now(),
            topic: None,
            entry: heard(vec![attachment::describe(&note).expect("a file")]),
        },
        here,
        device: Some(device.to_owned()),
    };
    let store = WhereMade {
        store: Arc::new(Kept(vec![
            marked(true, "made-home"),
            marked(false, "made-office"),
            marked(false, "unknown"),
        ])),
        hub: Arc::clone(&home.linked.hub),
    };

    let loaded = store.load().await.expect("loaded");

    let pcs: Vec<_> = loaded
        .iter()
        .map(|record| files_of(&record.entry)[0].pc.as_deref())
        .collect();
    assert_eq!(pcs, [None, Some("made-office"), Some(REMOVED)]);
}

fn left_by(run: &str, pc: &Pc, name: &str, bytes: &[u8]) -> PathBuf {
    let mut left = Partial::new(&pc.folder.join("work"), run, name).expect("started");
    left.write_all(bytes).expect("written");
    left.finish(None).expect("kept")
}

#[tokio::test]
async fn a_result_that_only_another_pc_kept_comes_when_it_is_named_here() {
    let (office, home) = office_and_home("moved", false).await;
    left_by("run-1", &office, "shot.png", PNG);
    left_by("run-1", &office, "note.txt", b"from the job");
    let place = |name| {
        received::path(&home.folder.join("work"), "run-1", name).expect("a place for the file")
    };

    let sent = home
        .tools
        .bring(on(Some("moved-home"), &place("shot.png")), None)
        .await
        .expect("brought");
    assert_eq!(Path::new(&sent.path), place("shot.png"));
    assert_eq!(std::fs::read(&sent.path).expect("here"), PNG);

    let note = place("note.txt");
    let read = home
        .main()
        .run(call(READ_FILE, json!({ "pc": "moved-home", "path": note })))
        .await
        .expect("read");
    assert!(read.text.contains("from the job"), "{}", read.text);
}

#[tokio::test]
async fn a_path_that_does_not_work_leads_to_the_file_a_job_left_here() {
    let (_office, home) = office_and_home("lead", false).await;
    let kept = left_by("run-1", &home, "shot.png", PNG);
    let made = Path::new("C:\\Users\\mina\\out\\shot.png");

    for pc in [None, Some("lead-home"), Some("lead-office"), Some("Attic")] {
        let error = home.tools.bring(on(pc, made), None).await;
        let error = told(error.expect_err("it is not there"));
        assert!(error.contains("on lead-home"), "{pc:?}: {error}");
        assert!(error.contains(&*kept.to_string_lossy()), "{pc:?}: {error}");
        let upload = call(
            UPLOAD,
            json!({ "files": [{ "path": made, "pc": pc.unwrap_or_default() }] }),
        );
        if let Some(refused) = home.tools.refuses_files(&upload) {
            assert!(told(refused).contains(&*kept.to_string_lossy()), "{pc:?}");
        }
    }

    let other = Path::new("C:\\Users\\mina\\out\\other.png");
    let error = home.tools.bring(on(Some("lead-home"), other), None).await;
    let error = told(error.expect_err("it is not there"));
    assert!(!error.contains("from a job"), "{error}");
}
