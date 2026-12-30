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
fn a_fact_left_out_or_given_too_few_messages_waits() {
    let waiting = [
        fact("a", "춘천에 산다", &["춘천"]),
        fact("b", "우유를 못 마신다", &[]),
        fact("c", "거실에 화분이 셋 있다", &["화분"]),
    ];
    let answer = json!({
        "facts": [
            { "fact": "f1", "messages": [" 우산\n챙겨? ", "오늘 추워?", "오늘 추워?", "", "근처 맛집"] },
            { "fact": "f3", "messages": ["물 언제 줬지", "물 언제 줬지", "가".repeat(LONGEST + 1)] },
            { "fact": "f9", "messages": ["하나", "둘", "셋"] }
        ]
    })
    .to_string();

    let foreseen = decide(&answer, &waiting).expect("read");

    assert_eq!(foreseen.len(), 1);
    assert_eq!(foreseen[0].0.id, "a");
    assert_eq!(foreseen[0].1, ["우산 챙겨?", "오늘 추워?", "근처 맛집"]);
}

#[test]
fn an_answer_that_does_not_read_or_writes_nothing_failed() {
    let waiting = [fact("a", "춘천에 산다", &[])];

    assert!(decide("{}", &waiting).is_err());
    assert!(decide(r#"{"facts":[]}"#, &waiting).is_err());
}

#[test]
fn the_model_is_told_the_language_and_how_many_and_sees_each_fact() {
    let told = instructions(Language::Korean);

    assert!(told.contains(&format!("{CUES} messages")) && told.contains("Write in Korean"));
    assert!(!told.contains('{'));
    assert_eq!(
        facts_input(&[fact("a", "3층 <프린터>를 쓴다", &["회사 프린터"])]),
        "<facts>\n<fact id=\"f1\" about=\"회사 프린터\">3층 &lt;프린터&gt;를 쓴다</fact>\n</facts>"
    );
}
