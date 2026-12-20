use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::memory;
use super::super::tests::record;
use super::*;

fn entity(kind: &str, name: &str) -> EntityName {
    EntityName {
        kind: kind.to_owned(),
        name: name.to_owned(),
    }
}

fn fact(text: &str, about: Vec<EntityName>) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about,
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

#[tokio::test]
async fn a_fact_linked_again_keeps_its_links_and_takes_the_new_ones_once() {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("회사 메일은 아웃룩이야"))],
    );
    let memory = memory(config);
    let mail = memory
        .add_fact(fact(
            "회사 메일은 아웃룩을 쓴다",
            vec![entity("thing", "회사 메일")],
        ))
        .await
        .expect("added");
    memory
        .add_fact(fact(
            "누리상사에서 일한다",
            vec![entity("organization", "누리상사")],
        ))
        .await
        .expect("added");

    let unlinked = memory.facts_to_link(1, 10).await.expect("read");
    assert_eq!(unlinked.len(), 2);
    assert_eq!(unlinked[0].said, ["회사 메일은 아웃룩이야"]);

    memory
        .link_facts(
            1,
            unlinked.iter().map(|old| old.fact.id.clone()).collect(),
            vec![Linked {
                id: mail.clone(),
                about: vec![
                    entity("organization", "누리상사"),
                    entity("thing", "회사 메일"),
                ],
                mentions: vec![entity("thing", "아웃룩")],
            }],
        )
        .await
        .expect("linked");

    let linked = memory.facts(std::slice::from_ref(&mail)).expect("read");
    let mut about = linked[0].about.clone();
    about.sort();
    assert_eq!(about, ["누리상사", "회사 메일"]);
    let map = memory.latest_map(10).expect("mapped");
    assert_eq!(
        map.entities
            .iter()
            .filter(|entity| entity.name == "누리상사")
            .count(),
        1
    );
    assert!(map.entities.iter().any(|entity| entity.name == "아웃룩"));
    assert!(memory.facts_to_link(1, 10).await.expect("read").is_empty());
    assert_eq!(memory.facts_to_link(2, 10).await.expect("read").len(), 2);
}
