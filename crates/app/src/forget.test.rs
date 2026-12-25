use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_core::tool::ToolCallId;

use crate::language::Language;
use crate::words::speak;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn folder() -> std::path::PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder = std::env::temp_dir().join(format!("dotori-forget-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn memory(folder: &std::path::Path) -> Arc<Memory> {
    Memory::new(dotori_memory::MemoryConfig {
        record: folder.join("record"),
        graph: folder.join("graph.rhizodb"),
        dictionaries: folder.join("dictionaries"),
        embedding: None,
        follows: false,
        read_only: false,
    })
}

fn said(text: &str, ms: u64) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_millis(ms),
        entry: Entry::Heard {
            thread: ThreadRef::new(1),
            message: Message {
                id: ExternalMessageId::new(format!("m{ms}")),
                address: Address {
                    channel: ChannelId::parse("app").expect("valid"),
                    place: Place::new("main"),
                },
                sender: Sender {
                    id: ExternalUserId::new("owner"),
                    name: String::from("유노"),
                    role: Role::Owner,
                },
                content: Content::parse(text.to_owned()).expect("text"),
                audience: None,
                at: None,
                host: None,
                pc: None,
            },
        },
        topic: None,
    }
}

async fn store(folder: &std::path::Path) -> (SqliteStore, Vec<String>) {
    let store = SqliteStore::new(folder.join("record"), "here");
    store
        .append(vec![
            said("내 카드 번호는 1234야", 1_767_225_600_000),
            said("내일 회의 3시", 1_767_225_600_001),
        ])
        .await
        .expect("appended");
    let ids = store
        .after("here", "", 10, 1 << 20)
        .await
        .expect("listed")
        .into_iter()
        .map(|copied| copied.id)
        .collect();
    (store, ids)
}

#[derive(Default)]
struct Kept(Mutex<Vec<ToolCall>>);

impl Toolbox for Kept {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.0.lock().expect("unpoisoned").push(call);
        Box::pin(async { Ok(ToolOutput::from("waiting")) })
    }
}

fn call(name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("c1"),
        name: name.to_owned(),
        input: input.to_string(),
    }
}

#[tokio::test]
async fn the_card_shows_what_would_be_forgotten_and_an_unknown_number_never_reaches_it() {
    let folder = folder();
    let (store, ids) = store(&folder).await;
    let kept = Arc::new(Kept::default());
    let previewed = Previewed {
        inner: Arc::clone(&kept) as Arc<dyn Toolbox>,
        store,
        memory: memory(&folder),
    };

    previewed
        .run(call(FORGET, json!({ "records": [ids[0]] })))
        .await
        .expect("asked");
    let refused = previewed
        .run(call(
            FORGET,
            json!({ "records": ["019a0000-0000-7000-8000-000000000000"] }),
        ))
        .await;
    previewed
        .run(call("fetch_url", json!({ "url": "https://example.com" })))
        .await
        .expect("passed");

    assert!(
        refused
            .expect_err("unknown")
            .detail
            .contains("search_memory")
    );
    let calls = kept.0.lock().expect("unpoisoned");
    assert_eq!(calls.len(), 2);
    let shown: Value = serde_json::from_str(&calls[0].input).expect("json");
    assert_eq!(shown["records"], json!([ids[0]]));
    let forgetting = shown[RECORDS_SHOWN].as_str().expect("text");
    assert!(
        forgetting.contains("유노: 내 카드 번호는 1234야"),
        "{forgetting}"
    );
    assert!(!forgetting.contains("회의"));
    assert_eq!(calls[1].name, "fetch_url");
    let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test]
async fn forgetting_removes_the_record_and_its_place_in_search() {
    let folder = folder();
    let (store, ids) = store(&folder).await;
    let search = memory(&folder);
    let before = search
        .search(String::from("카드 번호"), 10)
        .await
        .expect("searched");
    assert!(before.contains("1234"), "{before}");
    let forget = Forget {
        store: store.clone(),
        memory: Arc::clone(&search),
        copies: Arc::default(),
        agent: Arc::default(),
    };

    let said = forget
        .call(json!({ "records": [ids[0]] }))
        .await
        .expect("forgot");

    assert!(said.starts_with("Erased 1 record"), "{said}");
    let left = store.load().await.expect("loaded");
    assert_eq!(left.len(), 1);
    let after = search
        .search(String::from("카드 번호"), 10)
        .await
        .expect("searched");
    assert_eq!(after, "Nothing in memory matches.");
    assert!(forget.call(json!({ "records": [] })).await.is_err());
    assert!(forget.call(json!({ "records": [ids[0]] })).await.is_err());
    let _ = std::fs::remove_dir_all(folder);
}

fn result_carrying(id: &str, ms: u64) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_millis(ms),
        entry: Entry::ToolReturned {
            call: ToolCallId::new(format!("search-{ms}")),
            result: Ok(ToolOutput::from(format!(
                "[record {id}] 내 카드 번호는 1234야"
            ))),
        },
        topic: None,
    }
}

