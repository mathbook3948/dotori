use dotori_memory::FactSource;

use super::*;

fn fact(id: &str, text: &str, about: &[&str]) -> FoundFact {
    FoundFact {
        id: id.to_owned(),
        text: text.to_owned(),
        valid_from_ms: 0,
        valid_to_ms: None,
        source: FactSource::Extracted,
        created_ms: 0,
        about: about.iter().map(|name| (*name).to_owned()).collect(),
        evidence: Vec::new(),
    }
}

#[test]
fn a_fact_left_out_or_given_a_part_that_is_none_goes_under_the_others() {
    let waiting = [
        fact("a", "누리상사에서 일한다", &["누리상사"]),
        fact("b", "등산을 좋아한다", &[]),
        fact("c", "거실에 화분이 셋 있다", &["화분"]),
    ];
    let answer = json!({
        "facts": [
            { "fact": "f1", "area": "work" },
            { "fact": "f3", "area": "garden" },
            { "fact": "f9", "area": "money" }
        ]
    })
    .to_string();

    let sorted = decide(&answer, &waiting).expect("read");

    assert_eq!(
        sorted,
        [
            (String::from("a"), Area::Work),
            (String::from("b"), Area::Other),
            (String::from("c"), Area::Other),
        ]
    );
}

#[test]
fn an_answer_that_does_not_read_sorts_nothing() {
    assert!(decide("{}", &[fact("a", "누리상사에서 일한다", &[])]).is_err());
}

#[test]
fn the_model_sees_each_fact_with_what_it_is_about() {
    let input = input(&[fact("a", "3층 <프린터>를 쓴다", &["회사 프린터"])]);

    assert_eq!(
        input,
        "<facts>\n<fact id=\"f1\" about=\"회사 프린터\">3층 &lt;프린터&gt;를 쓴다</fact>\n</facts>"
    );
}

#[test]
fn every_part_is_explained_to_the_model() {
    for area in Area::ALL {
        assert!(INSTRUCTIONS.contains(&format!("- `{}`:", area.name())));
    }
}
