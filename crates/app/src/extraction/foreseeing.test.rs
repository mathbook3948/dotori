use super::super::tests::found;
use super::*;

#[test]
fn a_fact_left_out_or_given_too_few_messages_waits() {
    let waiting = [
        found("a", "춘천에 산다", &["춘천"]),
        found("b", "우유를 못 마신다", &[]),
        found("c", "거실에 화분이 셋 있다", &["화분"]),
    ];
    let answer = json!({
        "facts": [
            { "fact": "f1", "messages": [" 우산\n챙겨? ", "오늘 추워?", "오늘 추워?", "", "근처 맛집"], "home": true },
            { "fact": "f3", "messages": ["물 언제 줬지", "물 언제 줬지", "가".repeat(LONGEST + 1)] },
            { "fact": "f9", "messages": ["하나", "둘", "셋"] }
        ]
    })
    .to_string();

    let foreseen = decide(&answer, &waiting).expect("read");

    assert_eq!(foreseen.len(), 1);
    assert_eq!(foreseen[0].fact.id, "a");
    assert_eq!(foreseen[0].cues, ["우산 챙겨?", "오늘 추워?", "근처 맛집"]);
    assert!(foreseen[0].home);
}

#[test]
fn an_answer_that_does_not_read_or_writes_nothing_failed() {
    let waiting = [found("a", "춘천에 산다", &[])];

    assert!(decide("{}", &waiting).is_err());
    assert!(decide(r#"{"facts":[]}"#, &waiting).is_err());
}

#[test]
fn the_model_is_told_the_language_and_how_many_and_sees_each_fact() {
    let told = instructions(Language::Korean);

    assert!(told.contains(&format!("{CUES} messages")) && told.contains("Write in Korean"));
    assert!(!told.contains('{'));
    assert_eq!(
        facts_input(&[found("a", "3층 <프린터>를 쓴다", &["회사 프린터"])]),
        "<facts>\n<fact id=\"f1\" about=\"회사 프린터\">3층 &lt;프린터&gt;를 쓴다</fact>\n</facts>"
    );
}
