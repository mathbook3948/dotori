use std::sync::atomic::Ordering;

use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::params;
use serde_json::Value;
use serde_json::json;

use super::*;

pub(super) fn config() -> MemoryConfig {
    let folder = dotori_testing::folder("memory");
    MemoryConfig {
        record: folder.join("record"),
        graph: folder.join("graph.rhizodb"),
        dictionaries: folder.join("dictionaries"),
        embedding: None,
        follows: false,
        read_only: false,
    }
}

pub(super) fn record(config: &MemoryConfig, rows: &[(&str, Option<&str>, Option<&str>)]) {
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
    for (kind, sender, text) in rows {
        let held: i64 = record
            .query_row("SELECT count(*) FROM records", [], |row| row.get(0))
            .expect("counted");
        record
            .execute(
                "INSERT INTO records (id, device, at_ms, kind, channel, place, sender_name, role, text, line) \
                 VALUES (?1, 'pc', 1700000000123, ?2, 'slack', 'C1', ?3, ?4, ?5, '{}')",
                params![format!("r{:04}", held + 1), kind, sender, sender.map(|_| "other"), text],
            )
            .expect("inserted");
        record
            .execute(
                "INSERT INTO arrived (id) VALUES (?1)",
                [format!("r{:04}", held + 1)],
            )
            .expect("arrived");
    }
}

pub(super) fn memory(config: MemoryConfig) -> Arc<Memory> {
    Memory::make(config, None)
}

pub(super) fn joined(joins: Vec<(String, Vec<String>)>) -> EntityTidying {
    EntityTidying {
        joins,
        groups: Vec::new(),
    }
}

pub(super) fn rows(memory: &Memory, query: &str) -> Vec<Vec<rhizodb::Value>> {
    let state = memory.lock();
    let graph = state.graph.as_ref().expect("an open graph");
    graph
        .execute(query, &rhizodb::Parameters::new())
        .expect("queried")
        .rows()
        .to_vec()
}

pub(crate) fn named(kind: &str, name: &str) -> EntityName {
    EntityName {
        kind: kind.to_owned(),
        name: name.to_owned(),
    }
}

fn texts(memory: &Memory, query: &str) -> Vec<String> {
    rows(memory, query)
        .iter()
        .filter_map(|row| graph::text(&row[0]))
        .collect()
}

#[test]
fn a_search_finds_records_by_their_words_and_names_them() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("내일 회의는 3시에 해요")),
            ("tool_returned", None, None),
            ("heard", Some("소라"), Some("점심 메뉴 추천해줘")),
        ],
    );
    let memory = memory(config.clone());

    let found = memory.found("회의 언제", 10, None).expect("searched");
    assert_eq!(
        found,
        "[record r0001] 2023-11-14 22:13 UTC in slack C1, 민지 (other): 내일 회의는 3시에 해요"
    );
    assert_eq!(memory.found("민지가", 10, None).expect("by sender"), found);
    assert_eq!(
        memory.found("저녁", 10, None).expect("searched"),
        "Nothing in memory matches."
    );

    record(&config, &[("acted", None, Some("회의 장소는 2층입니다"))]);
    let later = memory.found("회의", 10, None).expect("caught up");
    assert!(
        later.contains("[record r0004]") && later.contains("dotori: 회의 장소"),
        "{later}"
    );
}

#[test]
fn a_long_record_shows_the_part_that_matches() {
    let config = config();
    let filler = "오늘은 별일 없이 지나갔어요. ".repeat(80);
    let text = format!("{filler}\n수영장은 화요일에 쉬어요.\n{filler}");
    record(&config, &[("heard", Some("민지"), Some(&text))]);
    let memory = memory(config);

    let found = memory.found("수영장", 10, None).expect("searched");

    assert!(
        found.starts_with("[record r0001] 2023-11-14 22:13 UTC in slack C1, 민지 (other): … "),
        "{found}"
    );
    assert!(found.contains("수영장은 화요일에 쉬어요."), "{found}");
    assert!(found.ends_with('…'), "{found}");
    assert!(found.chars().count() < 500, "{found}");
}

#[test]
fn nothing_recorded_yet_is_not_an_error() {
    let memory = memory(config());
    assert_eq!(
        memory.found("아무거나", 10, None).expect("searched"),
        "Nothing is recorded yet."
    );
}

