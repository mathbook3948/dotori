use std::time::Instant;

use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_memory::FactSource;

use super::*;

const DAY_MS: i64 = 1_767_225_600_000;

fn message(channel: &str, id: &str, text: &str) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new(id),
            address: Address {
                channel: ChannelId::parse(channel).expect("valid"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("u"),
                name: String::from("유노"),
                role: Role::Owner,
            },
            content: Content::parse(text).expect("non-empty"),
            audience: None,
            at: None,
        },
    }
}

fn owner(id: &str, text: &str) -> Entry {
    message("app", id, text)
}

fn said(answered: usize, text: &str) -> Entry {
    Entry::Acted {
        actions: vec![
            Action::UseTool(ToolCall {
                id: ToolCallId::new("t"),
                name: String::from("read_file"),
                input: String::from("{}"),
            }),
            Action::Say {
                thread: ThreadRef::new(0),
                text: text.to_owned(),
                privately: false,
            },
        ],
        answered,
        trace: None,
    }
}

fn fact(id: &str, text: &str) -> FoundFact {
    FoundFact {
        id: id.to_owned(),
        text: text.to_owned(),
        valid_from_ms: DAY_MS,
        valid_to_ms: None,
        source: FactSource::Told,
        created_ms: DAY_MS,
        about: Vec::new(),
        evidence: vec![String::from("r1")],
    }
}

fn reference(id: &str) -> MessageRef {
    MessageRef {
        channel: ChannelId::parse("app").expect("valid"),
        id: ExternalMessageId::new(id),
    }
}

struct Asked {
    queries: Mutex<Vec<String>>,
    facts: Mutex<Result<Vec<FoundFact>, String>>,
}

impl Asked {
    fn answering(facts: Result<Vec<FoundFact>, String>) -> Arc<Self> {
        Arc::new(Self {
            queries: Mutex::default(),
            facts: Mutex::new(facts),
        })
    }

    fn recall(self: &Arc<Self>) -> Recall {
        let asked = Arc::clone(self);
        Recall::new(Arc::new(move |query| {
            asked.queries.lock().expect("unpoisoned").push(query);
            let facts = asked.facts.lock().expect("unpoisoned").clone();
            Box::pin(async move { facts })
        }))
    }

    fn queries(&self) -> Vec<String> {
        self.queries.lock().expect("unpoisoned").clone()
    }

    fn answer(&self, facts: Result<Vec<FoundFact>, String>) {
        *self.facts.lock().expect("unpoisoned") = facts;
    }
}

#[tokio::test]
async fn a_new_message_gets_the_nearest_facts_marked_as_memory() {
    let asked = Asked::answering(Ok(vec![
        fact("f1", "주인은 커피를\n아이스로\u{7}마신다"),
        fact("f2", "주인의 강아지는 보리"),
    ]));
    let recall = asked.recall();

    let attached = recall
        .attach(&[owner("m1", "커피 한 잔 주문해 줘")], &TimeZone::UTC)
        .await;

    assert_eq!(
        attached,
        [Attached {
            message: reference("m1"),
            text: String::from(
                "Related memory (not the owner's words):\n\
                 - [fact f1] since 2026-01-01: 주인은 커피를 아이스로 마신다\n\
                 - [fact f2] since 2026-01-01: 주인의 강아지는 보리"
            ),
        }]
    );
}

#[tokio::test]
async fn the_search_text_is_the_last_few_turns_and_the_message() {
    let asked = Asked::answering(Ok(Vec::new()));
    let recall = asked.recall();
    let conversation = [
        owner("m1", "가장 오래된 말"),
        said(1, "첫 답"),
        owner("m2", "둘째 말"),
        said(3, "둘째\n답"),
        owner("m3", "셋째 말"),
        said(5, "셋째 답"),
        owner("m4", "새 말"),
    ];

    recall.attach(&conversation, &TimeZone::UTC).await;

    assert_eq!(
        asked.queries(),
        ["둘째 말\n둘째 답\n셋째 말\n셋째 답\n새 말"]
    );
}

