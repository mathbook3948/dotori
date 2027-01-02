use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use rusqlite::Connection;
use rusqlite::params;

use super::super::FactSource;
use super::super::MemoryConfig;
use super::super::NewFact;
use super::super::Redo;
use super::super::Tidying;
use super::super::graph;
use super::super::tests::config;
use super::super::tests::embedded;
use super::super::tests::embedding_api;
use super::super::tests::forget_in_record;
use super::super::tests::joined;
use super::super::tests::memory;
use super::super::tests::record;
use super::super::tests::rows;
use super::*;

fn following(config: MemoryConfig) -> MemoryConfig {
    MemoryConfig {
        follows: true,
        ..config
    }
}

fn said_as(config: &MemoryConfig, id: &str, text: &str) {
    record(config, &[]);
    let record = Connection::open(config.record.join("2023.sqlite3")).expect("opened");
    record
        .execute(
            "INSERT INTO records (id, device, at_ms, kind, channel, place, sender_name, role, text, line) \
             VALUES (?1, 'pc', 1700000000123, 'heard', 'app', 'main', '소라', 'owner', ?2, '{}')",
            params![id, text],
        )
        .expect("inserted");
    record
        .execute("INSERT INTO arrived (id) VALUES (?1)", [id])
        .expect("arrived");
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

fn copy_file(to: &MemoryConfig) -> PathBuf {
    to.graph.with_file_name("taking.copy")
}

fn sync(from: &Memory, to: &Memory, to_config: &MemoryConfig, peer: &str) -> bool {
    let mut copied = false;
    loop {
        let (position, history) = to.place().expect("a place");
        match from.answer(peer, &position, &history).expect("answered") {
            Answer::Changes(changes) => {
                if !to.apply(&changes).expect("applied") {
                    return copied;
                }
            }
            Answer::Behind => return copied,
            Answer::Copy => {
                let file = copy_file(to_config);
                from.copy_into(peer, &file).expect("copied");
                to.install(&file).expect("installed");
                std::fs::remove_file(&file).expect("removed");
                copied = true;
            }
        }
    }
}

fn ids(memory: &Memory, query: &str) -> Vec<String> {
    let mut ids: Vec<String> = rows(memory, query)
        .iter()
        .filter_map(|row| graph::text(&row[0]))
        .collect();
    ids.sort();
    ids
}

fn holds_bytes(config: &MemoryConfig, wanted: &str) -> bool {
    let name = config
        .graph
        .file_name()
        .and_then(|name| name.to_str())
        .expect("a name")
        .to_owned();
    std::fs::read_dir(config.graph.parent().expect("a folder"))
        .expect("listed")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&name))
        .filter(|entry| entry.path().is_file())
        .any(|entry| {
            std::fs::read(entry.path()).is_ok_and(|bytes| {
                bytes
                    .windows(wanted.len())
                    .any(|window| window == wanted.as_bytes())
            })
        })
}

async fn filled(memory: &Arc<Memory>) {
    memory.found("아무거나", 10, None).ok();
    while memory.fill_once().await.expect("filled") {}
}

#[tokio::test]
async fn a_pc_that_follows_takes_the_writers_records_facts_and_vectors_and_finds_them() {
    let base_url = embedding_api(false).await;
    let writes = config();
    record(
        &writes,
        &[
            ("heard", Some("민지"), Some("내일 미팅은 3시에 해요")),
            ("heard", Some("소라"), Some("점심 메뉴 추천해줘")),
        ],
    );
    let writer = embedded(writes, base_url.clone());
    writer.lead("a").expect("leads");
    filled(&writer).await;
    writer
        .add_fact(fact("민지와 미팅은 3시", "r0001"))
        .await
        .expect("added");
    let follows = following(config());
    record(
        &follows,
        &[("heard", Some("소라"), Some("여기서만 들은 저녁 이야기"))],
    );
    let copy = embedded(follows.clone(), base_url);

    sync(&writer, &copy, &follows, "b");
    filled(&copy).await;

    assert!(!copy.leads());
    assert_eq!(
        ids(
            &copy,
            "MATCH (r:Record) WHERE r.vector IS NOT NULL RETURN r.id"
        ),
        ["r0001", "r0002"]
    );
    assert_eq!(
        ids(
            &copy,
            "MATCH (f:Fact) WHERE f.vector IS NOT NULL RETURN f.text"
        ),
        ["민지와 미팅은 3시"]
    );
    let found = copy
        .search(String::from("meeting"), 1)
        .await
        .expect("searched");
    assert!(found.contains("민지와 미팅은 3시"), "{found}");
    assert!(found.contains("[record r0001]"), "{found}");
    assert_eq!(
        copy.found("저녁", 10, None).expect("searched"),
        "Nothing in memory matches.",
        "its own raw record stays out of a graph it only follows"
    );
    assert!(copy.add_fact(fact("다른 사실", "r0002")).await.is_err());
    assert!(!copy.erase_fact("none").expect("nothing there to pass on"));
    assert!(copy.redo_owed(10).expect("owed").is_empty());
    assert!(copy.keep_extracted(Vec::new(), Vec::new()).await.is_err());
    assert!(copy.drop_forgotten().is_ok());

    writer
        .add_fact(fact("소라는 점심 메뉴를 고른다", "r0002"))
        .await
        .expect("added");
    assert!(
        !sync(&writer, &copy, &follows, "b"),
        "only the changes travel"
    );
    assert_eq!(
        ids(&copy, "MATCH (f:Fact) RETURN f.text"),
        ["민지와 미팅은 3시", "소라는 점심 메뉴를 고른다"]
    );
}