#[test]
fn memory_only_read_loads_the_dictionary_when_it_searches_and_not_when_it_lists() {
    let writer = config();
    record(&writer, &[("heard", Some("민지"), Some("회의"))]);
    memory(writer.clone())
        .found("회의", 10, None)
        .expect("searched");
    let folder = dictionary::path(&writer.dictionaries);
    std::fs::create_dir_all(&folder).expect("made");
    std::fs::write(folder.join("metadata.json"), "{}").expect("written");
    let reader = Memory::read_only(writer);
    let tried = || reader.lock().dictionary_failed;

    reader.latest_facts(5).expect("listed");
    reader.overview().expect("counted");
    assert!(!tried(), "listing leaves the dictionary alone");

    reader
        .search_facts_by_words("회의", 5)
        .expect("searched with the plain split");
    assert!(tried(), "searching loads the dictionary");
}

#[test]
fn a_query_of_only_symbols_is_refused() {
    let config = config();
    record(&config, &[("heard", Some("민지"), Some("안녕"))]);
    assert!(memory(config).found("?!", 10, None).is_err());
}

#[test]
fn a_change_of_analyzer_makes_the_words_again() {
    let config = config();
    record(&config, &[("heard", Some("민지"), Some("회의"))]);
    let memory = memory(config);
    assert!(
        memory
            .found("회의", 10, None)
            .expect("searched")
            .contains("r0001")
    );
    rows(
        &memory,
        "MATCH (r:Record) SET r.words = '' WITH r MATCH (m:Meta) SET m.analyzer = 'other'",
    );

    let found = memory.found("회의", 10, None).expect("searched");

    assert!(found.contains("[record r0001]"), "{found}");
}

#[test]
fn times_are_shown_in_utc() {
    assert_eq!(when(0), "1970-01-01 00:00 UTC");
    assert_eq!(when(951_825_600_000), "2000-02-29 12:00 UTC");
    assert_eq!(when(1_767_225_599_000), "2025-12-31 23:59 UTC");
}

#[test]
#[ignore = "needs the Korean dictionary in DOTORI_KO_DIC"]
fn the_korean_dictionary_finds_inflected_words() {
    let path = PathBuf::from(std::env::var("DOTORI_KO_DIC").expect("set"));
    let korean = Analyzer::korean(&path).expect("loaded");
    let terms = korean.terms("내일 회의는 민지네 사무실에서 했었다");
    assert!(terms.contains(&String::from("회의")), "{terms:?}");
    assert!(terms.contains(&String::from("사무실")), "{terms:?}");
    assert!(!terms.contains(&String::from("하")), "{terms:?}");
    assert!(
        !terms.iter().any(|term| term == "는" || term == "에서"),
        "{terms:?}"
    );
}

#[test]
fn a_record_file_without_its_table_yet_is_empty() {
    let config = config();
    std::fs::create_dir_all(&config.record).expect("made");
    Connection::open(config.record.join("2026.sqlite3")).expect("made");
    assert_eq!(
        memory(config).found("회의", 10, None).expect("searched"),
        "Nothing is recorded yet."
    );
}

pub(super) async fn embedding_api(failing: bool) -> String {
    held_embedding_api(failing, None).await
}

async fn held_embedding_api(
    failing: bool,
    held: Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Semaphore>)>,
) -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bound");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let held = held.clone();
            tokio::spawn(async move {
                use tokio::io::AsyncReadExt;
                use tokio::io::AsyncWriteExt;
                let mut read = Vec::new();
                let mut buffer = [0u8; 4096];
                let body = loop {
                    let got = stream.read(&mut buffer).await.expect("read");
                    read.extend_from_slice(&buffer[..got]);
                    let text = String::from_utf8_lossy(&read).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length: usize = head
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|value| value.trim().parse().expect("a length"))
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break body.to_owned();
                        }
                    }
                };
                let refused = body.contains("거절");
                let answer = if failing || refused {
                    String::from("{\"error\":\"no\"}")
                } else {
                    let asked: Value = serde_json::from_str(&body).expect("json");
                    let data: Vec<Value> = asked["input"]
                        .as_array()
                        .expect("inputs")
                        .iter()
                        .enumerate()
                        .map(|(index, text)| {
                            let text = text.as_str().expect("text");
                            let has = |words: &[&str]| {
                                if words.iter().any(|word| text.contains(word)) {
                                    1.0
                                } else {
                                    0.0
                                }
                            };
                            json!({ "index": index, "embedding": [
                                has(&["미팅", "회의", "meeting"]),
                                has(&["점심", "lunch"]),
                                0.1
                            ]})
                        })
                        .collect();
                    json!({ "data": data }).to_string()
                };
                let status = if failing {
                    "500 Internal Server Error"
                } else if refused {
                    "400 Bad Request"
                } else {
                    "200 OK"
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                if let Some((asked, answer)) = held {
                    asked.notify_one();
                    answer.acquire().await.expect("let go").forget();
                }
                stream.write_all(response.as_bytes()).await.expect("wrote");
            });
        }
    });
    format!("http://{address}/v1")
}

