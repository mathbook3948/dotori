use rusqlite::Connection;
use rusqlite::params;

use super::super::EntityName;
use super::super::FactSource;
use super::super::MemoryConfig;
use super::super::tests::config;
use super::super::tests::forget_in_record;
use super::super::tests::memory;
use super::*;

fn said(config: &MemoryConfig, rows: &[(&str, i64, &str, &str)]) {
    std::fs::create_dir_all(&config.record).expect("made");
    let record = Connection::open(config.record.join("2023.sqlite3")).expect("opened");
    record
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS records (id TEXT PRIMARY KEY, device TEXT NOT NULL, \
             at_ms INTEGER NOT NULL, kind TEXT NOT NULL, channel TEXT, place TEXT, sender_id TEXT, \
             sender_name TEXT, role TEXT, text TEXT, line TEXT NOT NULL) WITHOUT ROWID; \
             CREATE TABLE IF NOT EXISTS arrived (seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE)",
        )
        .expect("made");
    for (id, at_ms, role, text) in rows {
        let kind = if *role == "assistant" {
            "acted"
        } else {
            "heard"
        };
        record
            .execute(
                "INSERT INTO records (id, device, at_ms, kind, channel, place, role, text, line) \
                 VALUES (?1, 'pc', ?2, ?3, 'app', 'main', ?4, ?5, '{}')",
                params![id, at_ms, kind, role, text],
            )
            .expect("inserted");
        record
            .execute("INSERT INTO arrived (id) VALUES (?1)", [id])
            .expect("arrived");
    }
}

fn found(text: &str, evidence: &[&str], replaces: Option<&str>) -> Extracted {
    Extracted {
        known: None,
        replaces: replaces.map(str::to_owned),
        fact: NewFact {
            text: text.to_owned(),
            valid_from_ms: 5_000,
            source: FactSource::Extracted,
            about: vec![EntityName {
                kind: String::from("person"),
                name: String::from("엄마"),
            }],
            mentions: Vec::new(),
            evidence: evidence.iter().map(|id| (*id).to_owned()).collect(),
            style: 0,
        },
    }
}

fn ids(unread: &[RecordLine]) -> Vec<&str> {
    unread.iter().map(|record| record.id.as_str()).collect()
}

