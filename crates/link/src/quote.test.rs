use super::*;

#[test]
fn a_quote_passes_through_its_form_unchanged() {
    let form = QuoteForm::new(
        SpeakerForm::Dotori,
        "내일 9시에 회의가 있어요",
        1_765_000_000_123,
    );
    let line = serde_json::to_string(&form).expect("serialized");
    let read: QuoteForm = serde_json::from_str(&line).expect("read");
    assert_eq!(read, form);
    assert_eq!(QuoteForm::of(&read.into_quote()), form);
}

#[test]
fn a_quote_says_where_its_message_was_said_only_when_that_is_elsewhere() {
    let here = QuoteForm::new(SpeakerForm::Dotori, "hi", 1);
    let line = serde_json::to_string(&here).expect("serialized");
    assert_eq!(line, r#"{"by":"dotori","text":"hi","at":1}"#);
    assert_eq!(serde_json::from_str::<QuoteForm>(&line).ok(), Some(here));

    let there = QuoteForm::new(SpeakerForm::Dotori, "hi", 1).from_place("slack", "C1/2.3");
    let line = serde_json::to_string(&there).expect("serialized");
    assert_eq!(
        line,
        r#"{"by":"dotori","text":"hi","at":1,"said_in":{"channel":"slack","place":"C1/2.3"}}"#
    );
    let read: QuoteForm = serde_json::from_str(&line).expect("read");
    assert_eq!(QuoteForm::of(&read.into_quote()), there);
}

#[test]
fn a_quote_is_kept_whole_and_shown_by_its_first_words() {
    let long = "가".repeat(1000);
    let form = QuoteForm::new(SpeakerForm::Owner, &long, 0);
    assert_eq!(form.text, long);
    assert_eq!(form.opening(), "가".repeat(SHOWN));
}

#[test]
fn a_quote_an_earlier_dotori_cut_short_quotes_the_same_message() {
    let long = format!("{} {}", "가".repeat(SHOWN - 1), "나".repeat(50));
    let whole = QuoteForm::new(SpeakerForm::Dotori, &long, 5);
    let cut = QuoteForm::new(
        SpeakerForm::Dotori,
        &format!("{}…", "가".repeat(SHOWN - 1)),
        5,
    );
    assert!(whole.quotes_same(&cut));
    assert!(!whole.quotes_same(&QuoteForm::new(SpeakerForm::Dotori, "가", 5)));
}
