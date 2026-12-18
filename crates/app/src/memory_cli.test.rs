use dotori_memory::Replaced;

use super::*;

fn fact(id: &str, text: &str, ended: Option<i64>) -> FoundFact {
    FoundFact {
        id: id.to_owned(),
        text: text.to_owned(),
        valid_from_ms: 0,
        valid_to_ms: ended,
        source: FactSource::Extracted,
        created_ms: 0,
        about: vec![String::from("민수")],
        evidence: vec![String::from("r0001")],
    }
}

#[test]
fn the_list_names_each_fact_with_its_number_and_evidence() {
    let one = listed(&[fact("0193", "민수는 농구를 해요", None)]);
    assert_eq!(
        one,
        "Latest 1 fact:\n\
         [fact 0193] since 1970-01-01 00:00 UTC: 민수는 농구를 해요 (rests on record r0001)\n"
    );

    let two = listed(&[
        fact("0193", "민수는 농구를 해요", None),
        fact("0192", "민수는 가끔 농구를 해요", Some(86_400_000)),
    ]);
    assert!(two.starts_with("Latest 2 facts:\n"), "{two}");
    assert!(
        two.contains(
            "[fact 0192] since 1970-01-01 00:00 UTC, ended 1970-01-02 00:00 UTC: \
             민수는 가끔 농구를 해요 (rests on record r0001)"
        ),
        "{two}"
    );
    assert_eq!(listed(&[]), "No facts yet.\n");
}

#[test]
fn one_fact_shows_its_evidence_and_the_facts_around_it() {
    let detail = FactDetail {
        absorbed: Vec::new(),
        fact: fact("0193", "민수는 농구를 해요", None),
        records: vec![Evidence {
            record: String::from("r0001"),
            at_ms: 0,
            kind: String::from("heard"),
            channel: Some(String::from("telegram")),
            place: Some(String::from("C1")),
            sender: Some(String::from("민수")),
            role: Some(String::from("other")),
            text: Some(String::from("나 농구 좋아해")),
        }],
        previous: vec![Replaced {
            fact: fact("0192", "민수는 가끔 농구를 해요", Some(1)),
            by_tidying: false,
        }],
        next: None,
        passed: false,
    };

    assert_eq!(
        detailed(&detail),
        "fact 0193\n\
         \u{20}\u{20}text: 민수는 농구를 해요\n\
         \u{20}\u{20}since: 1970-01-01 00:00 UTC\n\
         \u{20}\u{20}source: extracted\n\
         \u{20}\u{20}about: 민수\n\
         \u{20}\u{20}evidence:\n\
         \u{20}\u{20}\u{20}\u{20}[record r0001] 1970-01-01 00:00 UTC in telegram C1, 민수: 나 농구 좋아해\n\
         \u{20}\u{20}replaced: 0192 since 1970-01-01 00:00 UTC: 민수는 가끔 농구를 해요\n"
    );
}

#[test]
fn a_record_without_a_sender_says_what_made_it() {
    let made = Evidence {
        record: String::from("r0002"),
        at_ms: 0,
        kind: String::from("acted"),
        channel: None,
        place: None,
        sender: None,
        role: None,
        text: None,
    };
    assert_eq!(
        evidence(&made),
        "[record r0002] 1970-01-01 00:00 UTC, dotori: (no text)"
    );
}

#[test]
fn the_status_lines_up_counts_and_the_latest_record() {
    let overview = MemoryOverview {
        facts: 1_284,
        live_facts: 1_190,
        records: 8_902,
        unread_records: 12,
        entities: 96,
        latest_record_at_ms: Some(0),
        model: Some(String::from("koen-e5-tiny")),
    };
    assert_eq!(
        status(&overview),
        "facts: 1,284 (1,190 still true)\n\
         records: 8,902 (12 not extracted)\n\
         entities: 96\n\
         latest record: 1970-01-01 00:00 UTC\n\
         vectors: koen-e5-tiny\n"
    );
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(999), "999");
    assert_eq!(thousands(1_000), "1,000");
    assert_eq!(thousands(1_234_567), "1,234,567");
}

#[test]
fn a_long_fact_is_cut_to_one_line() {
    let long = "가".repeat(401);
    let cut = one_line(&long);
    assert_eq!(cut.chars().count(), 401);
    assert!(cut.ends_with('…'), "{cut}");
    assert_eq!(one_line("가"), "가");
}