#[tokio::test]
async fn an_erasure_reaches_the_copy_and_leaves_both_files() {
    let writes = config();
    said_as(&writes, "r1", "내 카드 번호는 9876-5432야");
    said_as(&writes, "r2", "내일 회의 3시");
    let writer = memory(writes.clone());
    writer.lead("a").expect("leads");
    writer.found("회의", 10, None).expect("caught up");
    let follows = following(config());
    let copy = memory(follows.clone());
    sync(&writer, &copy, &follows, "b");
    assert!(holds_bytes(&follows, "9876-5432"), "the copy held the text");

    forget_in_record(&writes, "r1");
    writer.drop_forgotten().expect("dropped");
    assert!(!sync(&writer, &copy, &follows, "b"));

    assert_eq!(ids(&copy, "MATCH (r:Record) RETURN r.id"), ["r2"]);
    assert!(!holds_bytes(&follows, "9876-5432"), "the copy compacted");
    writer.forget_peers(&[String::from("b")]);
    writer.compact().expect("compacted");
    assert!(
        !holds_bytes(&writes, "9876-5432"),
        "the writer let its log go"
    );
}

#[tokio::test]
async fn the_next_writer_takes_the_rest_and_goes_on_without_making_the_graph_again() {
    let base_url = embedding_api(false).await;
    let writes = config();
    said_as(&writes, "r1", "내일 미팅은 3시");
    said_as(&writes, "r2", "점심 메뉴 추천해줘");
    let first = embedded(writes.clone(), base_url.clone());
    first.lead("a").expect("leads");
    filled(&first).await;
    let next_config = following(config());
    said_as(&next_config, "r1", "내일 미팅은 3시");
    let next = embedded(next_config.clone(), base_url);
    sync(&first, &next, &next_config, "b");
    said_as(&writes, "r3", "저녁은 미팅 뒤에");
    filled(&first).await;

    first.follow(&[String::from("b")]).expect("stepped down");
    assert!(!first.leads());
    assert!(!sync(&first, &next, &next_config, "b"), "the rest arrives");
    said_as(&next_config, "r2", "점심 메뉴 추천해줘");
    said_as(&next_config, "r3", "저녁은 미팅 뒤에");
    said_as(&next_config, "r4", "주말에 부산 가");
    next.lead("b").expect("leads");
    filled(&next).await;

    let numbered = |memory: &Memory| -> Vec<(String, i64, i64)> {
        let mut numbered: Vec<(String, i64, i64)> =
            rows(memory, "MATCH (r:Record) RETURN r.id, r.seq, r.vector_n")
                .iter()
                .map(|row| {
                    (
                        graph::text(&row[0]).expect("an id"),
                        graph::int(&row[1]).expect("a seq"),
                        graph::int(&row[2]).unwrap_or(0),
                    )
                })
                .collect();
        numbered.sort();
        numbered
    };
    assert_eq!(
        numbered(&next),
        [
            (String::from("r1"), 1, 1),
            (String::from("r2"), 2, 2),
            (String::from("r3"), 3, 3),
            (String::from("r4"), 4, 4),
        ],
        "only the record the graph lacked was put in and embedded"
    );
    next.add_fact(fact("주말에 부산", "r4"))
        .await
        .expect("the next writer writes");
    assert!(first.add_fact(fact("옛 쓰는 쪽", "r1")).await.is_err());

    assert!(!sync(&next, &first, &writes, "a"), "the first follows on");
    assert_eq!(numbered(&first), numbered(&next));
    assert_eq!(ids(&first, "MATCH (f:Fact) RETURN f.text"), ["주말에 부산"]);
}

