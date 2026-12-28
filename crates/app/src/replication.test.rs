use std::path::Path;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::UNIX_EPOCH;

use dotori_connectors::peer::copies::Copies;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_connectors::record::sqlite::SqliteStore;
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
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::wire::Hello;
use dotori_memory::FactSource;
use dotori_memory::MemoryConfig;
use dotori_memory::NewFact;
use dotori_memory::Tidying;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);
const WAIT: Duration = Duration::from_secs(60);

struct Pc {
    name: String,
    config: HubConfig,
    folder: PathBuf,
    linked: Linked,
    memory: Arc<Memory>,
    store: SqliteStore,
    copies: Arc<Copies>,
    replication: Arc<Replication>,
    unanswered: Unanswered,
}

type Unanswered = Arc<std::sync::Mutex<Option<Vec<Heard>>>>;

impl Pc {
    fn stop_answering(&self) {
        *self.unanswered.lock().expect("unpoisoned") = Some(Vec::new());
    }

    fn answer_again(&self) {
        let held = self.unanswered.lock().expect("unpoisoned").take();
        for ask in held.into_iter().flatten() {
            self.replication.hear(&ask);
        }
    }
}

fn config(name: &str, listen: bool) -> (HubConfig, PathBuf) {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder: PathBuf = std::env::temp_dir().join(format!(
        "dotori-replication-{name}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    let config = HubConfig {
        identity: Identity::generate().expect("key"),
        device: name.to_owned(),
        name: name.to_owned(),
        address: None,
        listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
        keep: std::sync::Arc::new(dotori_connectors::peer::hub::KeptInMemory::default()),
    };
    (config, folder)
}

async fn start(name: &str, (config, folder): (HubConfig, PathBuf)) -> Pc {
    let (hub, mut heard) = Hub::start(config.clone()).await.expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), &[MAIN_JOB]);
    let linked = Linked {
        hub: Arc::clone(&hub),
        keeper,
        own,
    };
    let store = SqliteStore::new(folder.join("record"), name);
    let copies = Copies::start(hub, store.clone());
    let memory = Memory::new(MemoryConfig {
        record: folder.join("record"),
        graph: folder.join("graph.rhizodb"),
        dictionaries: folder.join("dictionaries"),
        embedding: None,
        follows: true,
        read_only: false,
    });
    let replication = Replication::start(
        linked.clone(),
        Arc::clone(&memory),
        folder.join("graph.rhizodb"),
    );
    let unanswered = Unanswered::default();
    {
        let unanswered = Arc::clone(&unanswered);
        let linked = linked.clone();
        let replication = Arc::clone(&replication);
        let copies = Arc::clone(&copies);
        tokio::spawn(async move {
            while let Some(heard) = heard.recv().await {
                linked.keeper.hear(&heard);
                if heard.message["kind"] == SINCE
                    && let Some(held) = unanswered.lock().expect("unpoisoned").as_mut()
                {
                    held.push(heard);
                    continue;
                }
                if replication.hear(&heard) {
                    continue;
                }
                copies.hear(&heard).await;
            }
        });
    }
    Pc {
        name: name.to_owned(),
        config,
        folder,
        linked,
        memory,
        store,
        copies,
        replication,
        unanswered,
    }
}

async fn join_to(dialer: &HubConfig, listener: &Pc) {
    let secret = listener
        .config
        .keep
        .open_invite(now() + 600)
        .expect("invite");
    let code = Code {
        public_key: listener.config.identity.public,
        secret,
        addresses: Vec::new(),
    };
    let hello = Hello {
        device: dialer.device.clone(),
        name: dialer.name.clone(),
        address: None,
        window: false,
    };
    let address = listener
        .linked
        .hub
        .listening()
        .expect("listening")
        .to_string();
    join(
        &dialer.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        dialer.keep.as_ref(),
    )
    .await
    .expect("joined");
}

async fn pair(a: &str, b: &str) -> (Pc, Pc) {
    let b = start(b, config(b, true)).await;
    let a_config = config(a, false);
    join_to(&a_config.0, &b).await;
    (start(a, a_config).await, b)
}