pub(super) fn embedded(config: MemoryConfig, base_url: String) -> Arc<Memory> {
    let embedding = EmbeddingConfig {
        base_url,
        model: String::from("test"),
        api_key: Some(Secret::new(String::from("key"))),
        dimensions: None,
    };
    Memory::make(config, Some(Embedding::Api(embedding)))
}

#[tokio::test]
async fn records_are_also_found_by_their_meaning() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("내일 미팅은 3시에 해요")),
            ("tool_returned", None, None),
            ("heard", Some("소라"), Some("점심 메뉴 추천해줘")),
        ],
    );
    let memory = embedded(config.clone(), embedding_api(false).await);
    while memory.fill_once().await.expect("filled") {}

    let found = memory
        .search(String::from("meeting"), 1)
        .await
        .expect("searched");
    assert!(found.starts_with("[record r0001]"), "{found}");
    let both = memory
        .search(String::from("점심 meeting"), 10)
        .await
        .expect("searched");
    assert_eq!(both.lines().count(), 2, "{both}");
    assert!(both.starts_with("[record r0003]"), "{both}");

    record(&config, &[("acted", None, Some("회의실은 2층입니다"))]);
    while memory.fill_once().await.expect("filled again") {}
    let later = memory
        .search(String::from("meeting"), 2)
        .await
        .expect("searched");
    assert!(
        later.contains("[record r0001]") && later.contains("[record r0004]"),
        "{later}"
    );
}

#[tokio::test]
async fn a_failing_embedding_api_leaves_word_search_working() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 회의는 3시에 해요"))],
    );
    let memory = embedded(config, embedding_api(true).await);
    let refused = memory.fill_once().await.expect_err("the API is down");
    assert!(refused.contains("500"), "{refused}");
    let words = memory
        .search(String::from("회의"), 10)
        .await
        .expect("searched");
    assert!(
        !words.contains("Only words"),
        "no vectors yet, so the query is not sent: {words}"
    );

    memory.meaning_ready.store(true, Ordering::SeqCst);

    let found = memory
        .search(String::from("회의"), 10)
        .await
        .expect("searched");
    assert!(found.starts_with("[record r0001]"), "{found}");
    assert!(found.contains("Only words were matched"), "{found}");
}

#[tokio::test]
async fn another_model_makes_every_vector_again() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let base_url = embedding_api(false).await;
    let first = embedded(config.clone(), base_url.clone());
    while first.fill_once().await.expect("filled") {}
    assert!(!first.fill_once().await.expect("nothing left"));
    drop(first);

    let second = Memory::make(
        config,
        Some(Embedding::Api(EmbeddingConfig {
            base_url,
            model: String::from("other"),
            api_key: None,
            dimensions: None,
        })),
    );
    assert!(second.fill_once().await.expect("starts over"));
    let found = second
        .search(String::from("meeting"), 10)
        .await
        .expect("searched");
    assert!(found.starts_with("[record r0001]"), "{found}");
}

fn api_embedding(base_url: &str, model: &str) -> Embedding {
    Embedding::Api(EmbeddingConfig {
        base_url: base_url.to_owned(),
        model: model.to_owned(),
        api_key: None,
        dimensions: None,
    })
}

fn kept_models(memory: &Memory) -> Vec<String> {
    let mut models = texts(
        memory,
        "MATCH (r:Record) WHERE r.vector IS NOT NULL RETURN DISTINCT r.model",
    );
    models.sort();
    models
}