#[tokio::test]
async fn two_writers_cut_off_end_with_the_main_pcs_graph_and_its_records_read_again() {
    let a_config = config();
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    a.found("말", 10, None).expect("caught up");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");

    b.lead("b").expect("b also leads while cut off");
    said_as(&b_config, "rb", "b에서만 들은 말");
    b.found("말", 10, None).expect("caught up");
    b.add_fact(fact("b의 사실", "rb")).await.expect("added");
    rows(&b, "MATCH (r:Record {id: 'rb'}) SET r.extracted = true");
    said_as(&a_config, "ra", "a에서만 들은 말");
    a.found("말", 10, None).expect("caught up");
    a.add_fact(fact("a의 사실", "ra")).await.expect("added");

    b.follow(&[]).expect("b steps down");
    assert!(sync(&a, &b, &b_config, "b"), "b takes a's whole graph");
    assert_eq!(ids(&b, "MATCH (f:Fact) RETURN f.text"), ["a의 사실"]);
    assert_eq!(ids(&b, "MATCH (r:Record) RETURN r.id"), ["r1", "ra"]);

    said_as(&a_config, "rb", "b에서만 들은 말");
    a.found("말", 10, None).expect("caught up");
    assert!(!sync(&a, &b, &b_config, "b"));

    assert_eq!(
        rows(&b, "MATCH (r:Record {id: 'rb'}) RETURN r.extracted"),
        [vec![rhizodb::Value::Boolean(false)]],
        "extraction reads the record b alone had again"
    );
    assert_eq!(ids(&a, "MATCH (r:Record) RETURN r.id"), ["r1", "ra", "rb"]);
}

#[tokio::test]
async fn a_writer_that_starts_again_behind_the_next_one_steps_down_and_follows() {
    let a_config = following(config());
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    a.found("말", 10, None).expect("caught up");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    drop(a);
    b.lead("b").expect("leads");
    b.add_fact(fact("b의 사실", "r1")).await.expect("added");

    let again = memory(a_config.clone());
    sync(&b, &again, &a_config, "a");

    assert!(!again.leads());
    assert_eq!(ids(&again, "MATCH (f:Fact) RETURN f.text"), ["b의 사실"]);
    assert!(!sync(&b, &again, &a_config, "a"), "it follows on");
}

#[tokio::test]
async fn a_pc_that_runs_alone_writes_the_graph_it_followed() {
    let a_config = following(config());
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    a.found("말", 10, None).expect("caught up");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    drop(b);

    let alone_config = MemoryConfig {
        follows: false,
        ..b_config
    };
    said_as(&alone_config, "r2", "혼자 들은 말");
    let alone = memory(alone_config);

    assert!(alone.leads());
    assert!(
        alone
            .found("혼자", 10, None)
            .expect("searched")
            .contains("혼자 들은 말")
    );
    alone
        .add_fact(fact("혼자 쓴 사실", "r2"))
        .await
        .expect("added");
}

#[tokio::test]
async fn the_facts_a_losing_writer_was_told_and_erased_are_made_again_by_the_writer() {
    let a_config = config();
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    let b_erases = a
        .add_fact(fact("b가 지울 사실", "r1"))
        .await
        .expect("added");
    let a_erases = a
        .add_fact(fact("a가 지울 사실", "r1"))
        .await
        .expect("added");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");

    b.lead("b").expect("b also leads while cut off");
    assert!(b.erase_fact(&b_erases).expect("erased"));
    said_as(&b_config, "rb", "b에서만 들은 말");
    b.add_fact(fact("b가 들은 사실", "rb"))
        .await
        .expect("added");
    assert!(a.erase_fact(&a_erases).expect("erased"));

    b.follow(&[]).expect("b steps down");
    assert!(sync(&a, &b, &b_config, "b"), "b takes a's whole graph");
    let owed = b.redo_owed(10).expect("owed");
    assert_eq!(
        owed.len(),
        2,
        "b owes its fact and its erasure, not a's: {owed:?}"
    );
    let taken = a.take_redo(owed).expect("taken");
    b.drop_redo(&taken).expect("dropped");
    assert!(b.redo_owed(10).expect("owed").is_empty());

    filled(&a).await;
    assert!(
        ids(&a, "MATCH (f:Fact) RETURN f.text").is_empty(),
        "b's erasure is made, and b's fact waits for its record"
    );
    assert!(!holds_bytes(&a_config, "b가 지울 사실"));
    said_as(&a_config, "rb", "b에서만 들은 말");
    filled(&a).await;
    assert_eq!(ids(&a, "MATCH (f:Fact) RETURN f.text"), ["b가 들은 사실"]);

    sync(&a, &b, &b_config, "b");
    assert_eq!(ids(&b, "MATCH (f:Fact) RETURN f.text"), ["b가 들은 사실"]);
    assert!(a.redo_owed(10).expect("owed").is_empty());
}