async fn eventually<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let until = Instant::now() + WAIT;
    while !check().await {
        assert!(Instant::now() < until, "{what} in time");
        time::sleep(Duration::from_millis(200)).await;
    }
}

async fn main_of<'a>(a: &'a Pc, b: &'a Pc) -> (&'a Pc, &'a Pc) {
    let agreed_and_alone_writing = || {
        let main = a.linked.main_pc()?;
        if b.linked.main_pc().as_deref() != Some(main.as_str()) {
            return None;
        }
        let (holder, other) = if main == a.linked.own {
            (a, b)
        } else if main == b.linked.own {
            (b, a)
        } else {
            return None;
        };
        (holder.memory.leads() && !other.memory.leads()).then_some((holder, other))
    };
    eventually(
        "both PCs agree on the main PC, and it alone writes the graph",
        || async { agreed_and_alone_writing().is_some() },
    )
    .await;
    agreed_and_alone_writing().expect("settled")
}

fn said(text: &str) -> Record {
    let ms = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("after the epoch")
            .as_millis(),
    )
    .expect("fits");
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

async fn record_on(pc: &Pc, text: &str) -> String {
    let before = pc
        .store
        .after(&pc.name, "", 1000, 1 << 20)
        .await
        .expect("listed")
        .len();
    pc.store.append(vec![said(text)]).await.expect("appended");
    pc.copies.made();
    let all = pc
        .store
        .after(&pc.name, "", 1000, 1 << 20)
        .await
        .expect("listed");
    assert_eq!(all.len(), before + 1);
    all.last().expect("one").id.clone()
}

fn fact(text: &str, evidence: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Told,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: vec![evidence.to_owned()],
        style: 0,
    }
}

async fn finds(pc: &Pc, query: &str, wanted: &str) -> bool {
    pc.memory
        .search(query.to_owned(), 20)
        .await
        .is_ok_and(|found| found.contains(wanted))
}

fn holds_bytes(folder: &Path, wanted: &str) -> bool {
    std::fs::read_dir(folder)
        .expect("listed")
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("graph.rhizodb")
        })
        .filter(|entry| entry.path().is_file())
        .any(|entry| {
            std::fs::read(entry.path()).is_ok_and(|bytes| {
                bytes
                    .windows(wanted.len())
                    .any(|window| window == wanted.as_bytes())
            })
        })
}

#[tokio::test]
async fn the_main_pcs_facts_reach_the_other_pc_which_finds_them_and_writes_nothing() {
    let (a, b) = pair("facts-a", "facts-b").await;
    let (main, other) = main_of(&a, &b).await;

    let said = record_on(main, "민지랑 내일 3시에 회의해").await;
    let id = main
        .memory
        .add_fact(fact("민지와 회의는 내일 3시", &said))
        .await
        .expect("added");
    eventually("the fact and its record reach the other PC", || async {
        finds(other, "회의", "민지와 회의는 내일 3시").await
            && finds(other, "회의", "민지랑 내일 3시에 회의해").await
    })
    .await;

    assert!(!other.memory.leads());
    assert!(
        other
            .memory
            .add_fact(fact("다른 사실", &said))
            .await
            .is_err()
    );
    for old in [
        json!({ "kind": "vectors_since", "upto": 0, "index": "" }),
        json!({ "kind": "vectors", "rows": [], "upto": 0, "index": "" }),
    ] {
        assert!(
            !other.replication.hear(&Heard {
                line: 0,
                public_key: main.linked.own.clone(),
                device: main.name.clone(),
                message: old,
            }),
            "vector copies from an older PC are left alone"
        );
    }

    assert!(main.memory.erase_fact(&id).expect("erased"));
    eventually("the erasure reaches the other PC", || async {
        !finds(other, "회의", "민지와 회의는 내일 3시").await
    })
    .await;
    assert!(
        !holds_bytes(&other.folder, "민지와 회의는 내일 3시"),
        "the other PC's graph files let the erased fact go"
    );
}

