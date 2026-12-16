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
fn facts_the_owner_split_apart_stay_apart() {
    let answer = r#"{"merges": [{"keep": "f1", "same": ["f2", "f3"]}]}"#;
    assert_eq!(
        decide(answer, &shown(6), &[pair("id2", "id1")]).expect("read"),
        [(String::from("id1"), vec![String::from("id3")])]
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