#[tokio::test]
async fn what_this_pc_wrote_stays_owed_when_the_copy_to_put_in_its_place_is_broken() {
    let config = following(config());
    said_as(&config, "r1", "here only");
    let memory = memory(config.clone());
    memory.lead("b").expect("leads while cut off");
    memory
        .add_fact(fact("a fact told here", "r1"))
        .await
        .expect("added");
    memory.follow(&[]).expect("steps down");
    let file = copy_file(&config);
    std::fs::write(&file, b"not a graph").expect("written");
    memory.install(&file).expect_err("a broken copy");
    let owed = memory.redo_owed(10).expect("owed");
    assert!(
        matches!(owed.as_slice(), [Redo::Put { fact, .. }] if fact.text == "a fact told here"),
        "{owed:?}"
    );
}

#[tokio::test]
async fn an_owed_fact_whose_records_were_forgotten_is_dropped() {
    let config = config();
    said_as(&config, "r1", "곧 지울 말");
    let memory = memory(config.clone());
    memory.lead("a").expect("leads");
    let mut told = fact("지운 말의 사실", "r1");
    told.evidence.push(String::from("r2"));
    memory
        .take_redo(vec![Redo::Put {
            id: String::from("f1"),
            fact: told,
            created_ms: 1_000,
        }])
        .expect("taken");
    forget_in_record(&config, "r1");
    filled(&memory).await;
    assert_eq!(
        memory.redo_owed(10).expect("owed").len(),
        1,
        "r2 may still come"
    );

    forget_in_record(&config, "r2");
    filled(&memory).await;
    assert!(memory.redo_owed(10).expect("owed").is_empty());
    assert!(ids(&memory, "MATCH (f:Fact) RETURN f.text").is_empty());
}

#[tokio::test]
async fn a_right_that_is_back_lets_what_waits_to_write_go_on_and_wakes_the_background_job() {
    let writer = memory(config());
    let holds = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let asked = Arc::clone(&holds);
    writer.write_only_while(move || asked.load(Ordering::SeqCst));
    writer.lead("a").expect("leads");
    writer.wake_fill.notified().await;
    let mut led = Box::pin(writer.led());
    let waited = tokio::time::timeout(Duration::from_millis(50), &mut led).await;
    assert!(waited.is_err(), "it may not write yet");

    holds.store(true, Ordering::SeqCst);
    writer.right_is_back();

    tokio::time::timeout(Duration::from_secs(10), async {
        led.await;
        writer.wake_fill.notified().await;
    })
    .await
    .expect("both go on at once");
}

#[tokio::test]
async fn a_writer_that_lost_the_right_to_write_writes_nothing_until_it_holds_it_again() {
    let writes = config();
    said_as(&writes, "r1", "내일 미팅은 3시");
    let writer = memory(writes.clone());
    writer.lead("a").expect("leads");
    let holds = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let asked = Arc::clone(&holds);
    writer.write_only_while(move || asked.load(Ordering::SeqCst));
    writer
        .add_fact(fact("미팅은 3시", "r1"))
        .await
        .expect("written while it holds the right");

    holds.store(false, Ordering::SeqCst);
    said_as(&writes, "r2", "점심 메뉴 추천해줘");
    assert!(writer.leads(), "the PC has not stepped down yet");
    assert!(writer.add_fact(fact("점심은 국수", "r1")).await.is_err());
    writer
        .drop_forgotten()
        .expect("nothing to drop where it may not write");
    writer
        .search(String::from("메뉴"), 10)
        .await
        .expect("searched");
    assert_eq!(ids(&writer, "MATCH (r:Record) RETURN r.id"), ["r1"]);
    assert_eq!(ids(&writer, "MATCH (f:Fact) RETURN f.text"), ["미팅은 3시"]);

    holds.store(true, Ordering::SeqCst);
    writer
        .add_fact(fact("점심은 국수", "r2"))
        .await
        .expect("written once it holds the right again");
    assert_eq!(ids(&writer, "MATCH (r:Record) RETURN r.id"), ["r1", "r2"]);
}

const STEPPED_DOWN_IN_OLDER_FORMATS: [&[u8]; 2] = [
    include_bytes!("../fixtures/stepped-down-in-format-17.rhizodb"),
    include_bytes!("../fixtures/stepped-down-in-format-18.rhizodb"),
];

fn stepped_down_in(graph: &[u8], config: &MemoryConfig) {
    said_as(config, "r1", "같이 들은 말");
    std::fs::write(&config.graph, graph).expect("written");
}

#[tokio::test]
async fn a_pc_that_stepped_down_in_an_older_graph_format_upgrades_it_once_it_leads() {
    for graph in STEPPED_DOWN_IN_OLDER_FORMATS {
        let config = following(config());
        stepped_down_in(graph, &config);
        let memory = memory(config);

        memory.follow(&[]).expect("follows");
        memory.lead("a").expect("leads");

        assert_eq!(ids(&memory, "MATCH (f:Fact) RETURN f.text"), ["옛 사실"]);
        memory.add_fact(fact("새 사실", "r1")).await.expect("added");
    }
}

