use std::sync::Mutex;
use std::sync::atomic::Ordering;

use dotori_secret::Secret;

use super::super::tests::config;
use super::super::tests::embedded;
use super::super::tests::embedding_api;
use super::super::tests::forget_in_record;
use super::super::tests::memory;
use super::super::tests::record;
use super::super::tests::rows;
use super::*;
use crate::Embedding;
use crate::EmbeddingConfig;
use crate::tests::named;

fn fact(text: &str, from: i64, evidence: &[&str]) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: from,
        source: FactSource::Told,
        about: vec![named("person", "민지")],
        mentions: vec![named("place", "부산")],
        evidence: evidence.iter().map(|id| (*id).to_owned()).collect(),
        style: 0,
    }
}

fn names(memory: &Memory, query: &str) -> Vec<String> {
    let mut names: Vec<String> = rows(memory, query)
        .iter()
        .filter_map(|row| text(&row[0]))
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_fact_rests_on_the_owners_records_and_is_found_by_its_words() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("나 다음 달에 부산으로 이사 가"))],
    );
    let memory = memory(config);

    let id = memory
        .add_fact(fact("민지는 다음 달 부산으로 이사한다", 1_000, &["r0001"]))
        .await
        .expect("added");
    let found = memory
        .search_facts(String::from("부산 이사"), 10)
        .await
        .expect("searched");

    assert_eq!(found.note, None);
    assert_eq!(found.facts.len(), 1);
    let found = &found.facts[0];
    assert_eq!(found.id, id);
    assert_eq!(found.text, "민지는 다음 달 부산으로 이사한다");
    assert_eq!(found.valid_from_ms, 1_000);
    assert_eq!(found.valid_to_ms, None);
    assert_eq!(found.source, FactSource::Told);
    assert!(found.created_ms > 0);
    assert_eq!(found.about, ["민지"]);
    assert_eq!(found.evidence, ["r0001"]);
    assert_eq!(
        names(
            &memory,
            "MATCH (:Fact)-[:MENTIONS]->(e:Entity) RETURN e.name"
        ),
        ["부산"]
    );
    assert_eq!(
        uuid::Uuid::parse_str(&id)
            .expect("a uuid")
            .get_version_num(),
        7
    );
}

#[tokio::test]
async fn a_fact_needs_records_that_are_in_memory() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("부산으로 이사 가"))],
    );
    let memory = memory(config);

    let none = memory.add_fact(fact("민지는 이사한다", 1, &[])).await;
    let unknown = memory
        .add_fact(fact("민지는 이사한다", 1, &["r0001", "r9999"]))
        .await;

    assert!(none.is_err());
    assert!(
        unknown.as_ref().is_err_and(|error| error.contains("r9999")),
        "{unknown:?}"
    );
    assert!(rows(&memory, "MATCH (f:Fact) RETURN f.id").is_empty());
}

