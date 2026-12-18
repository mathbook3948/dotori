use super::super::EntityName;
use super::super::EntityTidying;
use super::super::FactSource;
use super::super::NewFact;
use super::super::tests::config;
use super::super::tests::joined;
use super::super::tests::memory;
use super::super::tests::record;
use super::super::tests::rows;
use super::*;

fn person(name: &str) -> EntityName {
    EntityName {
        kind: String::from("person"),
        name: name.to_owned(),
    }
}

fn about(text: &str, name: &str) -> NewFact {
    NewFact {
        text: text.to_owned(),
        valid_from_ms: 1_000,
        source: FactSource::Extracted,
        about: vec![person(name)],
        mentions: Vec::new(),
        evidence: vec![String::from("r0001")],
        style: 0,
    }
}

async fn family() -> (Arc<Memory>, String, String, String) {
    let config = config();
    record(
        &config,
        &[("heard", Some("owner"), Some("엄마랑 아빠랑 부산 가"))],
    );
    let memory = memory(config);
    for (text, name) in [
        ("어머니는 부산에 산다", "어머니"),
        ("엄마는 산책한다", "엄마"),
        ("아빠는 낚시를 좋아한다", "아빠"),
    ] {
        memory.add_fact(about(text, name)).await.expect("added");
    }
    let map = memory.latest_map(10).expect("mapped");
    let id = |name: &str| {
        map.entities
            .iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id.clone())
            .expect(name)
    };
    (memory.clone(), id("어머니"), id("엄마"), id("아빠"))
}

fn grouped(entity: &str, name: &str) -> EntityTidying {
    EntityTidying {
        joins: Vec::new(),
        groups: vec![(entity.to_owned(), name.to_owned())],
    }
}

fn groups_of(memory: &Memory, name: &str) -> Vec<String> {
    memory
        .latest_map(10)
        .expect("mapped")
        .entities
        .into_iter()
        .find(|entity| entity.name == name)
        .map(|entity| entity.groups)
        .unwrap_or_default()
}

#[tokio::test]
async fn tidying_puts_entities_in_one_group_by_its_name() {
    let (memory, mother, _, father) = family().await;
    memory
        .tidy_entities(1, vec![mother.clone()], grouped(&mother, " 가족 "))
        .await
        .expect("tidied");
    memory
        .tidy_entities(1, vec![father.clone()], grouped(&father, "가족"))
        .await
        .expect("tidied");

    assert_eq!(groups_of(&memory, "어머니"), ["가족"]);
    assert_eq!(groups_of(&memory, "아빠"), ["가족"]);
    assert!(groups_of(&memory, "엄마").is_empty());
    assert_eq!(memory.group_names().await.expect("read"), ["가족"]);
    assert_eq!(rows(&memory, "MATCH (g:Group) RETURN g.id").len(), 1);
    assert_eq!(
        memory
            .untidied_entity(1)
            .await
            .expect("read")
            .map(|card| card.name),
        Some(String::from("엄마"))
    );
}

#[tokio::test]
async fn an_entity_taken_out_of_a_group_stays_out_and_an_empty_group_is_gone() {
    let (memory, mother, _, _) = family().await;
    memory
        .tidy_entities(1, Vec::new(), grouped(&mother, "가족"))
        .await
        .expect("tidied");

    assert!(memory.leave_group(&mother, "가족").expect("left"));
    assert!(!memory.leave_group(&mother, "가족").expect("already out"));
    assert!(groups_of(&memory, "어머니").is_empty());
    assert!(memory.group_names().await.expect("read").is_empty());

    memory
        .tidy_entities(2, Vec::new(), grouped(&mother, "가족"))
        .await
        .expect("tidied");
    assert!(groups_of(&memory, "어머니").is_empty());
    memory
        .tidy_entities(2, Vec::new(), grouped(&mother, "부산 사람들"))
        .await
        .expect("tidied");
    assert_eq!(groups_of(&memory, "어머니"), ["부산 사람들"]);
}

#[tokio::test]
async fn an_entity_joined_into_another_brings_its_groups_and_sends_later_ones_there() {
    let (memory, mother, mom, _) = family().await;
    memory
        .tidy_entities(1, Vec::new(), grouped(&mom, "가족"))
        .await
        .expect("tidied");
    memory
        .tidy_entities(
            1,
            Vec::new(),
            joined(vec![(mother.clone(), vec![mom.clone()])]),
        )
        .await
        .expect("joined");
    assert_eq!(groups_of(&memory, "어머니"), ["가족"]);

    memory
        .tidy_entities(1, Vec::new(), grouped(&mom, "산책 모임"))
        .await
        .expect("tidied");
    assert_eq!(groups_of(&memory, "어머니"), ["가족", "산책 모임"]);

    assert!(memory.leave_group(&mom, "가족").expect("left"));
    assert_eq!(groups_of(&memory, "어머니"), ["산책 모임"]);
    memory
        .tidy_entities(2, Vec::new(), grouped(&mother, "가족"))
        .await
        .expect("tidied");
    assert_eq!(groups_of(&memory, "어머니"), ["산책 모임"]);
}

#[tokio::test]
async fn the_card_tidying_shows_names_the_groups() {
    let (memory, mother, _, _) = family().await;
    memory
        .tidy_entities(1, vec![mother.clone()], grouped(&mother, "가족"))
        .await
        .expect("tidied");
    let cards = memory
        .entities_named_in(
            rows(&memory, "MATCH (f:Fact) RETURN f.id")
                .iter()
                .filter_map(|row| graph::text(&row[0]))
                .collect(),
            String::from("person"),
            String::new(),
        )
        .await
        .expect("read");
    let card = cards.iter().find(|card| card.id == mother).expect("mother");
    assert_eq!(card.groups, ["가족"]);
}

#[tokio::test]
async fn a_split_off_entity_is_compared_again() {
    let (memory, mother, mom, father) = family().await;
    memory
        .tidy_entities(
            1,
            vec![mother.clone(), mom.clone(), father],
            joined(vec![(mother, vec![mom])]),
        )
        .await
        .expect("joined");
    assert_eq!(memory.untidied_entity(1).await.expect("read"), None);
    let alias = rows(&memory, "MATCH (a:Alias) RETURN a.id");
    let alias = graph::text(&alias[0][0]).expect("alias");
    assert!(memory.split_alias(&alias).expect("split"));
    assert_eq!(
        memory
            .untidied_entity(1)
            .await
            .expect("read")
            .map(|card| card.name),
        Some(String::from("엄마"))
    );
}