#[tokio::test]
async fn a_pc_that_runs_alone_writes_a_graph_it_stepped_down_from_in_an_older_format() {
    for graph in STEPPED_DOWN_IN_OLDER_FORMATS {
        let config = config();
        stepped_down_in(graph, &config);
        let memory = memory(config);

        assert!(memory.leads());
        assert!(
            memory
                .found("같이", 10, None)
                .expect("searched")
                .contains("같이 들은 말")
        );
        assert_eq!(ids(&memory, "MATCH (f:Fact) RETURN f.text"), ["옛 사실"]);
    }
}

#[tokio::test]
async fn a_pc_that_follows_in_an_older_graph_format_takes_the_writers_upgrade() {
    for graph in STEPPED_DOWN_IN_OLDER_FORMATS {
        let a_config = following(config());
        stepped_down_in(graph, &a_config);
        let a = memory(a_config);
        a.lead("a").expect("leads");
        let b_config = following(config());
        stepped_down_in(graph, &b_config);
        let b = memory(b_config.clone());

        sync(&a, &b, &b_config, "b");
        a.add_fact(fact("새 사실", "r1")).await.expect("added");
        sync(&a, &b, &b_config, "b");

        assert_eq!(
            ids(&b, "MATCH (f:Fact) RETURN f.text"),
            ["새 사실", "옛 사실"]
        );
    }
}

fn person(name: &str) -> super::super::EntityName {
    super::super::EntityName {
        kind: String::from("person"),
        name: name.to_owned(),
    }
}

#[tokio::test]
async fn what_a_losing_writer_split_apart_is_split_again_by_the_writer() {
    let a_config = config();
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    let kept = a
        .add_fact(fact("커피는 아이스로 마신다", "r1"))
        .await
        .expect("added");
    let absorbed = a
        .add_fact(fact("아이스 커피를 마신다", "r1"))
        .await
        .expect("added");
    a.tidy_facts(
        1,
        Vec::new(),
        Tidying {
            merges: vec![(kept.clone(), vec![absorbed.clone()])],
            ..Tidying::default()
        },
    )
    .await
    .expect("absorbed");
    let about = |text: &str, name: &str| {
        let mut told = fact(text, "r1");
        told.about = vec![person(name)];
        told
    };
    a.add_fact(about("어머니는 부산에 산다", "어머니"))
        .await
        .expect("added");
    a.add_fact(about("엄마는 산책한다", "엄마"))
        .await
        .expect("added");
    let entity = |memory: &Memory, name: &str| {
        memory
            .whole_map()
            .expect("mapped")
            .entities
            .into_iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id)
            .expect(name)
    };
    let (mother, mom) = (entity(&a, "어머니"), entity(&a, "엄마"));
    a.tidy_entities(
        1,
        Vec::new(),
        joined(vec![(mother.clone(), vec![mom.clone()])]),
    )
    .await
    .expect("joined");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");

    b.lead("b").expect("b also leads while cut off");
    assert!(b.split_fact(&absorbed).expect("split"));
    let alias = ids(&b, "MATCH (a:Alias) RETURN a.id");
    assert!(b.split_alias(&alias[0]).expect("split"));

    b.follow(&[]).expect("b steps down");
    assert!(sync(&a, &b, &b_config, "b"), "b takes a's whole graph");
    let owed = b.redo_owed(10).expect("owed");
    assert_eq!(owed.len(), 2, "both splits are owed: {owed:?}");
    let taken = a.take_redo(owed).expect("taken");
    b.drop_redo(&taken).expect("dropped");
    filled(&a).await;

    assert_eq!(
        a.kept_apart(vec![kept.clone(), absorbed.clone()])
            .await
            .expect("read"),
        [(kept.clone().min(absorbed.clone()), kept.max(absorbed))]
    );
    assert!(ids(&a, "MATCH (:Fact)-[:ABSORBS]->(f:Fact) RETURN f.id").is_empty());
    assert!(ids(&a, "MATCH (a:Alias) RETURN a.id").is_empty());
    assert_eq!(
        a.entities_kept_apart(vec![mother.clone(), mom.clone()])
            .await
            .expect("read"),
        [(mother.clone().min(mom.clone()), mother.max(mom))]
    );
    assert!(a.redo_owed(10).expect("owed").is_empty());
}