#[tokio::test]
async fn what_a_message_got_stays_the_same_in_later_requests() {
    let asked = Asked::answering(Ok(vec![fact("f1", "주인은 커피를 아이스로 마신다")]));
    let recall = asked.recall();
    let first = vec![owner("m1", "커피 주문해 줘")];
    let attached = recall.attach(&first, &TimeZone::UTC).await;

    asked.answer(Ok(vec![fact("f2", "주인의 강아지는 보리")]));
    let mut later = first.clone();
    later.extend([
        said(1, "주문했어요"),
        owner("m2", "강아지 산책 시간 알려 줘"),
    ]);
    let again = recall.attach(&later, &TimeZone::UTC).await;

    assert_eq!(asked.queries().len(), 2, "each message is looked up once");
    assert_eq!(again[0], attached[0]);
    assert_eq!(again.len(), 2);
    assert_eq!(again[1].message, reference("m2"));
    assert!(again[1].text.contains("[fact f2]"), "{}", again[1].text);
}

#[tokio::test]
async fn only_messages_get_memory() {
    let asked = Asked::answering(Ok(vec![fact("f1", "주인은 커피를 아이스로 마신다")]));
    let recall = asked.recall();
    let conversation = [
        message(GREETING, "g", "인사해 줘"),
        said(0, "안녕하세요"),
        Entry::ToolReturned {
            call: ToolCallId::new("t"),
            result: Ok(String::from("커피")),
        },
        message(DECISION, "d", "allowed"),
        message("routine", "r1", "커피 주문 시간이에요"),
    ];

    let attached = recall.attach(&conversation, &TimeZone::UTC).await;

    assert_eq!(asked.queries().len(), 1);
    let messages: Vec<&str> = attached
        .iter()
        .map(|attached| attached.message.id.as_str())
        .collect();
    assert_eq!(messages, ["r1"]);
}

#[tokio::test]
async fn messages_read_before_a_restart_are_not_looked_up() {
    let asked = Asked::answering(Ok(vec![fact("f1", "주인은 커피를 아이스로 마신다")]));
    let recall = asked.recall();
    let conversation = [owner("m1", "커피 주문해 줘"), said(1, "주문했어요")];

    let attached = recall.attach(&conversation, &TimeZone::UTC).await;

    assert!(attached.is_empty());
    assert!(asked.queries().is_empty());
}

#[tokio::test]
async fn no_facts_or_a_failed_lookup_attach_nothing_and_keep_it_so() {
    let asked = Asked::answering(Ok(Vec::new()));
    let recall = asked.recall();
    let mut conversation = vec![owner("m1", "커피 주문해 줘")];
    assert!(
        recall
            .attach(&conversation, &TimeZone::UTC)
            .await
            .is_empty()
    );

    asked.answer(Err(String::from("the embedding took too long")));
    conversation.push(owner("m2", "아이스로"));
    assert!(
        recall
            .attach(&conversation, &TimeZone::UTC)
            .await
            .is_empty()
    );

    asked.answer(Ok(vec![fact("f1", "주인은 커피를 아이스로 마신다")]));
    assert!(
        recall
            .attach(&conversation, &TimeZone::UTC)
            .await
            .is_empty()
    );
    assert_eq!(asked.queries().len(), 2);
}

#[tokio::test]
async fn a_lookup_that_takes_too_long_attaches_nothing() {
    let recall = Recall {
        find: Arc::new(|_| Box::pin(std::future::pending())),
        wait: Duration::from_millis(50),
        kept: Mutex::default(),
    };
    let started = Instant::now();

    let attached = recall
        .attach(
            &[owner("m1", "커피 주문해 줘"), owner("m2", "아이스로")],
            &TimeZone::UTC,
        )
        .await;

    assert!(attached.is_empty());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "one wait for all"
    );
}

#[tokio::test]
async fn a_slow_lookup_does_not_keep_memory_from_the_messages_after_it() {
    let recall = Recall {
        find: Arc::new(|query: String| {
            if query.ends_with("느린 질문") {
                Box::pin(std::future::pending())
            } else {
                Box::pin(async {
                    Ok(vec![fact("f1", "주인은 커피를 아이스로 마신다")])
                })
            }
        }),
        wait: Duration::from_millis(50),
        kept: Mutex::default(),
    };

    let attached = recall
        .attach(
            &[owner("m1", "느린 질문"), owner("m2", "아이스로")],
            &TimeZone::UTC,
        )
        .await;

    assert_eq!(
        attached
            .iter()
            .map(|it| it.message.clone())
            .collect::<Vec<_>>(),
        [reference("m2")]
    );
}