#[tokio::test]
async fn what_the_owner_erases_and_splits_on_the_other_pc_is_made_by_the_main_pc_and_reaches_both()
{
    let (a, b) = pair("edits-a", "edits-b").await;
    let (main, other) = main_of(&a, &b).await;
    let said = record_on(main, "아이스 커피 좋아하고 주말엔 부산 가").await;
    let kept = main
        .memory
        .add_fact(fact("커피는 아이스로 마신다", &said))
        .await
        .expect("added");
    let absorbed = main
        .memory
        .add_fact(fact("아이스 커피를 마신다", &said))
        .await
        .expect("added");
    let erased = main
        .memory
        .add_fact(fact("주말에 부산 간다", &said))
        .await
        .expect("added");
    main.memory
        .tidy_facts(
            1,
            Vec::new(),
            Tidying {
                merges: vec![(kept.clone(), vec![absorbed.clone()])],
                ..Tidying::default()
            },
        )
        .await
        .expect("absorbed");
    eventually("the facts reach the other PC", || async {
        finds(other, "부산", "주말에 부산 간다").await
            && other
                .memory
                .facts(std::slice::from_ref(&absorbed))
                .is_ok_and(|facts| facts.first().is_some_and(|fact| fact.valid_to_ms.is_some()))
    })
    .await;

    main.stop_answering();
    assert!(other.memory.erase_fact(&erased).expect("passed on"));
    assert!(other.memory.split_fact(&absorbed).expect("passed on"));
    eventually(
        "the main PC makes both edits at once, not at its next answer",
        || async {
            !finds(main, "부산", "주말에 부산 간다").await
                && main
                    .memory
                    .kept_apart(vec![kept.clone(), absorbed.clone()])
                    .await
                    .is_ok_and(|apart| apart.len() == 1)
        },
    )
    .await;
    main.answer_again();

    for pc in [main, other] {
        eventually("the erase reaches both PCs", || async {
            !finds(pc, "부산", "주말에 부산 간다").await
        })
        .await;
        eventually("the split reaches both PCs", || async {
            pc.memory
                .kept_apart(vec![kept.clone(), absorbed.clone()])
                .await
                .is_ok_and(|apart| apart.len() == 1)
        })
        .await;
    }
    eventually("the other PC owes nothing more", || async {
        other.memory.redo_owed(10).is_ok_and(|owed| owed.is_empty())
    })
    .await;
}

#[tokio::test]
async fn the_next_main_pc_takes_the_graph_over_and_writes_on() {
    let (a, b) = pair("over-a", "over-b").await;
    let (first, next) = main_of(&a, &b).await;
    let said = record_on(first, "민지랑 내일 3시에 회의해").await;
    first
        .memory
        .add_fact(fact("민지와 회의는 내일 3시", &said))
        .await
        .expect("added");
    eventually("the fact reaches the next PC", || async {
        finds(next, "회의", "민지와 회의는 내일 3시").await
    })
    .await;

    first.linked.keeper.release_all();
    eventually("the next PC writes the graph", || async {
        next.memory.leads() && !first.memory.leads()
    })
    .await;
    let later = record_on(next, "주말에 부산 가").await;
    next.memory
        .add_fact(fact("주말에 부산", &later))
        .await
        .expect("the next PC writes");

    eventually("the first PC follows the next one", || async {
        finds(first, "부산", "주말에 부산").await
    })
    .await;
    assert!(finds(first, "회의", "민지와 회의는 내일 3시").await);
    assert!(finds(next, "회의", "민지와 회의는 내일 3시").await);
}

#[tokio::test]
async fn a_pc_that_lets_the_main_session_go_writes_nothing_more_at_once() {
    let (a, b) = pair("fence-a", "fence-b").await;
    let (first, next) = main_of(&a, &b).await;
    let said = record_on(first, "민지랑 내일 3시에 회의해").await;

    first.linked.keeper.release_all();
    assert!(
        first
            .memory
            .add_fact(fact("민지와 회의는 내일 3시", &said))
            .await
            .is_err(),
        "the write fails before the PC steps down"
    );
    eventually("the next PC writes the graph", || async {
        next.memory.leads() && !first.memory.leads()
    })
    .await;
    assert!(!finds(next, "회의", "민지와 회의는 내일 3시").await);
}