#[tokio::test]
async fn what_the_owner_erases_and_splits_on_a_pc_that_follows_is_made_by_the_writer() {
    let a_config = config();
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    let kept = a
        .add_fact(fact("커피는 아이스로 마신다", "r1"))
        .await
        .expect("added");
    let absorbed = a
        .add_fact(fact("아이스 커피를 마신다", "r1"))
        .await
        .expect("added");
    let erased = a
        .add_fact(fact("주말에 부산 간다", "r1"))
        .await
        .expect("added");
    a.tidy_facts(
        1,
        Vec::new(),
        Tidying {
            merges: vec![(kept.clone(), vec![absorbed.clone()])],
            ..Tidying::default()
        },
    )
    .await
    .expect("absorbed");
    let about = |text: &str, name: &str| {
        let mut told = fact(text, "r1");
        told.about = vec![person(name)];
        told
    };
    a.add_fact(about("어머니는 부산에 산다", "어머니"))
        .await
        .expect("added");
    a.add_fact(about("엄마는 산책한다", "엄마"))
        .await
        .expect("added");
    let entity = |memory: &Memory, name: &str| {
        memory
            .whole_map()
            .expect("mapped")
            .entities
            .into_iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id)
            .expect(name)
    };
    let (mother, mom) = (entity(&a, "어머니"), entity(&a, "엄마"));
    a.tidy_entities(
        1,
        Vec::new(),
        joined(vec![(mother.clone(), vec![mom.clone()])]),
    )
    .await
    .expect("joined");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    assert!(!b.leads());

    assert!(b.erase_fact(&erased).expect("passed on"));
    assert!(b.split_fact(&absorbed).expect("passed on"));
    let alias = ids(&b, "MATCH (a:Alias) RETURN a.id");
    assert!(b.split_alias(&alias[0]).expect("passed on"));
    assert!(!b.erase_fact("없는 사실").expect("nothing to erase"));
    assert!(!b.split_fact(&kept).expect("nothing to split"));
    assert!(!b.split_alias("없는 별칭").expect("nothing to split"));
    assert!(
        !ids(&b, "MATCH (f:Fact) RETURN f.id").is_empty() && !alias.is_empty(),
        "the copy waits for the writer's graph"
    );

    let owed = b.redo_owed(10).expect("owed");
    assert_eq!(
        owed,
        [
            Redo::Erase { id: erased.clone() },
            Redo::SplitFact {
                keep: kept.clone(),
                id: absorbed.clone(),
            },
            Redo::SplitEntity {
                keep: mother.clone(),
                entity: mom.clone(),
            },
        ]
    );
    let taken = a.take_redo(owed).expect("taken");
    b.drop_redo(&taken).expect("dropped");
    filled(&a).await;
    assert!(a.redo_owed(10).expect("owed").is_empty());
    sync(&a, &b, &b_config, "b");

    for pc in [&a, &b] {
        assert!(
            ids(
                pc,
                &format!("MATCH (f:Fact {{id: '{erased}'}}) RETURN f.id")
            )
            .is_empty()
        );
        assert!(ids(pc, "MATCH (:Fact)-[:ABSORBS]->(f:Fact) RETURN f.id").is_empty());
        assert!(ids(pc, "MATCH (a:Alias) RETURN a.id").is_empty());
    }
    assert_eq!(
        b.kept_apart(vec![kept.clone(), absorbed.clone()])
            .await
            .expect("read"),
        [(kept.clone().min(absorbed.clone()), kept.max(absorbed))]
    );
    assert_eq!(
        b.entities_kept_apart(vec![mother.clone(), mom.clone()])
            .await
            .expect("read"),
        [(mother.clone().min(mom.clone()), mother.max(mom))]
    );
}

#[tokio::test]
async fn an_erase_owed_after_a_put_of_the_same_fact_takes_its_place() {
    let config = config();
    said_as(&config, "r1", "들은 말");
    let a = memory(config);
    a.lead("a").expect("leads");
    let id = a.add_fact(fact("한 사실", "r1")).await.expect("added");
    let put = Redo::Put {
        id: id.clone(),
        fact: fact("한 사실", "r1"),
        created_ms: 1,
    };
    a.follow(&[]).expect("follows");
    a.take_redo(vec![put]).expect("owed");
    assert!(a.erase_fact(&id).expect("passed on"));
    assert_eq!(
        a.redo_owed(10).expect("owed"),
        [Redo::Erase { id: id.clone() }]
    );
}

#[tokio::test]
async fn memory_only_read_refuses_the_owners_edits() {
    let config = config();
    said_as(&config, "r1", "들은 말");
    let a = memory(config.clone());
    a.lead("a").expect("leads");
    let id = a.add_fact(fact("한 사실", "r1")).await.expect("added");
    let reader = Memory::read_only(MemoryConfig {
        read_only: true,
        ..config
    });
    assert!(reader.erase_fact(&id).is_err());
    assert!(reader.split_fact(&id).is_err());
    assert!(reader.split_alias(&id).is_err());
    assert!(reader.redo_owed(10).expect("owed").is_empty());
}