#[tokio::test]
async fn a_changed_fact_ends_the_old_one_and_both_are_found() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("나 서울 살아")),
            ("heard", Some("민지"), Some("나 부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(fact("민지는 서울에 산다", 1_000, &["r0001"]))
        .await
        .expect("added");

    let new = memory
        .supersede_fact(old.clone(), fact("민지는 부산에 산다", 2_000, &["r0002"]))
        .await
        .expect("replaced");
    let missing = memory
        .supersede_fact(
            String::from("none"),
            fact("민지는 대구에 산다", 3_000, &["r0002"]),
        )
        .await;

    assert!(missing.is_err());
    let found = memory
        .search_facts(String::from("민지 산다"), 10)
        .await
        .expect("searched");
    let ended: Vec<(&str, Option<i64>)> = found
        .facts
        .iter()
        .map(|fact| (fact.id.as_str(), fact.valid_to_ms))
        .collect();
    assert_eq!(ended.len(), 2, "{ended:?}");
    assert!(ended.contains(&(old.as_str(), Some(2_000))), "{ended:?}");
    assert!(ended.contains(&(new.as_str(), None)), "{ended:?}");
    assert_eq!(
        names(
            &memory,
            "MATCH (n:Fact)-[:SUPERSEDES]->(o:Fact) RETURN n.id + ' ' + o.id"
        ),
        [format!("{new} {old}")]
    );
    assert_eq!(
        names(&memory, "MATCH (e:Entity) RETURN e.name"),
        ["민지", "부산"]
    );
}

#[tokio::test]
async fn memory_search_shows_facts_first_with_their_records_and_when_they_ended() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("나 서울 살아")),
            ("heard", Some("민지"), Some("나 부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(fact("민지는 서울에 산다", 0, &["r0001"]))
        .await
        .expect("added");
    let new = memory
        .supersede_fact(
            old.clone(),
            fact("민지는 부산에 산다", 86_400_000, &["r0001", "r0002"]),
        )
        .await
        .expect("replaced");

    let found = memory
        .search(String::from("민지 서울 부산"), 10)
        .await
        .expect("searched");

    let lines: Vec<&str> = found.lines().collect();
    assert_eq!(lines.len(), 4, "{found}");
    assert!(
        lines[..2].iter().all(|line| line.starts_with("[fact ")),
        "{found}"
    );
    assert!(
        lines[2..].iter().all(|line| line.starts_with("[record ")),
        "{found}"
    );
    assert!(
        found.contains(&format!(
            "[fact {old}] since 1970-01-01 00:00 UTC, ended 1970-01-02 00:00 UTC: 민지는 서울에 산다 \
             (rests on record r0001)"
        )),
        "{found}"
    );
    assert!(
        found.contains(&format!(
            "[fact {new}] since 1970-01-02 00:00 UTC: 민지는 부산에 산다 \
             (rests on record r0001, record r0002)"
        )),
        "{found}"
    );
    let shown = memory
        .facts(&[new.clone(), old.clone()])
        .expect("looked up");
    assert_eq!(
        shown
            .iter()
            .map(|fact| fact.text.as_str())
            .collect::<Vec<_>>(),
        ["민지는 부산에 산다", "민지는 서울에 산다"]
    );
    let known: Vec<String> = memory
        .facts(&[String::from("none"), new.clone()])
        .expect("looked up")
        .into_iter()
        .map(|fact| fact.id)
        .collect();
    assert_eq!(known, [new]);
}

#[tokio::test]
async fn the_same_fact_again_rests_on_the_new_record_and_keeps_its_number() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("나 서울 살아")),
            ("heard", Some("민지"), Some("나 서울 산다니까")),
            ("heard", Some("민지"), Some("나 부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let first = memory
        .add_fact(fact("민지는 서울에 산다", 1_000, &["r0001"]))
        .await
        .expect("added");

    let again = memory
        .add_fact(NewFact {
            about: vec![named("person", "민지"), named("person", "지수")],
            ..fact("민지는 서울에 산다", 2_000, &["r0001", "r0002"])
        })
        .await
        .expect("added again");

    assert_eq!(again, first);
    let shown = memory
        .facts(std::slice::from_ref(&first))
        .expect("looked up");
    assert_eq!(shown[0].evidence, ["r0001", "r0002"]);
    assert_eq!(shown[0].valid_from_ms, 1_000);
    assert_eq!(
        shown[0].about,
        ["민지", "지수"],
        "the new names join, once each"
    );
    assert_eq!(
        names(&memory, "MATCH (f:Fact) RETURN f.id"),
        std::slice::from_ref(&first)
    );
    let moved = memory
        .supersede_fact(first.clone(), fact("민지는 부산에 산다", 3_000, &["r0003"]))
        .await
        .expect("replaced");
    let back = memory
        .add_fact(fact("민지는 서울에 산다", 4_000, &["r0002"]))
        .await
        .expect("added after it ended");
    assert!(
        back != first && back != moved,
        "an ended fact is not taken up again"
    );
}

#[tokio::test]
async fn erasing_a_fact_keeps_its_records_and_the_fact_it_ended() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("나 서울 살아")),
            ("heard", Some("민지"), Some("나 부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(NewFact {
            mentions: vec![named("place", "서울")],
            ..fact("민지는 서울에 산다", 1_000, &["r0001"])
        })
        .await
        .expect("added");
    let new = memory
        .supersede_fact(old.clone(), fact("민지는 부산에 산다", 2_000, &["r0002"]))
        .await
        .expect("replaced");

    assert!(memory.erase_fact(&new).expect("erased"));
    assert!(!memory.erase_fact(&new).expect("gone already"));

    let found = memory
        .search_facts(String::from("민지 산다"), 10)
        .await
        .expect("searched");
    assert_eq!(found.facts.len(), 1);
    assert_eq!(found.facts[0].id, old);
    assert_eq!(found.facts[0].valid_to_ms, Some(2_000));
    assert_eq!(
        names(&memory, "MATCH (r:Record) RETURN r.id"),
        ["r0001", "r0002"]
    );
    assert_eq!(
        names(&memory, "MATCH (e:Entity) RETURN e.name"),
        ["민지", "서울"]
    );
}

