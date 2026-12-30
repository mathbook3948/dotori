use super::super::tests::found;
use super::*;

#[test]
fn a_fact_left_out_or_given_a_part_that_is_none_stays_unsorted() {
    let waiting = [
        found("a", "누리상사에서 일한다", &["누리상사"]),
        found("b", "등산을 좋아한다", &[]),
        found("c", "거실에 화분이 셋 있다", &["화분"]),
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

    assert_eq!(sorted, [(String::from("a"), Area::Work)]);
}

#[test]
fn an_answer_that_does_not_read_or_sorts_nothing_failed() {
    let waiting = [found("a", "누리상사에서 일한다", &[])];

    assert!(decide("{}", &waiting).is_err());
    assert!(decide(r#"{"facts":[]}"#, &waiting).is_err());
}

#[test]
fn the_model_sees_each_fact_with_what_it_is_about() {
    let input = facts_input(&[found("a", "3층 <프린터>를 쓴다", &["회사 프린터"])]);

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