#[tokio::test]
async fn an_erase_owed_while_a_put_of_it_is_on_its_way_outlives_the_puts_answer() {
    let a_config = config();
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    let x = a
        .add_fact(fact("주말에 부산 간다", "r1"))
        .await
        .expect("added");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    b.take_redo(vec![Redo::Put {
        id: x.clone(),
        fact: fact("주말에 부산 간다", "r1"),
        created_ms: 1,
    }])
    .expect("owed");
    let sent = b.redo_owed(10).expect("owed");

    assert!(b.erase_fact(&x).expect("passed on"));
    let taken = a.take_redo(sent).expect("taken");
    b.drop_redo(&taken).expect("dropped");

    assert_eq!(b.redo_owed(10).expect("owed"), [Redo::Erase { id: x }]);
}

#[tokio::test]
async fn a_split_from_a_pc_that_follows_takes_the_fact_out_of_whatever_absorbs_it_now() {
    let a_config = config();
    said_as(&a_config, "r1", "같이 들은 말");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    let first = a
        .add_fact(fact("커피는 아이스로 마신다", "r1"))
        .await
        .expect("added");
    let second = a
        .add_fact(fact("커피는 차갑게 마신다", "r1"))
        .await
        .expect("added");
    let absorbed = a
        .add_fact(fact("아이스 커피를 마신다", "r1"))
        .await
        .expect("added");
    a.tidy_facts(
        1,
        Vec::new(),
        Tidying {
            merges: vec![(first.clone(), vec![absorbed.clone()])],
            ..Tidying::default()
        },
    )
    .await
    .expect("absorbed");
    let b_config = following(config());
    said_as(&b_config, "r1", "같이 들은 말");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    assert!(a.split_fact(&absorbed).expect("split"));
    a.tidy_facts(
        1,
        Vec::new(),
        Tidying {
            merges: vec![(second.clone(), vec![absorbed.clone()])],
            ..Tidying::default()
        },
    )
    .await
    .expect("absorbed again");

    assert!(b.split_fact(&absorbed).expect("passed on"));
    let taken = a.take_redo(b.redo_owed(10).expect("owed")).expect("taken");
    b.drop_redo(&taken).expect("dropped");
    filled(&a).await;

    assert!(ids(&a, "MATCH (:Fact)-[:ABSORBS]->(f:Fact) RETURN f.id").is_empty());
}

#[tokio::test]
async fn keeping_a_passed_fact_on_a_pc_that_follows_reaches_the_writer() {
    let a_config = config();
    said_as(&a_config, "r1", "20일에 치과 가");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    let plan = a
        .add_fact(fact("12월 20일에 치과에 간다", "r1"))
        .await
        .expect("added");
    a.tidy_facts(
        1,
        Vec::new(),
        Tidying {
            passes: vec![(plan.clone(), i64::MAX - 1)],
            ..Tidying::default()
        },
    )
    .await
    .expect("tidied");
    a.end_passed_facts(i64::MAX).await.expect("swept");
    let b_config = following(config());
    said_as(&b_config, "r1", "20일에 치과 가");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    assert!(b.fact_detail(&plan).expect("read").expect("there").passed);

    assert!(b.split_fact(&plan).expect("passed on"));
    let taken = a.take_redo(b.redo_owed(10).expect("owed")).expect("taken");
    b.drop_redo(&taken).expect("dropped");
    filled(&a).await;

    let kept = a.fact_detail(&plan).expect("read").expect("there");
    assert_eq!(kept.fact.valid_to_ms, None);
    assert!(!kept.passed);
}

#[tokio::test]
async fn taking_an_entity_out_of_a_group_on_a_pc_that_follows_reaches_the_writer() {
    let a_config = config();
    said_as(&a_config, "r1", "엄마는 부산에 살아");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    let mut told = fact("엄마는 부산에 산다", "r1");
    told.about = vec![person("엄마")];
    a.add_fact(told).await.expect("added");
    let groups = |memory: &Memory| {
        memory
            .whole_map()
            .expect("mapped")
            .entities
            .into_iter()
            .map(|entity| (entity.id, entity.groups))
            .next()
            .expect("an entity")
    };
    let (mom, _) = groups(&a);
    a.tidy_entities(
        1,
        Vec::new(),
        super::super::EntityTidying {
            joins: Vec::new(),
            groups: vec![(mom.clone(), String::from("가족"))],
        },
    )
    .await
    .expect("tidied");
    let b_config = following(config());
    said_as(&b_config, "r1", "엄마는 부산에 살아");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    assert!(!b.leads());

    assert!(b.leave_group(&mom, "가족").expect("passed on"));
    assert!(!b.leave_group(&mom, "동창").expect("never in it"));
    let owed = b.redo_owed(10).expect("owed");
    assert_eq!(
        owed,
        [Redo::LeaveGroup {
            entity: mom.clone(),
            group: String::from("가족"),
        }]
    );
    let taken = a.take_redo(owed).expect("taken");
    b.drop_redo(&taken).expect("dropped");
    filled(&a).await;

    assert_eq!(groups(&a), (mom.clone(), Vec::new()));
    assert_eq!(
        ids(&a, "MATCH (o:Outside) RETURN o.entity"),
        std::slice::from_ref(&mom)
    );
    let state = a.lock();
    assert!(
        state
            .graph
            .as_ref()
            .expect("an open graph")
            .written()
            .expect("read")
            .contains(&Redo::LeaveGroup {
                entity: mom,
                group: String::from("가족"),
            }),
        "a graph that loses its place still owes what the owner took out"
    );
}