fn told_erased(memory: &Memory) -> Arc<Mutex<Vec<String>>> {
    let told: Arc<Mutex<Vec<String>>> = Arc::default();
    let heard = Arc::clone(&told);
    memory.on_erased(move |facts| {
        heard
            .lock()
            .expect("unpoisoned")
            .extend(facts.iter().cloned());
    });
    told
}

#[tokio::test]
async fn a_fact_the_owner_erases_is_told_here_or_from_another_pc() {
    let config = config();
    record(&config, &[("heard", Some("민지"), Some("주말엔 부산 가"))]);
    let memory = memory(config);
    let told = told_erased(&memory);
    let mut facts = Vec::new();
    for text in ["주말에 부산 간다", "부산은 기차로 간다"] {
        let fact = NewFact {
            mentions: Vec::new(),
            ..fact(text, 1, &["r0001"])
        };
        facts.push(memory.add_fact(fact).await.expect("added"));
    }

    assert!(memory.erase_fact(&facts[0]).expect("erased"));
    assert!(!memory.erase_fact(&facts[0]).expect("gone already"));
    assert_eq!(*told.lock().expect("unpoisoned"), facts[..1]);

    memory
        .take_redo(vec![Redo::Erase {
            id: facts[1].clone(),
        }])
        .expect("taken");
    memory.fill_once().await.expect("filled");
    assert_eq!(*told.lock().expect("unpoisoned"), facts);
}

#[tokio::test]
async fn erasing_records_erases_the_facts_that_rest_on_them_alone() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("내 카드 번호는 1234야")),
            ("heard", Some("민지"), Some("카드는 신한이야")),
        ],
    );
    let memory = memory(config.clone());
    let alone = memory
        .add_fact(NewFact {
            about: vec![named("thing", "카드 번호")],
            mentions: Vec::new(),
            ..fact("민지의 카드 번호는 1234다", 1, &["r0001"])
        })
        .await
        .expect("added");
    let shared = memory
        .add_fact(NewFact {
            mentions: Vec::new(),
            ..fact("민지의 카드는 신한이다", 1, &["r0001", "r0002"])
        })
        .await
        .expect("added");

    let told = told_erased(&memory);
    forget_in_record(&config, "r0001");
    memory.drop_forgotten().expect("dropped");

    assert_eq!(
        *told.lock().expect("unpoisoned"),
        std::slice::from_ref(&alone)
    );
    let left = names(&memory, "MATCH (f:Fact) RETURN f.id");
    assert_eq!(left, [shared]);
    assert!(!left.contains(&alone));
    assert_eq!(
        names(&memory, "MATCH (:Fact)-[:EVIDENCE]->(r:Record) RETURN r.id"),
        ["r0002"]
    );
    assert_eq!(names(&memory, "MATCH (e:Entity) RETURN e.name"), ["민지"]);
    assert_eq!(names(&memory, "MATCH (r:Record) RETURN r.id"), ["r0002"]);
}