#[tokio::test]
async fn two_main_pcs_cut_off_end_with_the_winners_graph_the_losers_facts_and_its_records_read_again()
 {
    let b = start("split-b", config("split-b", true)).await;
    let a_config = config("split-a", false);
    let a = start("split-a", a_config.clone()).await;
    eventually("each PC alone writes its own graph", || async {
        a.memory.leads() && b.memory.leads()
    })
    .await;
    let from_a = record_on(&a, "a에서만 한 말").await;
    a.memory
        .add_fact(fact("a의 사실", &from_a))
        .await
        .expect("added");
    let from_b = record_on(&b, "b에서만 한 말").await;
    b.memory
        .add_fact(fact("b의 사실", &from_b))
        .await
        .expect("added");

    join_to(&a_config.0, &b).await;
    let (winner, loser, winners_record, losers_record, winners_fact, losers_fact) =
        if a.linked.own < b.linked.own {
            (&a, &b, &from_a, &from_b, "a의 사실", "b의 사실")
        } else {
            (&b, &a, &from_b, &from_a, "b의 사실", "a의 사실")
        };
    eventually("the loser takes the winner's whole graph", || async {
        !loser.memory.leads() && finds(loser, "사실", winners_fact).await
    })
    .await;
    eventually(
        "the winner makes the loser's fact again and the loser finds it",
        || async {
            finds(winner, "사실", losers_fact).await && finds(loser, "사실", losers_fact).await
        },
    )
    .await;
    eventually(
        "the loser's record becomes a record node to read again",
        || async {
            winner
                .memory
                .unextracted(50)
                .await
                .is_ok_and(|unread| unread.iter().any(|record| record.id == *losers_record))
        },
    )
    .await;
    eventually(
        "the loser finds its own record again through the winner",
        || async { finds(loser, "말", losers_record).await },
    )
    .await;

    assert!(winner.memory.leads());
    assert!(finds(winner, "사실", winners_fact).await);
    assert!(finds(loser, "말", winners_record).await);
}

fn whole_copy(id: &str, bytes: &[u8]) -> Value {
    json!({
        "kind": COPY,
        "copy": id,
        "length": bytes.len() as u64,
        "offset": 0,
        "part": STANDARD.encode(bytes),
    })
}

#[tokio::test]
async fn two_copies_of_the_graph_arriving_at_once_leave_the_last_one_in() {
    let (a, b) = pair("twice-a", "twice-b").await;
    let (main, other) = main_of(&a, &b).await;
    let said = record_on(main, "금요일에 치과 가").await;
    main.memory
        .add_fact(fact("금요일에 치과", &said))
        .await
        .expect("added");
    let made = main.folder.join("made");
    let memory = Arc::clone(&main.memory);
    let (key, into) = (other.linked.own.clone(), made.clone());
    tokio::task::spawn_blocking(move || memory.copy_into(&key, &into))
        .await
        .expect("joined")
        .expect("copied");
    let bytes = std::fs::read(&made).expect("read");

    for round in 0..20 {
        let take = |id: String| {
            let replication = Arc::clone(&other.replication);
            let public_key = main.linked.own.clone();
            let message = whole_copy(&id, &bytes);
            async move {
                replication
                    .take(Heard {
                        line: 0,
                        public_key,
                        device: String::from("main"),
                        message,
                    })
                    .await;
            }
        };
        tokio::join!(
            take(format!("{round:015x}a")),
            take(format!("{round:015x}b"))
        );
        assert_ne!(
            other.replication.lock().last,
            Some(Answered::Failed),
            "round {round}"
        );
    }
    assert!(finds(other, "치과", "금요일에 치과").await);
}
