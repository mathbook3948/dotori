use super::super::EntityName;
use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::forget_in_record;
use super::super::tests::memory;
use super::super::tests::record;
use super::*;

fn fact(text: &str, evidence: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: vec![EntityName {
            kind: String::from("thing"),
            name: String::from("커피"),
        }],
        mentions: Vec::new(),
        evidence: vec![evidence.to_owned()],
        style: 0,
    }
}

fn texts(facts: &[FoundFact]) -> Vec<&str> {
    facts.iter().map(|fact| fact.text.as_str()).collect()
}

async fn two_said(name: &str) -> (Arc<Memory>, super::super::MemoryConfig, String, String) {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("owner"), Some("아아 좋아해")),
            (
                "heard",
                Some("owner"),
                Some("커피는 아이스 아메리카노로 마셔"),
            ),
        ],
    );
    let memory = memory(config.clone());
    let old = memory
        .add_fact(fact("아이스 아메리카노를 좋아한다", "r0001"))
        .await
        .expect(name);
    std::thread::sleep(std::time::Duration::from_millis(2));
    let kept = memory
        .add_fact(fact("커피는 아이스 아메리카노로 마신다", "r0002"))
        .await
        .expect(name);
    (memory, config, kept, old)
}

#[tokio::test]
async fn an_absorbed_fact_leaves_the_list_and_search_and_shows_under_the_one_kept() {
    let (memory, _, kept, old) = two_said("added").await;
    assert_eq!(
        memory.untidied_fact().await.expect("read").map(|f| f.id),
        Some(old.clone()),
        "the fact learned first is compared first"
    );

    memory
        .absorb_facts(
            vec![kept.clone(), old.clone()],
            vec![(kept.clone(), vec![old.clone()])],
        )
        .await
        .expect("absorbed");

    assert_eq!(
        texts(&memory.latest_facts(10).expect("listed")),
        ["커피는 아이스 아메리카노로 마신다"]
    );
    let found = memory
        .search_facts_by_words("아메리카노", 10)
        .expect("found");
    assert_eq!(texts(&found.facts), ["커피는 아이스 아메리카노로 마신다"]);
    let detail = memory.fact_detail(&kept).expect("read").expect("there");
    assert_eq!(texts(&detail.absorbed), ["아이스 아메리카노를 좋아한다"]);
    assert_eq!(
        detail.fact.evidence,
        ["r0001", "r0002"],
        "the fact kept rests on what the absorbed one rested on"
    );
    assert!(detail.absorbed[0].valid_to_ms.is_some());
    assert_eq!(memory.untidied_fact().await.expect("read"), None);
    assert_eq!(memory.overview().expect("read").facts, 1);
}

#[tokio::test]
async fn splitting_undoes_the_merge_and_keeps_the_two_apart() {
    let (memory, _, kept, old) = two_said("added").await;
    memory
        .absorb_facts(Vec::new(), vec![(kept.clone(), vec![old.clone()])])
        .await
        .expect("absorbed");

    assert!(memory.split_fact(&old).expect("split"));
    assert!(!memory.split_fact(&old).expect("split already"));

    let detail = memory.fact_detail(&kept).expect("read").expect("there");
    assert!(detail.absorbed.is_empty());
    assert_eq!(detail.fact.evidence, ["r0002"]);
    let back = memory.fact_detail(&old).expect("read").expect("there");
    assert_eq!(back.fact.valid_to_ms, None);
    assert_eq!(texts(&memory.latest_facts(10).expect("listed")).len(), 2);
    assert_eq!(
        memory
            .kept_apart(vec![old.clone(), kept.clone()])
            .await
            .expect("read"),
        [(old, kept)],
        "each pair once, the older number first"
    );
}

#[tokio::test]
async fn erasing_the_fact_kept_erases_what_it_absorbed_and_its_records_keep_it() {
    let (memory, config, kept, old) = two_said("added").await;
    memory
        .absorb_facts(Vec::new(), vec![(kept.clone(), vec![old.clone()])])
        .await
        .expect("absorbed");

    forget_in_record(&config, "r0002");
    memory.drop_forgotten().expect("dropped");
    let detail = memory
        .fact_detail(&kept)
        .expect("read")
        .expect("still there");
    assert_eq!(
        detail.fact.evidence,
        ["r0001"],
        "the owner said it in another record too"
    );

    assert!(memory.erase_fact(&kept).expect("erased"));
    assert_eq!(memory.facts(&[old]).expect("read"), []);
}

#[tokio::test]
async fn only_facts_that_still_hold_are_absorbed() {
    let (memory, _, kept, old) = two_said("added").await;
    memory
        .absorb_facts(Vec::new(), vec![(kept.clone(), vec![old.clone()])])
        .await
        .expect("absorbed");
    assert!(
        memory
            .absorb_facts(Vec::new(), vec![(old.clone(), vec![kept.clone()])])
            .await
            .is_err()
    );
    assert!(
        memory
            .absorb_facts(Vec::new(), vec![(kept.clone(), vec![kept])])
            .await
            .is_err()
    );
}

#[tokio::test]
async fn splitting_one_of_two_on_the_same_record_keeps_the_record() {
    let (memory, _, kept, old) = two_said("added").await;
    let twin = memory
        .add_fact(fact("아아를 좋아한다", "r0001"))
        .await
        .expect("added");
    memory
        .absorb_facts(Vec::new(), vec![(kept.clone(), vec![old, twin.clone()])])
        .await
        .expect("absorbed");

    assert!(memory.split_fact(&twin).expect("split"));
    let detail = memory.fact_detail(&kept).expect("read").expect("there");
    assert_eq!(detail.fact.evidence, ["r0001", "r0002"]);
}

#[tokio::test]
async fn a_split_deep_in_merges_is_exact_and_kept_apart_from_the_top() {
    let (memory, config, kept, old) = two_said("added").await;
    drop(config);
    memory
        .absorb_facts(Vec::new(), vec![(kept.clone(), vec![old.clone()])])
        .await
        .expect("absorbed");
    let top = memory
        .add_fact(NewFact {
            evidence: vec![String::from("r0002")],
            ..fact("커피는 늘 아이스 아메리카노다", "r0002")
        })
        .await
        .expect("added");
    memory
        .absorb_facts(Vec::new(), vec![(top.clone(), vec![kept.clone()])])
        .await
        .expect("absorbed");

    assert!(memory.split_fact(&old).expect("split"));

    let top_detail = memory.fact_detail(&top).expect("read").expect("there");
    assert_eq!(top_detail.fact.evidence, ["r0002"]);
    assert_eq!(
        texts(&top_detail.absorbed),
        ["커피는 아이스 아메리카노로 마신다"]
    );
    assert_eq!(
        memory
            .kept_apart(vec![old.clone(), top.clone()])
            .await
            .expect("read")
            .len(),
        1,
        "what the top absorbed was split apart from it"
    );
}