#[tokio::test]
async fn facts_get_vectors_and_are_found_by_meaning() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let memory = embedded(config, embedding_api(false).await);
    let early = memory
        .add_fact(NewFact {
            about: Vec::new(),
            mentions: Vec::new(),
            ..fact("민지와 내일 미팅", 1, &["r0001"])
        })
        .await
        .expect("added before the vectors");
    while memory.fill_once().await.expect("filled") {}
    let late = memory
        .add_fact(NewFact {
            about: Vec::new(),
            mentions: Vec::new(),
            ..fact("점심은 김밥", 1, &["r0001"])
        })
        .await
        .expect("added after");

    assert!(memory.meaning_ready.load(Ordering::SeqCst));
    assert_eq!(
        names(
            &memory,
            "MATCH (f:Fact) WHERE f.vector IS NOT NULL RETURN f.id"
        ),
        {
            let mut both = vec![early.clone(), late];
            both.sort();
            both
        }
    );
    let found = memory
        .search_facts(String::from("meeting"), 1)
        .await
        .expect("searched");
    assert_eq!(found.facts[0].id, early);
}

#[tokio::test]
async fn a_fact_kept_before_the_background_job_first_runs_is_near_at_once() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let memory = embedded(config, embedding_api(false).await);
    let kept = memory
        .add_fact(NewFact {
            about: Vec::new(),
            mentions: Vec::new(),
            ..fact("민지와 내일 미팅", 1, &["r0001"])
        })
        .await
        .expect("added");

    let near = memory
        .nearest_facts(
            String::from("meeting"),
            String::from("meeting"),
            i64::MAX,
            Vec::new(),
            5,
        )
        .await
        .expect("looked");

    assert_eq!(near.len(), 1);
    assert_eq!(near[0].id, kept);
}

#[tokio::test]
async fn the_nearest_facts_are_found_without_waiting_for_new_records_to_be_written() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let memory = embedded(config.clone(), embedding_api(false).await);
    let kept = memory
        .add_fact(fact("민지와 내일 미팅", 1, &["r0001"]))
        .await
        .expect("added");
    record(&config, &[("heard", Some("소라"), Some("미팅 언제였지"))]);

    let near = memory
        .nearest_facts(
            String::from("meeting"),
            String::from("meeting"),
            i64::MAX,
            Vec::new(),
            5,
        )
        .await
        .expect("looked");

    assert_eq!(near[0].id, kept);
    let mut state = memory.lock();
    memory.open(&mut state).expect("open");
    let copied = state
        .graph
        .as_ref()
        .expect("a graph")
        .meta()
        .expect("meta")
        .seq;
    assert_eq!(copied, 1, "the new record waits for the background job");
}

#[tokio::test]
async fn a_fact_kept_after_the_embedding_changes_leaves_the_old_vectors_to_the_background_job() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let url = embedding_api(false).await;
    let memory = embedded(config, url.clone());
    while memory.fill_once().await.expect("filled") {}
    let before = memory.embedder().expect("an embedder").name();
    memory.use_embedding(Some(Embedding::Api(EmbeddingConfig {
        base_url: url,
        model: String::from("another"),
        api_key: Some(Secret::new(String::from("key"))),
        dimensions: None,
    })));
    let now = memory.embedder().expect("an embedder").name();
    assert_ne!(before, now);

    let kept = memory
        .add_fact(fact("민지와 내일 미팅", 1, &["r0001"]))
        .await
        .expect("added");
    {
        let mut state = memory.lock();
        let graph = memory
            .caught_up(&mut state)
            .expect("open")
            .expect("a graph");
        assert_eq!(graph.meta().expect("meta").model, Some(before.clone()));
        assert!(graph.any_vector(&before).expect("checked"));
        assert!(!graph.any_vector(&now).expect("checked"));
    }

    while memory.fill_once().await.expect("filled") {}
    let near = memory
        .nearest_facts(
            String::from("meeting"),
            String::from("meeting"),
            i64::MAX,
            Vec::new(),
            5,
        )
        .await
        .expect("looked");
    assert_eq!(near[0].id, kept);
}