fn all(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[tokio::test]
async fn unread_records_come_oldest_first_until_they_are_marked_read() {
    let config = config();
    said(
        &config,
        &[
            ("b", 2_000, "assistant", "네"),
            ("a", 1_000, "owner", "엄마 생일은 5월 3일이야"),
            ("c", 3_000, "owner", "고마워"),
        ],
    );
    let memory = memory(config);

    let first = memory.unextracted(2).await.expect("read");
    assert_eq!(ids(&first), ["a", "b"]);
    assert_eq!(first[0].role.as_deref(), Some("owner"));
    assert_eq!(first[0].kind, "heard");
    assert_eq!(first[1].text.as_deref(), Some("네"));

    let kept = memory
        .keep_extracted(all(&["a", "b"]), Vec::new())
        .await
        .expect("kept");

    assert!(kept.is_empty());
    assert_eq!(ids(&memory.unextracted(10).await.expect("read")), ["c"]);
}

#[tokio::test]
async fn an_unread_message_names_the_pc_it_was_typed_on() {
    let config = config();
    said(&config, &[("a", 1_000, "owner", "이 PC는 회사 PC야")]);
    let record = Connection::open(config.record.join("2023.sqlite3")).expect("opened");
    record
        .execute(
            "INSERT INTO records (id, device, at_ms, kind, channel, place, role, text, line) \
             VALUES ('b', 'pc', 2000, 'heard', 'app', 'main', 'owner', '집이야', ?1)",
            [r#"{"at_ms":2000,"entry":{"kind":"heard","thread":1,"message":{"pc":"desktop-example"}}}"#],
        )
        .expect("inserted");
    record
        .execute("INSERT INTO arrived (id) VALUES ('b')", [])
        .expect("arrived");
    let memory = memory(config);

    let unread = memory.unextracted(10).await.expect("read");

    let pcs: Vec<Option<&str>> = unread.iter().map(|record| record.pc.as_deref()).collect();
    assert_eq!(pcs, [None, Some("desktop-example")]);
}

#[tokio::test]
async fn the_messages_read_before_one_come_with_the_channel_they_belong_to() {
    let config = config();
    said(&config, &[("a", 1_000, "owner", "엄마 생일은 5월 3일이야")]);
    let record = Connection::open(config.record.join("2023.sqlite3")).expect("opened");
    record
        .execute(
            "INSERT INTO records (id, device, at_ms, kind, channel, place, role, text, line) \
             VALUES ('b', 'pc', 2000, 'heard', 'app', 'work', 'owner', '회의는 3시야', ?1)",
            [r#"{"at_ms":2000,"topic":"work","entry":{"kind":"heard"}}"#],
        )
        .expect("inserted");
    record
        .execute("INSERT INTO arrived (id) VALUES ('b')", [])
        .expect("arrived");
    said(
        &config,
        &[
            ("c", 3_000, "owner", "고마워"),
            ("d", 4_000, "owner", "그거 4일이야"),
        ],
    );
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    memory
        .keep_extracted(all(&["a", "b"]), Vec::new())
        .await
        .expect("kept");

    let before = memory
        .read_before(String::from("d"), 10)
        .await
        .expect("read");

    assert_eq!(ids(&before), ["a", "b"], "c is not read yet");
    assert_eq!(before[0].topic, None);
    assert_eq!(before[1].topic.as_deref(), Some("work"));
    let near = memory
        .read_before(String::from("d"), 2)
        .await
        .expect("read");
    assert_eq!(ids(&near), ["b"]);
}

#[tokio::test]
async fn what_was_said_after_a_record_that_arrived_late_is_not_before_it() {
    let config = config();
    said(
        &config,
        &[
            ("a", 1_000, "owner", "점심은 김밥이야"),
            ("c", 3_000, "owner", "발표는 31일이야"),
            ("b", 2_000, "owner", "그거 비빔밥으로 바꿨어"),
        ],
    );
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    memory
        .keep_extracted(all(&["a", "c"]), Vec::new())
        .await
        .expect("kept");

    let before = memory
        .read_before(String::from("b"), 10)
        .await
        .expect("read");

    assert_eq!(ids(&before), ["a"]);
}

#[tokio::test]
async fn a_fact_rests_only_on_the_owners_words_that_are_still_in_memory() {
    let config = config();
    said(
        &config,
        &[
            ("o1", 1_000, "owner", "엄마 생일은 5월 3일이야"),
            ("a1", 2_000, "assistant", "엄마는 커피를 좋아하세요"),
            ("o2", 3_000, "owner", "엄마는 부산에 사셔"),
        ],
    );
    let memory = memory(config.clone());
    memory.unextracted(10).await.expect("caught up");
    forget_in_record(&config, "o2");

    let kept = memory
        .keep_extracted(
            all(&["o1", "a1", "o2"]),
            vec![
                found("엄마 생일은 5월 3일이다", &["o1", "a1"], None),
                found("엄마는 커피를 좋아한다", &["a1"], None),
                found("엄마는 부산에 산다", &["o2"], None),
                found("엄마는 서울에 산다", &["missing"], None),
            ],
        )
        .await
        .expect("kept");

    assert_eq!(kept.len(), 1);
    let facts = memory.facts(&kept).expect("facts");
    assert_eq!(facts[0].text, "엄마 생일은 5월 3일이다");
    assert_eq!(facts[0].evidence, ["o1"]);
    assert_eq!(facts[0].source, FactSource::Extracted);
    assert_eq!(facts[0].about, ["엄마"]);
    assert!(memory.unextracted(10).await.expect("read").is_empty());
}

#[tokio::test]
async fn a_fact_replaces_one_in_force_and_never_one_that_ended() {
    let config = config();
    said(
        &config,
        &[
            ("o1", 1_000, "owner", "엄마는 서울에 사셔"),
            ("o2", 9_000, "owner", "엄마 부산으로 이사 가셨어"),
        ],
    );
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    let seoul = memory
        .keep_extracted(
            all(&["o1"]),
            vec![found("엄마는 서울에 산다", &["o1"], None)],
        )
        .await
        .expect("kept")
        .remove(0);

    let busan = memory
        .keep_extracted(
            all(&["o2"]),
            vec![found("엄마는 부산에 산다", &["o2"], Some(&seoul))],
        )
        .await
        .expect("kept");
    let again = memory
        .keep_extracted(
            Vec::new(),
            vec![found("엄마는 대구에 산다", &["o2"], Some(&seoul))],
        )
        .await
        .expect("kept");

    assert_eq!(busan.len(), 1);
    assert!(again.is_empty(), "an ended fact is not replaced twice");
    let ended = memory.facts(std::slice::from_ref(&seoul)).expect("facts");
    assert_eq!(ended[0].valid_to_ms, Some(5_000));
    assert_eq!(memory.facts(&busan).expect("facts")[0].valid_to_ms, None);
}

#[tokio::test]
async fn a_known_fact_that_already_says_the_change_takes_the_place_of_the_old_one() {
    let config = config();
    said(
        &config,
        &[
            ("o1", 1_000, "owner", "엄마는 서울에 사셔"),
            ("o2", 9_000, "owner", "엄마 부산으로 이사 가셨어"),
        ],
    );
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    let seoul = memory
        .keep_extracted(
            all(&["o1"]),
            vec![found("엄마는 서울에 산다", &["o1"], None)],
        )
        .await
        .expect("kept")
        .remove(0);
    let busan = memory
        .add_fact(NewFact {
            source: FactSource::Told,
            about: Vec::new(),
            evidence: all(&["o1"]),
            ..found("어머니 댁은 부산이다", &[], None).fact
        })
        .await
        .expect("told");

    let kept = memory
        .keep_extracted(
            all(&["o2"]),
            vec![Extracted {
                known: Some(busan.clone()),
                ..found("엄마는 부산에 산다", &["o2"], Some(&seoul))
            }],
        )
        .await
        .expect("kept");

    assert_eq!(kept, std::slice::from_ref(&busan));
    let facts = memory.facts(&[seoul, busan]).expect("facts");
    assert_eq!(facts[0].valid_to_ms, Some(5_000));
    assert_eq!(facts[1].valid_to_ms, None);
    assert_eq!(facts[1].text, "어머니 댁은 부산이다");
    assert_eq!(facts[1].evidence, ["o1", "o2"]);
    assert_eq!(facts[1].about, ["엄마"]);
}

#[tokio::test]
async fn a_fact_replaced_by_one_true_before_it_ends_as_it_began() {
    let config = config();
    said(&config, &[("o1", 1_000, "owner", "엄마는 부산에 사셔")]);
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    let fact = async |text: &str, valid_from_ms| {
        memory
            .add_fact(NewFact {
                valid_from_ms,
                evidence: all(&["o1"]),
                ..found(text, &[], None).fact
            })
            .await
            .expect("put")
    };
    let busan = fact("어머니 댁은 부산이다", 2_000).await;
    let seoul = fact("엄마는 서울에 산다", 7_000).await;

    memory
        .keep_extracted(
            all(&["o1"]),
            vec![Extracted {
                known: Some(busan),
                ..found("엄마는 부산에 산다", &["o1"], Some(&seoul))
            }],
        )
        .await
        .expect("kept");

    let facts = memory.facts(&[seoul]).expect("facts");
    assert_eq!(facts[0].valid_from_ms, 7_000);
    assert_eq!(facts[0].valid_to_ms, Some(7_000));
}

#[tokio::test]
async fn a_change_is_put_anew_when_the_known_fact_that_says_it_is_gone() {
    let config = config();
    said(
        &config,
        &[
            ("o1", 1_000, "owner", "엄마는 서울에 사셔"),
            ("o2", 9_000, "owner", "엄마 부산으로 이사 가셨어"),
        ],
    );
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    let seoul = memory
        .keep_extracted(
            all(&["o1"]),
            vec![found("엄마는 서울에 산다", &["o1"], None)],
        )
        .await
        .expect("kept")
        .remove(0);

    let kept = memory
        .keep_extracted(
            all(&["o2"]),
            vec![Extracted {
                known: Some(String::from("gone")),
                ..found("엄마는 부산에 산다", &["o2"], Some(&seoul))
            }],
        )
        .await
        .expect("kept");

    let facts = memory.facts(&[seoul, kept[0].clone()]).expect("facts");
    assert_eq!(facts[0].valid_to_ms, Some(5_000));
    assert_eq!(facts[1].text, "엄마는 부산에 산다");
}

#[tokio::test]
async fn one_write_replaces_a_fact_only_once() {
    let config = config();
    said(
        &config,
        &[
            ("o1", 1_000, "owner", "엄마는 서울에 사셔"),
            ("o2", 9_000, "owner", "엄마 부산으로 이사 가셨어"),
        ],
    );
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    let seoul = memory
        .keep_extracted(
            all(&["o1"]),
            vec![found("엄마는 서울에 산다", &["o1"], None)],
        )
        .await
        .expect("kept")
        .remove(0);

    let kept = memory
        .keep_extracted(
            all(&["o2"]),
            vec![
                found("엄마는 부산에 산다", &["o2"], Some(&seoul)),
                found("엄마는 부산 해운대에 산다", &["o2"], Some(&seoul)),
            ],
        )
        .await
        .expect("kept");

    assert_eq!(kept.len(), 1);
    assert_eq!(
        memory.facts(&kept).expect("facts")[0].text,
        "엄마는 부산에 산다"
    );
}

#[tokio::test]
async fn the_same_words_join_the_fact_in_force_instead_of_a_second_one() {
    let config = config();
    said(
        &config,
        &[
            ("o1", 1_000, "owner", "엄마는 서울에 사셔"),
            ("o2", 2_000, "owner", "엄마 아직 서울에 사셔"),
            ("o3", 3_000, "owner", "엄마 서울 사셔"),
        ],
    );
    let memory = memory(config);
    memory.unextracted(10).await.expect("caught up");
    let seoul = memory
        .keep_extracted(
            all(&["o1"]),
            vec![found("엄마는 서울에 산다", &["o1"], None)],
        )
        .await
        .expect("kept")
        .remove(0);

    let joined = memory
        .keep_extracted(
            all(&["o2", "o3"]),
            vec![
                found("엄마는 서울에 산다", &["o2"], None),
                found("엄마는 서울에 산다", &["o3"], Some(&seoul)),
            ],
        )
        .await
        .expect("kept");

    assert_eq!(joined, [seoul.clone(), seoul.clone()]);
    let fact = memory.facts(&[seoul]).expect("facts").remove(0);
    assert_eq!(fact.valid_to_ms, None);
    assert_eq!(fact.evidence, ["o1", "o2", "o3"]);
}

#[tokio::test]
async fn memory_that_only_reads_keeps_nothing() {
    let config = MemoryConfig {
        read_only: true,
        ..config()
    };
    assert!(
        memory(config)
            .keep_extracted(Vec::new(), Vec::new())
            .await
            .is_err()
    );
}

fn told(text: &str, about: &[(&str, &str)]) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: about
            .iter()
            .map(|(kind, name)| EntityName {
                kind: (*kind).to_owned(),
                name: (*name).to_owned(),
            })
            .collect(),
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

#[tokio::test]
async fn extraction_sees_the_entities_the_owner_names_then_those_of_known_facts_then_the_most_named()
 {
    let config = config();
    super::super::tests::record(&config, &[("heard", Some("owner"), Some("말"))]);
    let memory = memory(config);
    let organization = ("organization", "누리상사");
    let trip = ("place", "오사카");
    for (text, about) in [
        ("누리상사에서 일한다", vec![organization]),
        ("누리상사 점심시간은 열두 시다", vec![organization]),
        ("누리상사 사내 포털은 두 개다", vec![organization]),
        ("오사카 여행을 간다", vec![trip]),
        ("동생 이름은 하늘이다", vec![("person", "하늘")]),
        (
            "하늘이는 초코를 좋아한다",
            vec![("person", "하늘"), ("thing", "초코")],
        ),
        ("바다는 고양이다", vec![("thing", "바다")]),
        ("녹차 대신 차를 마신다", vec![("thing", "차")]),
        ("동생은 대학생이다", vec![("person", "동생")]),
    ] {
        memory.add_fact(told(text, &about)).await.expect("added");
    }
    let osaka_fact = memory
        .search_facts(String::from("오사카"), 1)
        .await
        .expect("found")
        .facts[0]
        .id
        .clone();
    let map = memory.whole_map().expect("mapped");
    let id = |name: &str| {
        map.entities
            .iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id.clone())
            .expect(name)
    };
    memory
        .tidy_entities(
            1,
            Vec::new(),
            super::super::tests::joined(vec![(id("하늘"), vec![id("동생")])]),
        )
        .await
        .expect("joined");
    let names =
        |cards: Vec<EntityCard>| cards.into_iter().map(|card| card.name).collect::<Vec<_>>();

    let shown = memory
        .known_entities(vec![String::from("바다 밥 줬어")], vec![osaka_fact], 4)
        .await
        .expect("shown");

    assert_eq!(names(shown), ["바다", "오사카", "누리상사", "하늘"]);
    let other_name = memory
        .known_entities(vec![String::from("동생 왔어")], Vec::new(), 1)
        .await
        .expect("shown");
    assert_eq!(names(other_name), ["하늘"]);
    let one_letter = memory
        .known_entities(vec![String::from("차 마셨어")], Vec::new(), 1)
        .await
        .expect("shown");
    assert_eq!(
        names(one_letter),
        ["누리상사"],
        "a one-letter name is not looked for"
    );
}