#[tokio::test]
async fn using_the_same_embedding_again_changes_nothing() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let base_url = embedding_api(false).await;
    let memory = Memory::make(config, Some(api_embedding(&base_url, "first")));
    memory.filling.store(true, Ordering::SeqCst);
    while memory.fill_once().await.expect("filled") {}
    assert!(memory.meaning_ready.load(Ordering::SeqCst));

    memory.use_embedding(Some(api_embedding(&base_url, "first")));

    assert!(memory.meaning_ready.load(Ordering::SeqCst));
}

#[tokio::test]
async fn another_embedding_waits_for_its_vectors_and_then_searches_with_them() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let base_url = embedding_api(false).await;
    let memory = Memory::make(config, Some(api_embedding(&base_url, "first")));
    memory.filling.store(true, Ordering::SeqCst);
    while memory.fill_once().await.expect("filled") {}
    assert_eq!(kept_models(&memory), [format!("{base_url} first")]);

    memory.use_embedding(Some(api_embedding(&base_url, "second")));

    assert!(!memory.meaning_ready.load(Ordering::SeqCst));
    while memory.fill_once().await.expect("filled again") {}
    assert!(memory.meaning_ready.load(Ordering::SeqCst));
    assert_eq!(kept_models(&memory), [format!("{base_url} second")]);
    let found = memory
        .search(String::from("meeting"), 10)
        .await
        .expect("searched");
    assert!(found.starts_with("[record r0001]"), "{found}");
}

#[tokio::test]
async fn vectors_of_a_model_swapped_out_while_they_were_made_are_not_kept() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let asked = Arc::new(tokio::sync::Notify::new());
    let answer = Arc::new(tokio::sync::Semaphore::new(0));
    let slow = held_embedding_api(false, Some((Arc::clone(&asked), Arc::clone(&answer)))).await;
    let fast = embedding_api(false).await;
    let memory = Memory::make(config, Some(api_embedding(&slow, "first")));
    memory.filling.store(true, Ordering::SeqCst);
    let filling = tokio::spawn({
        let memory = Arc::clone(&memory);
        async move { memory.fill_once().await }
    });
    asked.notified().await;

    memory.use_embedding(Some(api_embedding(&fast, "second")));
    answer.add_permits(1);

    filling.await.expect("joined").expect("filled");
    assert!(
        kept_models(&memory).is_empty(),
        "{:?}",
        kept_models(&memory)
    );
    assert!(!memory.meaning_ready.load(Ordering::SeqCst));
}

#[tokio::test]
async fn a_query_is_compared_with_the_vectors_of_the_model_that_embedded_it() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let base_url = embedding_api(false).await;
    let memory = Memory::make(config, Some(api_embedding(&base_url, "first")));
    memory.filling.store(true, Ordering::SeqCst);
    while memory.fill_once().await.expect("filled") {}
    let first = memory.embedder().expect("an embedder").name();

    memory.use_embedding(Some(api_embedding(&base_url, "second")));
    let found = memory
        .found(
            "meeting",
            10,
            Some(Meaning {
                model: first,
                wanted: Ok(vec![1.0, 0.0, 0.1]),
            }),
        )
        .expect("searched");

    assert!(found.starts_with("[record r0001]"), "{found}");
}

#[tokio::test]
async fn no_embedding_leaves_words_only() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let base_url = embedding_api(false).await;
    let memory = Memory::make(config, Some(api_embedding(&base_url, "first")));
    memory.filling.store(true, Ordering::SeqCst);
    while memory.fill_once().await.expect("filled") {}

    memory.use_embedding(None);

    assert!(!memory.meaning_ready.load(Ordering::SeqCst));
    assert!(!memory.fill_once().await.expect("nothing to make"));
    let words = memory
        .search(String::from("미팅"), 10)
        .await
        .expect("searched");
    assert!(words.starts_with("[record r0001]"), "{words}");
    assert!(!words.contains("Only words"), "{words}");
    let meaning_only = memory
        .search(String::from("meeting"), 10)
        .await
        .expect("searched");
    assert!(
        meaning_only.starts_with("Nothing in memory matches"),
        "{meaning_only}"
    );
}

#[tokio::test]
async fn a_text_the_api_refuses_is_passed_over() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("내일 미팅은 3시에 해요")),
            ("heard", Some("민지"), Some("이건 거절될 글")),
            ("heard", Some("소라"), Some("점심 메뉴 추천해줘")),
        ],
    );
    let memory = embedded(config, embedding_api(false).await);
    while memory.fill_once().await.expect("filled") {}
    let kept = texts(
        &memory,
        "MATCH (r:Record) WHERE r.vector IS NOT NULL RETURN r.id ORDER BY r.id",
    );
    assert_eq!(kept, ["r0001", "r0003"]);
}

