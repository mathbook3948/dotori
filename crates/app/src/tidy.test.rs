use dotori_memory::FactSource;

use super::*;

fn shown(n: usize) -> Vec<Shown> {
    (1..=n)
        .map(|n| Shown {
            fact: FoundFact {
                id: format!("id{n}"),
                text: format!("사실 {n}"),
                valid_from_ms: 0,
                valid_to_ms: None,
                source: FactSource::Extracted,
                created_ms: 0,
                about: Vec::new(),
                evidence: Vec::new(),
            },
            said: vec![format!("말 {n}")],
            day: String::from("2026-12-16"),
        })
        .collect()
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_owned(), b.to_owned())
}

#[test]
fn a_merge_names_shown_facts_once_each() {
    let answer = r#"{"merges": [
        {"keep": "f1", "same": ["f2", "f1", "f9", "f2"]},
        {"keep": "f2", "same": ["f3"]},
        {"keep": "f3", "same": ["f1"]}
    ]}"#;
    assert_eq!(
        decide(answer, &shown(6), &[]).expect("read"),
        [(String::from("id1"), vec![String::from("id2")])]
    );
}

#[test]
fn a_set_holding_two_facts_split_apart_merges_nothing() {
    let answer = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3"]}]}"#;
    assert_eq!(
        decide(answer, &shown(6), &[pair("id3", "id2")]).expect("read"),
        []
    );
}

#[test]
fn facts_about_different_people_are_never_merged() {
    let mut shown = shown(6);
    shown[0].fact.about = vec![String::from("민수")];
    shown[1].fact.about = vec![String::from("지수")];
    shown[2].fact.about = vec![String::from("민수"), String::from("부산")];
    let answer = r#"{"merges": [{"keep": "f1", "same": ["f2"]}, {"keep": "f3", "same": ["f1"]}]}"#;
    assert_eq!(
        decide(answer, &shown, &[]).expect("read"),
        [(String::from("id3"), vec![String::from("id1")])]
    );
}

#[test]
fn an_answer_that_merges_away_too_many_merges_none() {
    let four = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3", "f4", "f5"]}]}"#;
    assert_eq!(decide(four, &shown(7), &[]).expect("read"), []);
    let most_shown = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3"]}]}"#;
    assert_eq!(decide(most_shown, &shown(3), &[]).expect("read"), []);
    let one = r#"{"merges": [{"keep": "f1", "same": ["f2"]}]}"#;
    assert_eq!(decide(one, &shown(2), &[]).expect("read").len(), 1);
}

#[test]
fn the_input_shows_each_fact_with_the_owners_words() {
    let input = input(&shown(2));
    assert!(
        input.contains(
            "<fact id=\"f2\" from=\"2026-12-16\" about=\"\">\n사실 2\n<owner>말 2</owner>"
        )
    );
}

fn cards(n: usize) -> Vec<EntityCard> {
    (1..=n)
        .map(|n| EntityCard {
            id: format!("e-id{n}"),
            kind: String::from("person"),
            name: format!("이름 {n}"),
            aliases: vec![format!("별명 {n}")],
            facts: vec![format!("사실 {n}")],
        })
        .collect()
}

#[test]
fn entities_join_by_their_shown_ids_and_stay_apart_once_split() {
    let answer =
        r#"{"same": [{"keep": "e1", "same": ["e2", "f1"]}, {"keep": "e3", "same": ["e4", "e5"]}]}"#;
    assert_eq!(
        decide_entities(answer, &cards(10), &[pair("e-id4", "e-id5")]).expect("read"),
        [(String::from("e-id1"), vec![String::from("e-id2")])]
    );
}

#[test]
fn the_entity_input_shows_every_name_and_a_few_facts() {
    let input = entity_input(&cards(1));
    assert!(input.contains(
        "<entity id=\"e1\" kind=\"person\" names=\"이름 1, 별명 1\">\n<fact>사실 1</fact>"
    ));
}
