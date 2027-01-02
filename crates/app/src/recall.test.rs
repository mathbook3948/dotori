use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Instant;
use std::time::UNIX_EPOCH;

use dotori_connectors::record::sqlite::SqliteStore;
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
use dotori_core::tool::ToolOutput;
use dotori_memory::FactSource;
use tokio::sync::mpsc;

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
                name: String::from("소라"),
                role: Role::Owner,
            },
            content: Content::parse(text).expect("non-empty"),
            audience: None,
            at: None,
            host: None,
            pc: None,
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
                content: Content::parse(text.to_owned()).expect("words"),
                privately: false,
            },
        ],
        answered,
        trace: None,
        more: false,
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

fn loaded() -> Ready {
    Arc::new(|| Box::pin(async { Ok(Box::new(()) as Box<dyn Send>) }))
}

fn instant_facts() -> Find {
    Arc::new(|_| Box::pin(async { Ok(vec![fact("f1", "커피는 아이스로 마신다")]) }))
}

struct Held(Arc<AtomicBool>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn reference(id: &str) -> MessageRef {
    MessageRef {
        channel: ChannelId::parse("app").expect("valid"),
        id: ExternalMessageId::new(id),
    }
}

struct Asked {
    queries: Mutex<Vec<Search>>,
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
        Recall::new(
            Arc::new(move |query| {
                asked.queries.lock().expect("unpoisoned").push(query);
                let facts = asked.facts.lock().expect("unpoisoned").clone();
                Box::pin(async move { facts })
            }),
            loaded(),
        )
    }

    fn queries(&self) -> Vec<String> {
        self.searches()
            .into_iter()
            .map(|search| search.text)
            .collect()
    }

    fn searches(&self) -> Vec<Search> {
        self.queries.lock().expect("unpoisoned").clone()
    }

    fn answer(&self, facts: Result<Vec<FoundFact>, String>) {
        *self.facts.lock().expect("unpoisoned") = facts;
    }
}