#[test]
fn records_from_every_year_are_found() {
    let config = config();
    record(&config, &[("heard", Some("민지"), Some("작년 회의"))]);
    let newer = Connection::open(config.record.join("2024.sqlite3")).expect("opened");
    newer
        .execute_batch(
            "CREATE TABLE records (id TEXT PRIMARY KEY, device TEXT NOT NULL, at_ms INTEGER NOT NULL, \
             kind TEXT NOT NULL, channel TEXT, place TEXT, sender_id TEXT, sender_name TEXT, role TEXT, \
             text TEXT, line TEXT NOT NULL) WITHOUT ROWID; \
             CREATE TABLE arrived (seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE); \
             INSERT INTO records (id, device, at_ms, kind, sender_name, role, text, line) \
             VALUES ('s0001', 'pc', 1704067200000, 'heard', '소라', 'owner', '올해 회의', '{}'); \
             INSERT INTO arrived (id) VALUES ('s0001');",
        )
        .expect("made");

    let found = memory(config).found("회의", 10, None).expect("searched");

    assert!(found.contains("[record r0001]"), "{found}");
    assert!(found.contains("[record s0001]"), "{found}");
}

#[test]
fn a_record_copied_in_later_with_a_smaller_number_is_still_found() {
    let config = config();
    record(&config, &[("heard", Some("민지"), Some("첫 회의"))]);
    let memory = memory(config.clone());
    assert!(
        memory
            .found("회의", 10, None)
            .expect("searched")
            .contains("r0001")
    );
    let year = Connection::open(config.record.join("2023.sqlite3")).expect("opened");
    year.execute_batch(
        "INSERT INTO records (id, device, at_ms, kind, channel, place, sender_name, role, text, line) \
         VALUES ('a0001', 'other-pc', 1700000000000, 'heard', 'slack', 'C1', '소라', 'owner', '다른 PC 회의', '{}'); \
         INSERT INTO arrived (id) VALUES ('a0001');",
    )
    .expect("copied in");

    let found = memory.found("회의", 10, None).expect("searched");

    assert!(found.contains("[record a0001]"), "{found}");
}

pub(super) fn forget_in_record(config: &MemoryConfig, id: &str) {
    let record = Connection::open(config.record.join("2023.sqlite3")).expect("opened");
    record
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS forgotten (n INTEGER PRIMARY KEY AUTOINCREMENT, \
             id TEXT NOT NULL UNIQUE, device TEXT NOT NULL)",
        )
        .expect("made");
    record
        .execute("INSERT INTO forgotten (id, device) VALUES (?1, 'pc')", [id])
        .expect("forgotten");
    record
        .execute("DELETE FROM records WHERE id = ?1", [id])
        .expect("removed");
    record
        .execute("DELETE FROM arrived WHERE id = ?1", [id])
        .expect("removed");
}

#[test]
fn a_forgotten_record_leaves_the_graph_and_its_search() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("내 카드 번호는 1234야")),
            ("heard", Some("민지"), Some("카드 정리 끝났어")),
        ],
    );
    let memory = memory(config.clone());
    assert_eq!(
        memory
            .found("카드", 10, None)
            .expect("searched")
            .lines()
            .count(),
        2
    );

    forget_in_record(&config, "r0001");

    let found = memory.found("카드", 10, None).expect("searched");
    assert_eq!(found.lines().count(), 1, "{found}");
    assert!(found.starts_with("[record r0002]"), "{found}");
    assert_eq!(
        memory.found("1234", 10, None).expect("searched"),
        "Nothing in memory matches."
    );
    let kept = texts(&memory, "MATCH (r:Record) RETURN r.text");
    assert_eq!(kept, ["카드 정리 끝났어"]);
}

