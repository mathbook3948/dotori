use std::time::Duration;
use std::time::UNIX_EPOCH;

use dotori_core::carried::Room;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::llm::Attached;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_mcp::Tool;
use dotori_memory::FactSource;
use dotori_memory::MemoryConfig;
use dotori_memory::NewFact;
use jiff::tz::TimeZone;
use serde_json::json;
use tokio::time;

use super::*;
use crate::forget::Forget;
use crate::recall::Late;

fn message() -> Message {
    Message {
        id: ExternalMessageId::new("m1"),
        address: Address {
            channel: ChannelId::parse("app").expect("valid"),
            place: Place::new("main"),
        },
        sender: Sender {
            id: ExternalUserId::new("owner"),
            name: String::from("소라"),
            role: Role::Owner,
        },
        content: Content::parse(String::from("커피 주문해 줘")).expect("text"),
        audience: None,
        at: None,
        host: None,
        pc: None,
    }
}

fn recorded(entry: Entry) -> Record {
    Record {
        at: UNIX_EPOCH + Duration::from_millis(1_767_225_600_000),
        entry,
        topic: None,
    }
}

async fn attached(recall: &Recall) -> Vec<Attached> {
    let conversation = [Entry::Heard {
        thread: ThreadRef::new(0),
        message: message(),
    }];
    recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await
}

async fn kinds(store: &SqliteStore) -> Vec<&'static str> {
    store
        .load()
        .await
        .expect("loaded")
        .into_iter()
        .map(|record| match record.entry {
            Entry::Heard { .. } => "heard",
            Entry::Recalled { .. } => "recalled",
            Entry::Summarized { .. } => "summarized",
            _ => "other",
        })
        .collect()
}

#[tokio::test]
async fn an_erased_fact_leaves_the_running_conversation_and_its_summary() {
    let folder = dotori_testing::place("erased");
    let store = SqliteStore::new(folder.join("record"), "here");
    let heard = Entry::Heard {
        thread: ThreadRef::new(0),
        message: message(),
    };
    store.append(vec![recorded(heard)]).await.expect("appended");
    let said = store.after("here", "", 1, 1 << 20).await.expect("read");
    let memory = Memory::new(MemoryConfig {
        record: folder.join("record"),
        graph: folder.join("graph.rhizodb"),
        dictionaries: folder.join("dictionaries"),
        embedding: None,
        follows: false,
        read_only: false,
    });
    let id = memory
        .add_fact(NewFact {
            text: String::from("커피는 아이스로 마신다"),
            valid_from_ms: 1_767_225_600_000,
            source: FactSource::Told,
            about: Vec::new(),
            mentions: Vec::new(),
            evidence: vec![said[0].id.clone()],
            style: 0,
        })
        .await
        .expect("added");
    let found = memory.facts(std::slice::from_ref(&id)).expect("read");
    let recall = Arc::new(Recall::new(
        Arc::new(move |_| {
            let found = found.clone();
            Box::pin(async move { Ok(found) })
        }),
        Arc::new(|| Box::pin(async { Ok(Box::new(()) as Box<dyn Send>) })),
    ));
    follow(
        &memory,
        Holders {
            recall: Arc::clone(&recall),
            store: store.clone(),
            copies: Arc::default(),
            agent: Arc::default(),
        },
    );
    assert!(attached(&recall).await[0].text.contains("아이스"));
    store
        .append(vec![
            recorded(Entry::Recalled {
                message: MessageRef::of(&message()),
                facts: vec![id.clone()],
            }),
            recorded(Entry::Summarized {
                kept: MessageRef::of(&message()),
                text: String::from("커피를 아이스로 마시는 사람과 주문 이야기"),
            }),
        ])
        .await
        .expect("appended");

    Forget {
        store: store.clone(),
        memory: Arc::clone(&memory),
        copies: Arc::default(),
        agent: Arc::default(),
    }
    .call(json!({ "facts": [id] }))
    .await
    .expect("erased");

    assert_eq!(attached(&recall).await, Vec::new());
    time::timeout(Duration::from_secs(10), async {
        while kinds(&store).await != ["heard", "recalled"] {
            time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the summary goes and what was said stays");
}