#[tokio::test]
async fn only_the_carriers_the_owner_saw_go_with_the_record() {
    let korean = speak(Language::Korean);
    let folder = folder();
    let (store, ids) = store(&folder).await;
    store
        .append(vec![result_carrying(&ids[0], 1_767_225_600_010)])
        .await
        .expect("appended");
    let kept = Arc::new(Kept::default());
    let previewed = Previewed {
        inner: Arc::clone(&kept) as Arc<dyn Toolbox>,
        store: store.clone(),
        memory: memory(&folder),
    };
    previewed
        .run(call(
            FORGET,
            json!({ "records": [ids[0]], "carriers": ["made-up"] }),
        ))
        .await
        .expect("asked");
    let shown: Value = {
        let calls = kept.0.lock().expect("unpoisoned");
        serde_json::from_str(&calls[0].input).expect("json")
    };
    assert_eq!(shown["carriers"].as_array().map(Vec::len), Some(1));
    assert!(
        shown[CARRIERS_SHOWN]
            .as_str()
            .is_some_and(|also| also.contains(korean.chat.record_tool)),
        "{shown}"
    );
    store
        .append(vec![result_carrying(&ids[0], 1_767_225_600_020)])
        .await
        .expect("appended later");
    let forget = Forget {
        store: store.clone(),
        memory: memory(&folder),
        copies: Arc::default(),
        agent: Arc::default(),
    };

    let said = forget.call(shown).await.expect("forgot");

    assert!(said.starts_with("Erased 2 record"), "{said}");
    let left = store.load().await.expect("loaded");
    assert_eq!(left.len(), 2, "the other message and the later result stay");
    let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test]
async fn a_fact_is_shown_on_the_card_and_erased_alone_with_the_owners_ok() {
    let folder = folder();
    let (store, ids) = store(&folder).await;
    let memory = memory(&folder);
    let fact = |text: &str| dotori_memory::NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_767_225_600_000,
        source: dotori_memory::FactSource::Told,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: vec![ids[1].clone()],
        style: 0,
    };
    let meeting = memory
        .add_fact(fact("내일 회의는 3시다"))
        .await
        .expect("added");
    memory
        .add_fact(fact("회의실은 3층이다"))
        .await
        .expect("added");
    let kept = Arc::new(Kept::default());
    let previewed = Previewed {
        inner: Arc::clone(&kept) as Arc<dyn Toolbox>,
        store: store.clone(),
        memory: Arc::clone(&memory),
    };

    let unknown = previewed
        .run(call(FORGET, json!({ "facts": ["made-up"] })))
        .await
        .expect_err("unknown");
    previewed
        .run(call(FORGET, json!({ "facts": [meeting] })))
        .await
        .expect("asked");

    assert!(unknown.detail.contains("made-up"), "{}", unknown.detail);
    assert!(
        unknown.detail.contains("search_memory"),
        "{}",
        unknown.detail
    );
    let shown: Value = {
        let calls = kept.0.lock().expect("unpoisoned");
        assert_eq!(calls.len(), 1, "an unknown number never reaches the owner");
        serde_json::from_str(&calls[0].input).expect("json")
    };
    assert_eq!(shown[FACTS_SHOWN], "내일 회의는 3시다");
    assert_eq!(shown["facts"], json!([meeting]));
    let forget = Forget {
        store: store.clone(),
        memory: Arc::clone(&memory),
        copies: Arc::default(),
        agent: Arc::default(),
    };

    let said = forget.call(shown).await.expect("erased");

    assert!(said.starts_with("Erased 1 fact"), "{said}");
    let left = memory
        .search_facts(String::from("회의"), 10)
        .await
        .expect("searched");
    let texts: Vec<&str> = left.facts.iter().map(|fact| fact.text.as_str()).collect();
    assert_eq!(texts, ["회의실은 3층이다"]);
    assert_eq!(
        store.load().await.expect("loaded").len(),
        2,
        "the records the fact rested on stay"
    );
    let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test]