#[tokio::test]
async fn the_nearest_facts_are_those_that_have_not_ended_closest_in_meaning() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("내일 미팅은 3시에 해요")),
            ("heard", Some("민지"), Some("미팅은 모레로 미뤄요")),
        ],
    );
    let memory = embedded(config, embedding_api(false).await);
    while memory.fill_once().await.expect("filled") {}
    let lunch = memory
        .add_fact(fact("점심은 김밥", 1, &["r0001"]))
        .await
        .expect("added");
    let old = memory
        .add_fact(fact("민지와 내일 미팅", 1, &["r0001"]))
        .await
        .expect("added");
    let moved = memory
        .supersede_fact(old.clone(), fact("민지와 모레 미팅", 2, &["r0002"]))
        .await
        .expect("replaced");

    let nearest: Vec<String> = memory
        .nearest_facts(
            String::from("meeting"),
            String::from("meeting"),
            i64::MAX,
            Vec::new(),
            5,
        )
        .await
        .expect("searched")
        .into_iter()
        .map(|fact| fact.id)
        .collect();
    assert_eq!(nearest, [moved.clone(), lunch]);
    let one = memory
        .nearest_facts(
            String::from("meeting"),
            String::from("meeting"),
            i64::MAX,
            Vec::new(),
            1,
        )
        .await
        .expect("searched");
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].id, moved);
}

#[tokio::test]
async fn without_an_embedding_no_fact_is_near() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let memory = memory(config);
    memory
        .add_fact(fact("민지와 내일 미팅", 1, &["r0001"]))
        .await
        .expect("added");

    assert_eq!(
        memory
            .nearest_facts(
                String::from("미팅"),
                String::from("미팅"),
                i64::MAX,
                Vec::new(),
                5
            )
            .await,
        Ok(Vec::new())
    );
}

#[tokio::test]
async fn a_failing_embedding_fails_the_nearest_facts() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let working = embedding_api(false).await;
    let memory = embedded(config, working);
    while memory.fill_once().await.expect("filled") {}
    memory
        .add_fact(fact("민지와 내일 미팅", 1, &["r0001"]))
        .await
        .expect("added");

    assert!(
        memory
            .nearest_facts(
                String::from("거절 meeting"),
                String::from("거절 meeting"),
                i64::MAX,
                Vec::new(),
                5
            )
            .await
            .is_err()
    );
}

