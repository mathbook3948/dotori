use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::memory;
use super::super::tests::record;
use super::*;

fn fact(text: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: Vec::new(),
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

#[test]
fn every_part_is_found_by_its_name() {
    for area in Area::ALL {
        assert_eq!(Area::named(area.name()), Some(area));
    }
    assert_eq!(Area::named("weather"), None);
}

#[tokio::test]
async fn a_fact_waits_to_be_sorted_until_it_is_in_a_part_and_the_map_says_which() {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("누리상사 다니고 등산 좋아해"))],
    );
    let memory = memory(config);
    let mut ids = Vec::new();
    for text in ["누리상사에서 일한다", "등산을 좋아한다"] {
        ids.push(memory.add_fact(fact(text)).await.expect("added"));
    }

    let mut waiting: Vec<String> = memory
        .facts_to_sort(10)
        .await
        .expect("read")
        .into_iter()
        .map(|fact| fact.id)
        .collect();
    waiting.sort();
    let mut all = ids.clone();
    all.sort();
    assert_eq!(waiting, all);

    memory
        .sort_facts(vec![(ids[0].clone(), Area::Work)])
        .await
        .expect("sorted");

    let waiting = memory.facts_to_sort(10).await.expect("read");
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, ids[1]);
    let map = memory.latest_map(10).expect("mapped");
    let area = |id: &str| {
        map.facts
            .iter()
            .find(|fact| fact.id == id)
            .and_then(|fact| fact.area)
    };
    assert_eq!(area(&ids[0]), Some(Area::Work));
    assert_eq!(area(&ids[1]), None);
}

#[tokio::test]
async fn a_fact_that_ended_is_not_sorted() {
    let config = config();
    record(
        &config,
        &[
            ("heard", Some("owner"), Some("서울 살아")),
            ("heard", Some("owner"), Some("부산으로 이사했어")),
        ],
    );
    let memory = memory(config);
    let seoul = memory.add_fact(fact("서울에 산다")).await.expect("added");
    let busan = memory
        .supersede_fact(seoul, fact("부산에 산다"))
        .await
        .expect("replaced");

    let waiting = memory.facts_to_sort(10).await.expect("read");

    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, busan);
}