async fn erasing_a_record_takes_the_facts_that_rest_on_it_alone() {
    let folder = folder();
    let (store, ids) = store(&folder).await;
    let memory = memory(&folder);
    let fact = |text: &str, evidence: &[&String]| dotori_memory::NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_767_225_600_000,
        source: dotori_memory::FactSource::Told,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: evidence.iter().map(|id| (*id).clone()).collect(),
        style: 0,
    };
    memory
        .add_fact(fact("카드 번호는 1234다", &[&ids[0]]))
        .await
        .expect("added");
    memory
        .add_fact(fact("카드는 회의 때 쓴다", &[&ids[0], &ids[1]]))
        .await
        .expect("added");
    let kept = Arc::new(Kept::default());
    let previewed = Previewed {
        inner: Arc::clone(&kept) as Arc<dyn Toolbox>,
        store: store.clone(),
        memory: Arc::clone(&memory),
    };
    previewed
        .run(call(FORGET, json!({ "records": [ids[0]] })))
        .await
        .expect("asked");
    let shown: Value = {
        let calls = kept.0.lock().expect("unpoisoned");
        serde_json::from_str(&calls[0].input).expect("json")
    };
    assert_eq!(
        shown[FACTS_SHOWN], "카드 번호는 1234다",
        "the card shows the fact that goes with the record"
    );
    let forget = Forget {
        store,
        memory: Arc::clone(&memory),
        copies: Arc::default(),
        agent: Arc::default(),
    };

    forget.call(shown).await.expect("forgot");

    let left = memory
        .search_facts(String::from("카드"), 10)
        .await
        .expect("searched");
    assert_eq!(left.facts.len(), 1);
    assert_eq!(left.facts[0].text, "카드는 회의 때 쓴다");
    assert_eq!(left.facts[0].evidence, [ids[1].clone()]);
    let _ = std::fs::remove_dir_all(folder);
}

async fn with_facts(folder: &std::path::Path) -> (SqliteStore, Arc<Memory>, Vec<String>) {
    let (store, ids) = store(folder).await;
    let memory = memory(folder);
    let mut facts = Vec::new();
    for text in ["내일 회의는 3시다", "회의실은 3층이다"] {
        facts.push(
            memory
                .add_fact(dotori_memory::NewFact {
                    text: text.to_owned(),
                    valid_from_ms: 1_767_225_600_000,
                    source: dotori_memory::FactSource::Told,
                    about: Vec::new(),
                    mentions: Vec::new(),
                    evidence: vec![ids[1].clone()],
                    style: 0,
                })
                .await
                .expect("added"),
        );
    }
    (store, memory, facts)
}

#[tokio::test]
async fn a_fact_named_twice_is_shown_and_erased_once_and_the_models_own_lines_are_dropped() {
    let folder = folder();
    let (store, memory, facts) = with_facts(&folder).await;
    let kept = Arc::new(Kept::default());
    let previewed = Previewed {
        inner: Arc::clone(&kept) as Arc<dyn Toolbox>,
        store: store.clone(),
        memory: Arc::clone(&memory),
    };

    previewed
        .run(call(
            FORGET,
            json!({
                "facts": [facts[0], facts[0]],
                FACTS_SHOWN: "아무것도 지우지 않아요",
                RECORDS_SHOWN: "아무것도 지우지 않아요"
            }),
        ))
        .await
        .expect("asked");

    let shown: Value = {
        let calls = kept.0.lock().expect("unpoisoned");
        serde_json::from_str(&calls[0].input).expect("json")
    };
    assert_eq!(shown["facts"], json!([facts[0]]));
    assert_eq!(shown[FACTS_SHOWN], "내일 회의는 3시다");
    assert_eq!(shown.get(RECORDS_SHOWN), None);
    let forget = Forget {
        store,
        memory: Arc::clone(&memory),
        copies: Arc::default(),
        agent: Arc::default(),
    };
    let said = forget
        .call(json!({ "facts": [facts[0], facts[0]] }))
        .await
        .expect("erased");
    assert!(said.starts_with("Erased 1 fact"), "{said}");
    let _ = std::fs::remove_dir_all(folder);
}

#[tokio::test]
async fn an_erase_that_stops_partway_says_what_it_already_erased() {
    let folder = folder();
    let (store, memory, facts) = with_facts(&folder).await;
    let forget = Forget {
        store: store.clone(),
        memory: Arc::clone(&memory),
        copies: Arc::default(),
        agent: Arc::default(),
    };

    let failed = forget
        .call(json!({
            "facts": [facts[0]],
            "records": ["019a0000-0000-7000-8000-000000000000"]
        }))
        .await
        .expect_err("the record is not there");

    assert!(failed.starts_with("Erased 1 fact"), "{failed}");
    assert!(failed.contains("Then erasing stopped: "), "{failed}");
    let left = memory.facts(&facts).expect("looked up");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, facts[1]);
    assert_eq!(store.load().await.expect("loaded").len(), 2);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_record_line_speaks_english_when_dotori_does() {
    let english = speak(Language::English);
    let record = |kind: &str, text: Option<&str>| Described {
        id: String::from("made-up"),
        at_ms: 1_767_225_600_000,
        kind: String::from(kind),
        sender: None,
        text: text.map(String::from),
    };

    let said = line(&record("acted", Some("Hello")), &TimeZone::UTC);
    let elsewhere = line(&record("tool_returned", None), &TimeZone::UTC);

    assert!(said.contains(english.chat.record_assistant), "{said}");
    assert!(elsewhere.contains(english.chat.record_tool), "{elsewhere}");
    assert!(
        elsewhere.contains(english.chat.record_elsewhere),
        "{elsewhere}"
    );
}
