use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::super::Embedding;
use super::super::EmbeddingConfig;
use super::super::MemoryConfig;
use super::super::tests::config;
use super::super::tests::embedding_api;
use super::super::tests::forget_in_record;
use super::super::tests::record;
use super::super::tests::rows;
use super::*;

fn with_model(config: MemoryConfig, base_url: &str, model: &str, makes: bool) -> Arc<Memory> {
    let jobs = config.graph.with_file_name("jobs.json");
    std::fs::write(&jobs, format!("{{\"vectors\":{makes}}}")).expect("jobs");
    let memory = Memory::make(
        MemoryConfig {
            jobs: Some(jobs),
            ..config
        },
        Some(Embedding::Api(EmbeddingConfig {
            base_url: base_url.to_owned(),
            model: model.to_owned(),
            api_key: None,
            dimensions: None,
        })),
    );
    memory.filling.store(true, Ordering::SeqCst);
    memory
}

fn vectored(memory: &Memory) -> Vec<String> {
    let mut ids: Vec<String> = rows(
        memory,
        "MATCH (r:Record) WHERE r.vector IS NOT NULL RETURN r.id",
    )
    .iter()
    .filter_map(|row| text(&row[0]))
    .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn vectors_go_in_the_order_they_were_made_and_wait_for_their_records_on_the_other_pc() {
    let base_url = embedding_api(false).await;
    let made = config();
    record(
        &made,
        &[
            ("heard", Some("민지"), Some("내일 미팅은 3시에 해요")),
            ("heard", Some("유노"), Some("점심 메뉴 추천해줘")),
        ],
    );
    let maker = with_model(made, &base_url, "m", true);
    while maker.fill_once().await.expect("filled") {}

    let (sent, upto, name) = maker.vectors_made_after("", 0).expect("read");
    let records: Vec<&str> = sent.iter().map(|one| one.record.as_str()).collect();
    assert_eq!(records, ["r0001", "r0002"]);
    assert_eq!(upto, 2);
    assert!(
        maker
            .vectors_made_after(&name, 2)
            .expect("read")
            .0
            .is_empty()
    );
    assert_eq!(
        maker.vectors_made_after("another", 50_000).expect("read").1,
        2
    );

    let other = config();
    record(
        &other,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let other = with_model(other, &base_url, "m", false);
    assert_eq!(
        other.copied_upto("maker-key").expect("read"),
        (0, String::new())
    );
    other
        .keep_copied_vectors("maker-key", &sent, &name, upto)
        .expect("kept");
    assert_eq!(other.copied_upto("maker-key").expect("read"), (2, name));

    assert!(!other.fill_once().await.expect("filled"));

    assert_eq!(vectored(&other), ["r0001"]);
    assert_eq!(
        rows(&other, "MATCH (c:CopiedVector) RETURN c.record"),
        [vec![rhizodb::Value::from("r0002")]],
        "r0002 waits for its record"
    );
    assert!(other.meaning_ready.load(Ordering::SeqCst));
    let found = other
        .search(String::from("meeting"), 1)
        .await
        .expect("searched");
    assert!(found.starts_with("[record r0001]"), "{found}");
}

#[tokio::test]
async fn a_vector_of_a_forgotten_record_is_not_kept() {
    let other = config();
    record(
        &other,
        &[("heard", Some("민지"), Some("내 카드 번호는 1234야"))],
    );
    forget_in_record(&other, "r0001");
    let other = with_model(other, "http://127.0.0.1:9/v1", "m", false);
    let sent = SharedVector {
        record: String::from("r0001"),
        model: String::from("m"),
        vector: vec![1.0, 0.0],
    };

    other
        .keep_copied_vectors("maker-key", &[sent], "first", 1)
        .expect("kept");

    assert!(rows(&other, "MATCH (c:CopiedVector) RETURN c.record").is_empty());
    assert_eq!(other.copied_upto("maker-key").expect("read").0, 1);
}

#[tokio::test]
async fn copies_of_the_makers_newer_model_take_the_place_of_older_vectors() {
    let base_url = embedding_api(false).await;
    let made = config();
    record(
        &made,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let maker = with_model(made, &base_url, "new", true);
    while maker.fill_once().await.expect("filled") {}
    let (sent, upto, name) = maker.vectors_made_after("", 0).expect("read");

    let other = config();
    record(
        &other,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let old = with_model(other.clone(), &base_url, "old", true);
    while old.fill_once().await.expect("filled") {}
    assert_eq!(vectored(&old), ["r0001"]);
    drop(old);
    let other = with_model(other, &base_url, "new", false);
    other
        .keep_copied_vectors("maker-key", &sent, &name, upto)
        .expect("kept");

    other.fill_once().await.expect("filled");

    let models = rows(&other, "MATCH (r:Record) RETURN r.model");
    assert_eq!(
        models,
        [vec![rhizodb::Value::from(format!("{base_url} new"))]]
    );
    assert!(rows(&other, "MATCH (c:CopiedVector) RETURN c.record").is_empty());
}