#[tokio::test]
async fn a_forgotten_record_loses_its_vector_too() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("내일 미팅은 3시에 해요")),
            ("heard", Some("소라"), Some("점심 메뉴 추천해줘")),
        ],
    );
    let memory = embedded(config.clone(), embedding_api(false).await);
    while memory.fill_once().await.expect("filled") {}
    let before = memory
        .search(String::from("meeting"), 1)
        .await
        .expect("searched");
    assert!(before.starts_with("[record r0001]"), "{before}");

    forget_in_record(&config, "r0001");
    let after = memory
        .search(String::from("meeting"), 2)
        .await
        .expect("searched");

    assert!(!after.contains("r0001"), "{after}");
    let vectored = texts(
        &memory,
        "MATCH (r:Record) WHERE r.vector IS NOT NULL RETURN r.id",
    );
    assert_eq!(vectored, ["r0002"]);
}

#[test]
fn a_summary_gets_no_record_node() {
    let config = config();
    record(
        &config,
        &[
            ("summarized", None, Some("회의를 요약했다")),
            ("heard", Some("민지"), Some("회의 끝")),
        ],
    );
    let memory = memory(config);

    let found = memory.found("회의", 10, None).expect("searched");

    assert_eq!(found.lines().count(), 1, "{found}");
    assert!(found.contains("[record r0002]"), "{found}");
    assert_eq!(texts(&memory, "MATCH (r:Record) RETURN r.id"), ["r0002"]);
}

#[test]
fn a_record_node_starts_unextracted() {
    let config = config();
    record(&config, &[("heard", Some("민지"), Some("회의"))]);
    let memory = memory(config);
    memory.found("회의", 10, None).expect("searched");

    assert_eq!(
        rows(&memory, "MATCH (r:Record) RETURN r.extracted"),
        [vec![rhizodb::Value::Boolean(false)]]
    );
}

#[test]
fn memory_that_only_reads_writes_nothing_and_sees_no_graph_as_empty() {
    let config = MemoryConfig {
        read_only: true,
        ..config()
    };
    record(&config, &[("heard", Some("민지"), Some("회의"))]);
    let reader = memory(config.clone());
    assert_eq!(
        reader.found("회의", 10, None).expect("searched"),
        "Nothing is recorded yet."
    );
    assert!(!config.graph.exists());
    drop(reader);

    let writer = memory(MemoryConfig {
        read_only: false,
        ..config.clone()
    });
    assert!(
        writer
            .found("회의", 10, None)
            .expect("searched")
            .contains("r0001")
    );
    drop(writer);
    record(&config, &[("heard", Some("소라"), Some("회의 다시"))]);
    let reader = memory(config);

    let found = reader.found("회의", 10, None).expect("searched");

    assert_eq!(found.lines().count(), 1, "{found}");
    assert!(reader.drop_forgotten().is_ok());
    assert!(reader.erase_fact("none").is_err());
}

#[test]
fn a_graph_in_a_newer_format_is_not_opened() {
    let config = config();
    record(&config, &[("heard", Some("민지"), Some("회의"))]);
    let writer = memory(config.clone());
    writer.found("회의", 10, None).expect("searched");
    rows(&writer, "MATCH (m:Meta) SET m.format = 99");
    drop(writer);

    let refused = memory(config.clone())
        .found("회의", 10, None)
        .expect_err("newer");
    let read = memory(MemoryConfig {
        read_only: true,
        ..config
    })
    .found("회의", 10, None)
    .expect_err("newer");

    assert!(refused.contains("newer"), "{refused}");
    assert!(read.contains("newer"), "{read}");
}

#[tokio::test]
async fn memory_leaves_the_dictionary_to_be_fetched_when_asked() {
    let mut config = config();
    config.read_only = true;
    let _memory = Memory::new(config);
    assert_eq!(
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks(),
        0
    );
}

fn refused_by_text() -> Refused {
    Refused {
        detail: String::from("HTTP 400: no such model"),
        by_text: true,
    }
}

#[tokio::test]
async fn an_api_that_refuses_every_text_is_a_failure_and_not_texts_to_give_up_on() {
    let texts = vec![(String::from("a"), String::from("one"))];
    let refused = made(texts, |_| async { Err::<Vec<u8>, _>(refused_by_text()) }).await;
    assert_eq!(refused, Err(String::from("HTTP 400: no such model")));
}

#[tokio::test]
async fn a_text_the_api_refuses_alone_is_left_out_while_the_api_takes_plain_text() {
    let texts = vec![(String::from("a"), String::from("one"))];
    let made = made(texts, |texts| async move {
        if texts == ["one"] {
            Err(refused_by_text())
        } else {
            Ok(vec![1u8])
        }
    })
    .await;
    assert_eq!(made, Ok(Vec::new()));
}