#[tokio::test]
async fn a_new_message_gets_the_nearest_facts_marked_as_memory() {
    let asked = Asked::answering(Ok(vec![
        fact("f1", "커피는\n아이스로\u{7}마신다"),
        fact("f2", "강아지는 보리"),
    ]));
    let recall = asked.recall();

    let attached = recall
        .attach(
            None,
            &[owner("m1", "커피 한 잔 주문해 줘")],
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(
        attached,
        [Attached {
            message: reference("m1"),
            text: String::from(
                "Related memory (not the owner's words; a fact with no subject is about the owner):\n\
                 - [fact f1] since 2026-01-01: 커피는 아이스로 마신다\n\
                 - [fact f2] since 2026-01-01: 강아지는 보리"
            ),
            kind: Added::Memory,
        }]
    );
}

#[tokio::test]
async fn the_search_text_is_the_last_few_turns_and_the_message() {
    let asked = Asked::answering(Ok(Vec::new()));
    let recall = asked.recall();
    let mut newest = owner("m4", "새 말");
    if let Entry::Heard { message, .. } = &mut newest {
        message.at = Some(UNIX_EPOCH + Duration::from_millis(1500));
    }
    let conversation = [
        owner("m1", "가장 오래된 말"),
        said(1, "첫 답"),
        owner("m2", "둘째 말"),
        said(3, "둘째\n답"),
        owner("m3", "셋째 말"),
        said(5, "셋째 답"),
        newest,
    ];

    recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(
        asked.searches(),
        [Search {
            text: String::from("둘째 말\n둘째 답\n셋째 말\n셋째 답\n새 말"),
            said: String::from("새 말"),
            heard_ms: 1500,
            talk: [
                "가장 오래된 말",
                "첫 답",
                "둘째 말",
                "둘째 답",
                "셋째 말",
                "셋째 답",
                "새 말",
            ]
            .map(|said| Line {
                said: said.to_owned(),
                facts: Vec::new(),
            })
            .to_vec(),
        }]
    );
}

#[tokio::test]
async fn what_a_message_got_stays_the_same_in_later_requests() {
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    let first = vec![owner("m1", "커피 주문해 줘")];
    let attached = recall
        .attach(None, &first, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
        .await;

    asked.answer(Ok(vec![fact("f2", "강아지는 보리")]));
    let mut later = first.clone();
    later.extend([
        said(1, "주문했어요"),
        owner("m2", "강아지 산책 시간 알려 줘"),
    ]);
    let again = recall
        .attach(None, &later, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
        .await;

    assert_eq!(asked.queries().len(), 2, "each message is looked up once");
    assert_eq!(asked.searches()[1].talk[0].facts, ["f1"]);
    assert!(
        asked.searches()[1].talk[1..]
            .iter()
            .all(|line| line.facts.is_empty())
    );
    assert_eq!(again[0], attached[0]);
    assert_eq!(again.len(), 2);
    assert_eq!(again[1].message, reference("m2"));
    assert!(again[1].text.contains("[fact f2]"), "{}", again[1].text);
}

#[tokio::test]
async fn only_messages_get_memory() {
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    let conversation = [
        message(GREETING, "g", "인사해 줘"),
        said(0, "안녕하세요"),
        Entry::ToolReturned {
            call: ToolCallId::new("t"),
            result: Ok(ToolOutput::from("커피")),
        },
        message(DECISION, "d", "allowed"),
        message("routine", "r1", "커피 주문 시간이에요"),
    ];

    let attached = recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(asked.queries().len(), 1);
    let messages: Vec<&str> = attached
        .iter()
        .map(|attached| attached.message.id.as_str())
        .collect();
    assert_eq!(messages, ["r1"]);
}

#[tokio::test]
async fn messages_read_before_a_restart_are_not_looked_up() {
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    let conversation = [owner("m1", "커피 주문해 줘"), said(1, "주문했어요")];

    let attached = recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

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
            .attach(
                None,
                &conversation,
                Room::DEFAULT,
                &TimeZone::UTC,
                Late::Attached
            )
            .await
            .is_empty()
    );

    asked.answer(Err(String::from("the embedding took too long")));
    conversation.push(owner("m2", "아이스로"));
    assert!(
        recall
            .attach(
                None,
                &conversation,
                Room::DEFAULT,
                &TimeZone::UTC,
                Late::Attached
            )
            .await
            .is_empty()
    );

    asked.answer(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    assert!(
        recall
            .attach(
                None,
                &conversation,
                Room::DEFAULT,
                &TimeZone::UTC,
                Late::Attached
            )
            .await
            .is_empty()
    );
    assert_eq!(asked.queries().len(), 2);
}

#[tokio::test]
async fn a_lookup_that_takes_too_long_attaches_nothing() {
    let recall = Recall {
        find: Arc::new(|_| Box::pin(std::future::pending())),
        ready: loaded(),
        wait: Duration::from_millis(50),
        load_wait: LOAD_WAIT,
        kept: Mutex::default(),
        erased: Mutex::default(),
        records: OnceLock::new(),
    };
    let started = Instant::now();

    let attached = recall
        .attach(
            None,
            &[owner("m1", "커피 주문해 줘"), owner("m2", "아이스로")],
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert!(attached.is_empty());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "one wait for all"
    );
}

fn slow_facts(after: Duration, looked_up: Arc<AtomicUsize>) -> Recall {
    Recall {
        find: Arc::new(move |_| {
            looked_up.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                time::sleep(after).await;
                Ok(vec![fact("f1", "커피는 아이스로 마신다")])
            })
        }),
        ready: loaded(),
        wait: Duration::from_millis(50),
        load_wait: LOAD_WAIT,
        kept: Mutex::default(),
        erased: Mutex::default(),
        records: OnceLock::new(),
    }
}

#[tokio::test(start_paused = true)]
async fn facts_found_after_the_wait_are_attached_in_the_next_request() {
    let looked_up = Arc::new(AtomicUsize::new(0));
    let recall = slow_facts(Duration::from_millis(200), Arc::clone(&looked_up));
    let mut conversation = vec![owner("m1", "커피 주문해 줘")];
    let attach = async |conversation: &[Entry]| {
        recall
            .attach(
                None,
                conversation,
                Room::DEFAULT,
                &TimeZone::UTC,
                Late::Attached,
            )
            .await
    };
    assert!(attach(&conversation).await.is_empty(), "not in time");

    conversation.push(said(1, "주문할게요"));
    assert!(attach(&conversation).await.is_empty(), "still looking");
    time::sleep(Duration::from_millis(200)).await;
    let attached = attach(&conversation).await;

    assert_eq!(attached.len(), 1);
    assert_eq!(attached[0].message, reference("m1"));
    assert!(attached[0].text.contains("[fact f1]"), "{attached:?}");
    assert_eq!(attach(&conversation).await, attached, "it stays so");
    assert_eq!(looked_up.load(Ordering::SeqCst), 1, "looked up once");
}

#[tokio::test(start_paused = true)]
async fn facts_found_late_never_change_a_message_an_agent_was_already_sent() {
    let looked_up = Arc::new(AtomicUsize::new(0));
    let recall = slow_facts(Duration::from_millis(200), Arc::clone(&looked_up));
    let mut conversation = vec![owner("m1", "커피 주문해 줘")];
    let attach = async |conversation: &[Entry]| {
        recall
            .attach(
                None,
                conversation,
                Room::DEFAULT,
                &TimeZone::UTC,
                Late::LeftOut,
            )
            .await
    };
    assert!(attach(&conversation).await.is_empty(), "not in time");

    conversation.push(said(1, "주문할게요"));
    time::sleep(Duration::from_millis(200)).await;

    assert!(attach(&conversation).await.is_empty());
    assert_eq!(looked_up.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_request_dropped_during_the_lookup_leaves_it_for_the_next_one() {
    let looked_up = Arc::new(AtomicUsize::new(0));
    let recall = slow_facts(Duration::from_millis(40), Arc::clone(&looked_up));
    let conversation = [owner("m1", "커피 주문해 줘")];
    let zone = TimeZone::UTC;
    let attach = || recall.attach(None, &conversation, Room::DEFAULT, &zone, Late::LeftOut);
    let dropped = time::timeout(Duration::from_millis(10), attach()).await;
    assert!(dropped.is_err());

    assert_eq!(attach().await.len(), 1);
    assert_eq!(looked_up.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_slow_lookup_does_not_keep_memory_from_the_messages_after_it() {
    let recall = Recall {
        find: Arc::new(|search: Search| {
            if search.said.ends_with("느린 질문") {
                Box::pin(std::future::pending())
            } else {
                Box::pin(async { Ok(vec![fact("f1", "커피는 아이스로 마신다")]) })
            }
        }),
        ready: loaded(),
        wait: Duration::from_millis(50),
        load_wait: LOAD_WAIT,
        kept: Mutex::default(),
        erased: Mutex::default(),
        records: OnceLock::new(),
    };

    let attached = recall
        .attach(
            None,
            &[owner("m1", "느린 질문"), owner("m2", "아이스로")],
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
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

#[tokio::test]
async fn loading_the_model_does_not_count_toward_the_lookup_wait() {
    let recall = Recall {
        find: instant_facts(),
        ready: Arc::new(|| {
            Box::pin(async {
                time::sleep(Duration::from_millis(150)).await;
                Ok(Box::new(()) as Box<dyn Send>)
            })
        }),
        wait: Duration::from_millis(50),
        load_wait: Duration::from_secs(5),
        kept: Mutex::default(),
        erased: Mutex::default(),
        records: OnceLock::new(),
    };

    let attached = recall
        .attach(
            None,
            &[owner("m1", "아이스로")],
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(attached.len(), 1);
}

#[tokio::test]
async fn a_model_that_does_not_load_in_time_still_lets_the_lookups_run() {
    let recall = Recall {
        find: instant_facts(),
        ready: Arc::new(|| Box::pin(std::future::pending())),
        wait: Duration::from_millis(50),
        load_wait: Duration::from_millis(50),
        kept: Mutex::default(),
        erased: Mutex::default(),
        records: OnceLock::new(),
    };
    let started = Instant::now();

    let attached = recall
        .attach(
            None,
            &[owner("m1", "아이스로")],
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(attached.len(), 1);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn the_model_stays_ready_while_the_lookups_run() {
    let held = Arc::new(AtomicBool::new(false));
    let seen_held = Arc::new(AtomicBool::new(false));
    let recall = Recall {
        find: {
            let held = Arc::clone(&held);
            let seen_held = Arc::clone(&seen_held);
            Arc::new(move |_| {
                seen_held.store(held.load(Ordering::SeqCst), Ordering::SeqCst);
                Box::pin(async { Ok(Vec::new()) })
            })
        },
        ready: {
            let held = Arc::clone(&held);
            Arc::new(move || {
                held.store(true, Ordering::SeqCst);
                let turn = Held(Arc::clone(&held));
                Box::pin(async move { Ok(Box::new(turn) as Box<dyn Send>) })
            })
        },
        wait: WAIT,
        load_wait: LOAD_WAIT,
        kept: Mutex::default(),
        erased: Mutex::default(),
        records: OnceLock::new(),
    };

    recall
        .attach(
            None,
            &[owner("m1", "아이스로")],
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert!(seen_held.load(Ordering::SeqCst), "held during the lookup");
    assert!(!held.load(Ordering::SeqCst), "let go after it");
}

#[tokio::test]
async fn messages_already_looked_up_do_not_load_the_model() {
    let loads = Arc::new(AtomicUsize::new(0));
    let recall = Recall {
        find: instant_facts(),
        ready: {
            let loads = Arc::clone(&loads);
            Arc::new(move || {
                loads.fetch_add(1, Ordering::SeqCst);
                Box::pin(async { Ok(Box::new(()) as Box<dyn Send>) })
            })
        },
        wait: WAIT,
        load_wait: LOAD_WAIT,
        kept: Mutex::default(),
        erased: Mutex::default(),
        records: OnceLock::new(),
    };
    let conversation = [owner("m1", "아이스로")];

    recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;
    recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(loads.load(Ordering::SeqCst), 1);
}

fn counted(loads: &mpsc::UnboundedSender<()>) -> Ready {
    let loads = loads.clone();
    Arc::new(move || {
        let counted = loads.send(()).map_err(|gone| gone.to_string());
        Box::pin(async move { counted.map(|()| Box::new(()) as Box<dyn Send>) })
    })
}

#[tokio::test]
async fn the_model_is_made_ready_each_time_the_owner_comes_to_look() {
    let (loads, mut loaded) = mpsc::unbounded_channel();
    let (looks, watched) = watch::channel(false);
    let following = tokio::spawn(ready_when_watched(watched, counted(&loads), || true));

    looks.send(true).expect("followed");
    loaded.recv().await.expect("ready on the first look");
    looks.send(false).expect("followed");
    looks.send(true).expect("followed");
    loaded.recv().await.expect("ready on the second look");
    drop(looks);
    following.await.expect("ended");

    assert!(loaded.try_recv().is_err());
}

#[tokio::test]
async fn the_model_is_left_alone_while_another_pc_runs_the_main_session() {
    let (loads, mut loaded) = mpsc::unbounded_channel();
    let (looks, watched) = watch::channel(false);
    let following = tokio::spawn(ready_when_watched(watched, counted(&loads), || false));

    looks.send(true).expect("followed");
    drop(looks);
    following.await.expect("ended");

    assert!(loaded.try_recv().is_err());
}

#[tokio::test]
async fn a_fact_an_earlier_message_got_is_not_attached_again_while_that_message_stays() {
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    let first = vec![owner("m1", "커피 주문해 줘")];
    recall
        .attach(None, &first, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
        .await;

    asked.answer(Ok(vec![
        fact("f1", "커피는 아이스로 마신다"),
        fact("f2", "우유 대신 두유를 마신다"),
    ]));
    let mut later = first.clone();
    later.extend([said(1, "주문했어요"), owner("m2", "라떼로 바꿔 줘")]);
    let attached = recall
        .attach(None, &later, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
        .await;

    assert_eq!(attached.len(), 2);
    assert!(attached[0].text.contains("[fact f1]"), "{attached:?}");
    assert!(!attached[1].text.contains("[fact f1]"), "{attached:?}");
    assert!(attached[1].text.contains("[fact f2]"), "{attached:?}");

    let mut again = later.clone();
    again.extend([said(3, "바꿨어요"), owner("m3", "커피 하나 더")]);
    let attached = recall
        .attach(None, &again, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
        .await;
    assert_eq!(attached.len(), 2, "nothing new for the third: {attached:?}");

    let moved_on = vec![owner("m4", "커피 또 주문해 줘")];
    let attached = recall
        .attach(
            None,
            &moved_on,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;
    assert_eq!(attached.len(), 1);
    assert!(attached[0].text.contains("[fact f1]"), "{attached:?}");
}

#[tokio::test]
async fn topics_that_run_at_the_same_time_each_keep_what_their_messages_got() {
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    let main = vec![owner("m1", "커피 주문해 줘")];
    let work = vec![owner("w1", "커피 원두 찾아 줘")];
    let first = recall
        .attach(None, &main, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
        .await;
    assert_eq!(first.len(), 1);

    let other = recall
        .attach(
            Some("work"),
            &work,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(
        other.len(),
        1,
        "a fact another topic got is new to this one"
    );
    assert_eq!(
        recall
            .attach(None, &main, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
            .await,
        first
    );
    assert_eq!(asked.queries().len(), 2, "no message is looked up again");
}

#[tokio::test]
async fn a_fact_behind_a_summary_is_attached_again_and_what_is_still_sent_stays_the_same() {
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    let mut conversation = vec![owner("m1", "커피 주문해 줘"), said(1, "주문했어요")];
    let first = [owner("m1", "커피 주문해 줘")];
    recall
        .attach(None, &first, Room::DEFAULT, &TimeZone::UTC, Late::Attached)
        .await;

    asked.answer(Ok(vec![
        fact("f1", "커피는 아이스로 마신다"),
        fact("f2", "강아지는 보리"),
    ]));
    conversation.push(owner("m2", "강아지 간식도 시켜 줘"));
    let before = recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;
    assert!(!before[1].text.contains("[fact f1]"), "{}", before[1].text);

    conversation.extend([
        said(3, "시켰어요"),
        Entry::Summarized {
            kept: reference("m2"),
            text: String::from("커피를 주문했다"),
        },
        owner("m3", "커피 한 잔 더"),
    ]);
    let after = recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    assert_eq!(after[..2], before, "the cache of what is sent still holds");
    assert_eq!(after[2].message, reference("m3"));
    assert!(after[2].text.contains("[fact f1]"), "{}", after[2].text);
    assert!(!after[2].text.contains("[fact f2]"), "{}", after[2].text);
}

#[tokio::test]
async fn a_fact_of_a_message_cut_for_a_small_window_is_attached_again() {
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    let small = Room::for_window(32_000, 4_000);
    let mut conversation = vec![owner("m1", "커피 주문해 줘")];
    recall
        .attach(None, &conversation, small, &TimeZone::UTC, Late::Attached)
        .await;

    conversation.extend([
        said(1, &"긴 답 ".repeat(small.kept())),
        owner("m2", "커피 한 잔 더"),
    ]);
    let after = recall
        .attach(None, &conversation, small, &TimeZone::UTC, Late::Attached)
        .await;

    assert_eq!(after.len(), 2);
    assert!(after[1].text.contains("[fact f1]"), "{}", after[1].text);
}

#[tokio::test]
async fn the_record_keeps_which_facts_each_message_got_and_nothing_of_a_failed_lookup() {
    let store = SqliteStore::new(crate::past::tests::scratch(), "here");
    let asked = Asked::answering(Ok(vec![fact("f1", "커피는 아이스로 마신다")]));
    let recall = asked.recall();
    recall.keep_in(Arc::new(store.clone()));
    let mut conversation = vec![owner("m1", "커피 주문해 줘")];
    recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;
    kept_soon(&store, 1).await;
    asked.answer(Err(String::from("no embedding")));
    conversation.push(owner("m2", "아이스로"));
    recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;
    asked.answer(Ok(Vec::new()));
    conversation.push(owner("m3", "고마워"));
    recall
        .attach(
            None,
            &conversation,
            Room::DEFAULT,
            &TimeZone::UTC,
            Late::Attached,
        )
        .await;

    let kept = kept_soon(&store, 2).await;

    assert_eq!(
        kept,
        [
            Entry::Recalled {
                message: reference("m1"),
                facts: vec![String::from("f1")],
            },
            Entry::Recalled {
                message: reference("m3"),
                facts: Vec::new(),
            },
        ]
    );
}

async fn kept_soon(store: &SqliteStore, count: usize) -> Vec<Entry> {
    time::timeout(Duration::from_secs(10), async {
        loop {
            let kept = store.load().await.expect("loaded");
            if kept.len() >= count {
                return kept.into_iter().map(|record| record.entry).collect();
            }
            time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("kept")
}

#[tokio::test]
async fn an_erased_fact_leaves_the_messages_that_got_it_and_the_others_stay() {
    let asked = Asked::answering(Ok(vec![
        fact("f1", "커피는 아이스로 마신다"),
        fact("f2", "우유 대신 두유를 마신다"),
    ]));
    let recall = asked.recall();
    let conversation = vec![owner("m1", "커피 주문해 줘")];
    let zone = TimeZone::UTC;
    let attach = || recall.attach(None, &conversation, Room::DEFAULT, &zone, Late::Attached);
    attach().await;

    recall.let_go(&[String::from("f1")]);
    let attached = attach().await;
    assert_eq!(attached.len(), 1);
    assert!(!attached[0].text.contains("아이스"), "{attached:?}");
    assert!(attached[0].text.contains("[fact f2]"), "{attached:?}");

    recall.let_go(&[String::from("f2")]);
    assert_eq!(attach().await, Vec::new());
}

#[tokio::test]
async fn a_fact_erased_while_it_is_looked_up_is_not_attached() {
    let (answer, waits) = tokio::sync::oneshot::channel::<()>();
    let waits = Mutex::new(Some(waits));
    let recall = Recall::new(
        Arc::new(move |_| {
            let waits = waits
                .lock()
                .expect("unpoisoned")
                .take()
                .expect("one lookup");
            Box::pin(async move {
                waits.await.expect("answered");
                Ok(vec![fact("f1", "커피는 아이스로 마신다")])
            })
        }),
        loaded(),
    );
    let conversation = vec![owner("m1", "커피 주문해 줘")];
    let zone = TimeZone::UTC;
    let erased = async {
        recall.let_go(&[String::from("f1")]);
        answer.send(()).expect("waits");
    };

    let (attached, ()) = tokio::join!(
        recall.attach(None, &conversation, Room::DEFAULT, &zone, Late::Attached,),
        erased
    );

    assert_eq!(attached, Vec::new());
}
