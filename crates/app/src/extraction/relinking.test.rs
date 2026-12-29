use dotori_memory::FactSource;
use dotori_memory::FoundFact;

use super::*;

fn old(id: &str, text: &str) -> OldFact {
    OldFact {
        fact: FoundFact {
            id: id.to_owned(),
            text: text.to_owned(),
            valid_from_ms: 0,
            valid_to_ms: None,
            source: FactSource::Extracted,
            created_ms: 0,
            about: Vec::new(),
            evidence: Vec::new(),
        },
        style: 0,
        mentions: Vec::new(),
        said: vec![String::from("회사 프린터는 3층에 있어")],
    }
}

fn card(kind: &str, name: &str) -> EntityCard {
    EntityCard {
        id: format!("id-{name}"),
        kind: kind.to_owned(),
        name: name.to_owned(),
        aliases: vec![String::from("회사")],
        groups: Vec::new(),
        facts: Vec::new(),
    }
}

#[test]
fn a_fact_takes_the_known_and_new_entities_it_lacks_by_id() {
    let old = [
        old("fact-1", "회사 프린터는 3층에 있다"),
        old("fact-2", "고양이를 키운다"),
    ];
    let known = [card("organization", "누리상사")];
    let answer = json!({
        "entities": [{ "id": "n1", "kind": "thing", "name": "3층" }],
        "facts": [
            { "fact": "f1", "about": ["e1", 3], "mentions": ["n1", "e1"] },
            { "fact": "f1", "about": ["n1"] },
            { "fact": "f2", "about": [] },
            { "fact": "f9", "about": ["e1"] }
        ]
    })
    .to_string();

    let linked = decide(&answer, &old, &known).expect("read");

    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].id, "fact-1");
    assert_eq!(linked[0].about[0].name, "누리상사");
    assert_eq!(linked[0].about.len(), 1);
    assert_eq!(linked[0].mentions[0].name, "3층");
    assert_eq!(linked[0].mentions.len(), 1);
}

#[test]
fn the_input_shows_known_entities_with_every_name_then_the_facts_with_the_owners_words() {
    let shown = input(
        &[old("fact-1", "회사 프린터는 3층에 있다")],
        &[card("organization", "누리상사")],
    );

    assert!(
        shown.starts_with(
            "<known_entities>\n<entity id=\"e1\" kind=\"organization\">누리상사, 회사</entity>\n"
        ),
        "{shown}"
    );
    assert!(
        shown.contains(
            "<fact id=\"f1\" about=\"\" mentions=\"\">\n회사 프린터는 3층에 있다\n<owner>회사 프린터는 3층에 있어</owner>"
        ),
        "{shown}"
    );
}
