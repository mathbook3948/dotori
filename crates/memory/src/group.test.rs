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

fn group_names(memory: &Memory) -> Vec<String> {
    let mut names: Vec<String> = rows(memory, "MATCH (g:Group) RETURN g.name")
        .iter()
        .filter_map(|row| text(&row[0]))
        .collect();
    names.sort();
    names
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
    assert_eq!(group_names(&memory), ["가족"]);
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
    assert!(group_names(&memory).is_empty());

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

fn group_id(memory: &Memory, name: &str) -> String {
    let found = rows(memory, "MATCH (g:Group) RETURN g.id, g.name");
    found
        .iter()
        .find(|row| graph::text(&row[1]).as_deref() == Some(name))
        .and_then(|row| graph::text(&row[0]))
        .expect(name)
}

fn name_id(memory: &Memory, name: &str) -> String {
    let found = rows(memory, "MATCH (n:GroupName) RETURN n.id, n.name");
    found
        .iter()
        .find(|row| graph::text(&row[1]).as_deref() == Some(name))
        .and_then(|row| graph::text(&row[0]))
        .expect(name)
}

async fn two_families() -> (Arc<Memory>, String, String, String) {
    let (memory, mother, mom, father) = family().await;
    for (entity, name) in [
        (&mother, "가족"),
        (&father, "우리 가족"),
        (&mom, "우리 가족"),
    ] {
        memory
            .tidy_entities(1, Vec::new(), grouped(entity, name))
            .await
            .expect("grouped");
    }
    memory
        .tidy_entities(1, Vec::new(), grouped(&mom, "가족"))
        .await
        .expect("grouped");
    (memory, mother, mom, father)
}

#[tokio::test]
async fn a_group_joined_into_another_takes_its_members_and_its_name_leads_there() {
    let (memory, _, _, _) = two_families().await;
    let (family, ours) = (group_id(&memory, "가족"), group_id(&memory, "우리 가족"));
    memory
        .join_groups(1, vec![ours.clone()], vec![(family.clone(), vec![ours])])
        .await
        .expect("joined");

    assert_eq!(groups_of(&memory, "어머니"), ["가족"]);
    assert_eq!(groups_of(&memory, "엄마"), ["가족"]);
    assert_eq!(groups_of(&memory, "아빠"), ["가족"]);
    assert_eq!(group_names(&memory), ["가족"]);
    let map = memory.latest_map(10).expect("mapped");
    assert_eq!(map.groups.len(), 1);
    assert_eq!(map.groups[0].names[0].1, "우리 가족");

    let kept = group_id(&memory, "가족");
    let card = memory.untidied_group(2).await.expect("read").expect("one");
    assert_eq!(card.id, kept);
    assert_eq!(card.names, ["우리 가족"]);
}

#[tokio::test]
async fn splitting_a_group_name_brings_back_exactly_its_members_and_keeps_them_apart() {
    let (memory, _, _, father) = two_families().await;
    let (family, ours) = (group_id(&memory, "가족"), group_id(&memory, "우리 가족"));
    memory
        .join_groups(1, Vec::new(), vec![(family.clone(), vec![ours.clone()])])
        .await
        .expect("joined");
    memory
        .tidy_entities(1, Vec::new(), grouped(&father, "우리 가족"))
        .await
        .expect("grouped again by the other name");

    assert!(
        memory
            .split_group_name(&name_id(&memory, "우리 가족"))
            .expect("split")
    );
    assert_eq!(groups_of(&memory, "어머니"), ["가족"]);
    assert_eq!(groups_of(&memory, "엄마"), ["가족", "우리 가족"]);
    assert_eq!(groups_of(&memory, "아빠"), ["우리 가족"]);
    assert_eq!(group_id(&memory, "우리 가족"), ours);
    assert_eq!(
        memory
            .groups_kept_apart(vec![family.clone(), ours.clone()])
            .await
            .expect("read"),
        [(family.clone().min(ours.clone()), family.max(ours))]
    );
    assert!(rows(&memory, "MATCH (n:GroupName) RETURN n.id").is_empty());
}

#[tokio::test]
async fn names_joined_twice_split_back_in_any_order() {
    let (memory, mother, _, father) = family().await;
    for (entity, name) in [(&mother, "가족"), (&father, "우리 가족")] {
        memory
            .tidy_entities(1, Vec::new(), grouped(entity, name))
            .await
            .expect("grouped");
    }
    let found = rows(&memory, "MATCH (e:Entity {name: '엄마'}) RETURN e.id");
    let mom = graph::text(&found[0][0]).expect("mom");
    memory
        .tidy_entities(1, Vec::new(), grouped(&mom, "식구"))
        .await
        .expect("grouped");
    let (family, ours, folks) = (
        group_id(&memory, "가족"),
        group_id(&memory, "우리 가족"),
        group_id(&memory, "식구"),
    );
    memory
        .join_groups(1, Vec::new(), vec![(ours.clone(), vec![folks])])
        .await
        .expect("joined");
    memory
        .join_groups(1, Vec::new(), vec![(family, vec![ours])])
        .await
        .expect("joined");
    assert_eq!(groups_of(&memory, "엄마"), ["가족"]);

    assert!(
        memory
            .split_group_name(&name_id(&memory, "우리 가족"))
            .expect("split")
    );
    assert_eq!(groups_of(&memory, "어머니"), ["가족"]);
    assert_eq!(groups_of(&memory, "아빠"), ["우리 가족"]);
    assert_eq!(groups_of(&memory, "엄마"), ["우리 가족"]);
    assert!(
        memory
            .split_group_name(&name_id(&memory, "식구"))
            .expect("split")
    );
    assert_eq!(groups_of(&memory, "엄마"), ["식구"]);
    assert_eq!(groups_of(&memory, "아빠"), ["우리 가족"]);
}

#[tokio::test]
async fn an_entity_kept_out_of_the_group_kept_stays_out_and_comes_back_with_a_split() {
    let (memory, mother, _, father) = family().await;
    for (entity, name) in [(&mother, "가족"), (&father, "우리 가족")] {
        memory
            .tidy_entities(1, Vec::new(), grouped(entity, name))
            .await
            .expect("grouped");
    }
    memory
        .tidy_entities(1, Vec::new(), grouped(&father, "가족"))
        .await
        .expect("grouped");
    assert!(memory.leave_group(&father, "가족").expect("left"));
    let (family, ours) = (group_id(&memory, "가족"), group_id(&memory, "우리 가족"));
    memory
        .join_groups(1, Vec::new(), vec![(family, vec![ours])])
        .await
        .expect("joined");
    assert!(groups_of(&memory, "아빠").is_empty());
    memory
        .tidy_entities(2, Vec::new(), grouped(&father, "우리 가족"))
        .await
        .expect("grouped by the other name");
    assert!(groups_of(&memory, "아빠").is_empty());

    assert!(
        memory
            .split_group_name(&name_id(&memory, "우리 가족"))
            .expect("split")
    );
    assert_eq!(groups_of(&memory, "아빠"), ["우리 가족"]);
}

#[tokio::test]
async fn a_group_emptied_by_leaving_goes_with_its_names() {
    let (memory, mother, _, father) = family().await;
    for (entity, name) in [(&mother, "가족"), (&father, "우리 가족")] {
        memory
            .tidy_entities(1, Vec::new(), grouped(entity, name))
            .await
            .expect("grouped");
    }
    let (family, ours) = (group_id(&memory, "가족"), group_id(&memory, "우리 가족"));
    memory
        .join_groups(1, Vec::new(), vec![(family, vec![ours])])
        .await
        .expect("joined");
    assert!(memory.leave_group(&mother, "가족").expect("left"));
    assert!(memory.leave_group(&father, "가족").expect("left"));
    assert!(rows(&memory, "MATCH (g:Group) RETURN g.id").is_empty());
    assert!(rows(&memory, "MATCH (n:GroupName) RETURN n.id").is_empty());
}

#[tokio::test]
async fn groups_near_one_share_members_then_its_facts_then_a_word_however_many_there_are() {
    let (memory, mother, mom, father) = family().await;
    for n in 0..25 {
        memory
            .tidy_entities(1, Vec::new(), grouped(&mother, &format!("a{n:02}")))
            .await
            .expect("grouped");
    }
    for (entity, name) in [
        (&mom, "가족"),
        (&mom, "우리 가족"),
        (&mother, "가족 모임"),
        (&father, "우리 집"),
    ] {
        memory
            .tidy_entities(1, Vec::new(), grouped(entity, name))
            .await
            .expect("grouped");
    }
    let map = memory.latest_map(10).expect("mapped");
    let group = |name: &str| {
        map.groups
            .iter()
            .find(|group| group.name == name)
            .map(|group| group.id.clone())
            .expect(name)
    };
    let fishing = map
        .facts
        .iter()
        .find(|fact| fact.text == "아빠는 낚시를 좋아한다")
        .map(|fact| fact.id.clone())
        .expect("the fact");

    let near = memory
        .groups_near(group("가족"), vec![fishing])
        .await
        .expect("found");
    let names: Vec<&str> = near.iter().map(|card| card.name.as_str()).collect();
    assert_eq!(
        names,
        ["우리 가족", "우리 집", "가족 모임"],
        "a shared member first, then a group the facts name, then a shared word, past 25 others \
         before them by name"
    );
}

#[tokio::test]
async fn an_entity_is_shown_the_groups_its_near_facts_name_then_those_its_words_name() {
    let (memory, mother, mom, father) = family().await;
    for (entity, name) in [(&mom, "가족"), (&father, "가족"), (&mother, "산책 모임")] {
        memory
            .tidy_entities(1, Vec::new(), grouped(entity, name))
            .await
            .expect("grouped");
    }
    let facts: Vec<String> = memory
        .latest_map(10)
        .expect("mapped")
        .facts
        .into_iter()
        .map(|fact| fact.id)
        .collect();
    assert_eq!(
        memory
            .group_names_near(facts, Vec::new())
            .await
            .expect("read"),
        ["가족", "산책 모임"]
    );
    assert_eq!(
        memory
            .group_names_near(Vec::new(), vec![String::from("산책 친구")])
            .await
            .expect("read"),
        ["산책 모임"],
        "with no fact near, a word of its name still finds a group"
    );
}

#[tokio::test]
async fn a_word_meets_another_name_of_a_group_whatever_the_case() {
    let (memory, mother, mom, father) = family().await;
    for (entity, name) in [(&mom, "Team"), (&father, "축구"), (&mother, "TEAM B")] {
        memory
            .tidy_entities(1, Vec::new(), grouped(entity, name))
            .await
            .expect("grouped");
    }
    let map = memory.latest_map(10).expect("mapped");
    let group = |name: &str| {
        map.groups
            .iter()
            .find(|group| group.name == name)
            .map(|group| group.id.clone())
            .expect(name)
    };
    let (team, football) = (group("Team"), group("축구"));
    memory
        .join_groups(1, Vec::new(), vec![(football, vec![group("TEAM B")])])
        .await
        .expect("joined");

    let near = memory.groups_near(team, Vec::new()).await.expect("found");
    let names: Vec<&str> = near.iter().map(|card| card.name.as_str()).collect();
    assert_eq!(names, ["축구"]);
}