#[tokio::test]
async fn the_viewer_lists_newest_facts_with_evidence_and_neighbors() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("나 서울 살아")),
            ("heard", Some("민지"), Some("나 부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(fact("민지는 서울에 산다", 1_000, &["r0001"]))
        .await
        .expect("added");
    std::thread::sleep(std::time::Duration::from_millis(2));
    let new = memory
        .supersede_fact(old.clone(), fact("민지는 부산에 산다", 2_000, &["r0002"]))
        .await
        .expect("replaced");

    let latest = memory.latest_facts(10).expect("listed");
    assert_eq!(
        latest
            .iter()
            .map(|found| found.id.as_str())
            .collect::<Vec<_>>(),
        [new.as_str(), old.as_str()]
    );
    assert!(memory.latest_facts(0).expect("listed none").is_empty());
    let holding = memory.latest_holding_facts(10).expect("listed");
    assert_eq!(holding.len(), 1);
    assert_eq!(holding[0].id, new);

    let detail = memory
        .fact_detail(&new)
        .expect("read")
        .expect("the new fact");
    assert_eq!(detail.fact.id, new);
    assert_eq!(detail.records.len(), 1);
    assert_eq!(detail.records[0].record, "r0002");
    assert_eq!(detail.records[0].channel.as_deref(), Some("slack"));
    assert_eq!(
        detail
            .previous
            .iter()
            .map(|found| found.fact.id.as_str())
            .collect::<Vec<_>>(),
        [old.as_str()]
    );
    assert!(!detail.previous[0].by_tidying);
    assert!(detail.next.is_none());

    let older = memory
        .fact_detail(&old)
        .expect("read")
        .expect("the old fact");
    assert!(older.previous.is_empty());
    assert_eq!(
        older.next.as_ref().map(|found| found.fact.id.as_str()),
        Some(new.as_str())
    );
    assert_eq!(memory.fact_detail("none").expect("read"), None);
}

#[tokio::test]
async fn the_overview_counts_what_the_graph_holds() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("민지"), Some("나 서울 살아")),
            ("heard", Some("민지"), Some("나 부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let old = memory
        .add_fact(fact("민지는 서울에 산다", 1_000, &["r0001"]))
        .await
        .expect("added");
    memory
        .supersede_fact(old, fact("민지는 부산에 산다", 2_000, &["r0002"]))
        .await
        .expect("replaced");

    let overview = memory.overview().expect("read");
    assert_eq!(overview.facts, 2);
    assert_eq!(overview.live_facts, 1);
    assert_eq!(overview.records, 2);
    assert_eq!(overview.unread_records, 2);
    assert_eq!(overview.entities, 2);
    assert_eq!(overview.latest_record_at_ms, Some(1_700_000_000_123));
    assert_eq!(overview.model, None);
}

#[tokio::test]
async fn a_read_only_memory_opens_the_graph_another_writer_made() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("나 부산으로 이사했어"))],
    );
    let writer = memory(config.clone());
    let id = writer
        .add_fact(fact("민지는 부산에 산다", 1_000, &["r0001"]))
        .await
        .expect("added");
    drop(writer);

    let reader = Memory::read_only(config);
    let latest = reader.latest_facts(10).expect("listed");
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].id, id);
    let overview = reader.overview().expect("read");
    assert_eq!(overview.facts, 1);
    assert_eq!(overview.live_facts, 1);
    assert_eq!(overview.records, 1);
    let detail = reader.fact_detail(&id).expect("read").expect("the fact");
    assert_eq!(detail.records.len(), 1);
    assert_eq!(detail.records[0].record, "r0001");
    assert_eq!(
        detail.records[0].text.as_deref(),
        Some("나 부산으로 이사했어")
    );
}

#[tokio::test]
async fn a_reader_without_an_embedding_finds_facts_by_words() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("나 부산으로 이사했어"))],
    );
    let writer = memory(config.clone());
    let id = writer
        .add_fact(fact("민지는 부산에 산다", 1_000, &["r0001"]))
        .await
        .expect("added");
    drop(writer);

    let reader = Memory::read_only(config);
    let found = reader.search_facts_by_words("부산", 10).expect("searched");
    assert_eq!(found.note, None);
    assert_eq!(found.facts.len(), 1);
    assert_eq!(found.facts[0].id, id);
    assert!(
        reader
            .search_facts_by_words("!!", 10)
            .is_err_and(|error| error.contains("no words")),
    );
}

#[tokio::test]
async fn a_fact_whose_time_passed_is_not_nearest_before_it_is_ended() {
    let config = config();
    record(
        &config,
        &[("heard", Some("민지"), Some("내일 미팅은 3시에 해요"))],
    );
    let memory = embedded(config, embedding_api(false).await);
    while memory.fill_once().await.expect("filled") {}
    let lunch = memory
        .add_fact(fact("점심은 김밥", 1, &["r0001"]))
        .await
        .expect("added");
    let meeting = memory
        .add_fact(fact("민지와 내일 미팅", 1, &["r0001"]))
        .await
        .expect("added");
    memory
        .tidy_facts(
            1,
            Vec::new(),
            super::super::Tidying {
                passes: vec![(meeting, 2)],
                ..super::super::Tidying::default()
            },
        )
        .await
        .expect("tidied");

    let nearest: Vec<String> = memory
        .nearest_facts(
            String::from("meeting"),
            String::from("meeting"),
            i64::MAX,
            Vec::new(),
            5,
        )
        .await
        .expect("searched")
        .into_iter()
        .map(|fact| fact.id)
        .collect();
    assert_eq!(nearest, [lunch]);
}