#[tokio::test]
async fn splitting_a_group_name_on_a_pc_that_follows_reaches_the_writer() {
    let a_config = config();
    said_as(&a_config, "r1", "엄마랑 아빠");
    let a = memory(a_config.clone());
    a.lead("a").expect("leads");
    for (text, name) in [
        ("엄마는 부산에 산다", "엄마"),
        ("아빠는 낚시를 한다", "아빠"),
    ] {
        let mut told = fact(text, "r1");
        told.about = vec![person(name)];
        a.add_fact(told).await.expect("added");
    }
    let entity = |memory: &Memory, name: &str| {
        memory
            .whole_map()
            .expect("mapped")
            .entities
            .into_iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id)
            .expect(name)
    };
    let (mom, dad) = (entity(&a, "엄마"), entity(&a, "아빠"));
    a.tidy_entities(
        1,
        Vec::new(),
        super::super::EntityTidying {
            joins: Vec::new(),
            groups: vec![
                (mom, String::from("가족")),
                (dad, String::from("우리 가족")),
            ],
        },
    )
    .await
    .expect("grouped");
    let groups = |memory: &Memory| {
        let mut held: Vec<(String, String)> = rows(memory, "MATCH (g:Group) RETURN g.name, g.id")
            .iter()
            .filter_map(|row| Some((graph::text(&row[0])?, graph::text(&row[1])?)))
            .collect();
        held.sort();
        held
    };
    let found = groups(&a);
    let (family, ours) = (found[0].1.clone(), found[1].1.clone());
    a.join_groups(1, Vec::new(), vec![(family.clone(), vec![ours.clone()])])
        .await
        .expect("joined");
    let b_config = following(config());
    said_as(&b_config, "r1", "엄마랑 아빠");
    let b = memory(b_config.clone());
    sync(&a, &b, &b_config, "b");
    assert!(!b.leads());

    let name = ids(&b, "MATCH (n:GroupName) RETURN n.id");
    assert!(b.split_group_name(&name[0]).expect("passed on"));
    assert!(!b.split_group_name("없는 이름").expect("nothing to split"));
    let owed = b.redo_owed(10).expect("owed");
    assert_eq!(
        owed,
        [Redo::SplitGroup {
            keep: family.clone(),
            group: ours.clone(),
        }]
    );
    let taken = a.take_redo(owed).expect("taken");
    b.drop_redo(&taken).expect("dropped");
    filled(&a).await;

    assert_eq!(groups(&a).len(), 2);
    assert_eq!(
        a.groups_kept_apart(vec![family.clone(), ours.clone()])
            .await
            .expect("read"),
        [(family.clone().min(ours.clone()), family.max(ours))]
    );
    assert!(a.redo_owed(10).expect("owed").is_empty());
}

#[tokio::test]
async fn a_backup_opens_as_the_graph_it_was_made_from() {
    let config = config();
    let writer = memory(config.clone());
    writer.lead("here").expect("leads");
    said_as(&config, "m1", "시장에 가야 해");
    writer
        .add_fact(fact("우산을 산다", "m1"))
        .await
        .expect("kept");
    drop(writer);

    let to = config.graph.with_file_name("backup.rhizodb");
    let reader = Memory::read_only(MemoryConfig {
        read_only: true,
        ..config.clone()
    });
    assert_eq!(reader.backup_to(&to), Ok(true));

    let copied = Memory::read_only(MemoryConfig {
        graph: to,
        read_only: true,
        ..config
    });
    let texts: Vec<String> = copied
        .latest_facts(10)
        .expect("facts")
        .into_iter()
        .map(|fact| fact.text)
        .collect();
    assert_eq!(texts, ["우산을 산다"]);
}

#[test]
fn there_is_nothing_to_back_up_before_a_graph_is_made() {
    let config = MemoryConfig {
        read_only: true,
        ..config()
    };
    let to = config.graph.with_file_name("backup.rhizodb");
    assert_eq!(Memory::read_only(config).backup_to(&to), Ok(false));
    assert!(!to.exists());
}
