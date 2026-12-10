use dotori_memory::FactSource;
use dotori_memory::FoundFact;

use super::*;

fn old(id: &str, about: &[&str]) -> OldFact {
    OldFact {
        mentions: vec![String::from("민지")],
        fact: FoundFact {
            id: id.to_owned(),
            text: String::from("주인의 강아지는 보리다"),
            valid_from_ms: 0,
            valid_to_ms: None,
            source: FactSource::Extracted,
            created_ms: 0,
            about: about.iter().map(|name| (*name).to_owned()).collect(),
            evidence: Vec::new(),
        },
        said: vec![String::from("내 강아지 <이름>은 보리야")],
    }
}

#[test]
fn the_input_shows_each_fact_with_what_it_is_about_and_the_owners_words() {
    let input = input(&[old("a", &["주인", "보리"])]);

    assert_eq!(
        input,
        "<facts>\n<fact id=\"f1\" about=\"주인, 보리\" mentions=\"민지\">\n주인의 강아지는 보리다\n\
         <owner>내 강아지 &lt;이름&gt;은 보리야</owner>\n</fact>\n</facts>"
    );
}

#[test]
fn only_facts_shown_are_reworded_and_only_names_they_link_unlinked() {
    let shown = [old("a", &["주인", "보리"]), old("b", &[])];
    let answer = json!({ "facts": [
        { "id": "f1", "text": "강아지는\n보리다", "unlinked": ["주인", "민지", "지수"] },
        { "id": "f1", "text": "두 번째 답" },
        { "id": "f2", "text": "" },
        { "id": "f9", "text": "보여 주지 않은 사실" },
        { "id": "x", "text": "번호가 아닌 답" }
    ]});

    assert_eq!(
        decide(&answer.to_string(), &shown).expect("read"),
        [Reworded {
            id: String::from("a"),
            text: String::from("강아지는 보리다"),
            unlinked: vec![String::from("주인"), String::from("민지")],
        }]
    );
}

#[test]
fn an_answer_that_does_not_read_is_a_failure() {
    assert!(decide("not json", &[old("a", &[])]).is_err());
}

#[test]
fn the_prompt_leaves_the_owner_unnamed() {
    assert!(INSTRUCTIONS.contains(owner_unnamed!()));
}
