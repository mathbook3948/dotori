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
fn a_new_quote_keeps_only_the_first_words() {
    let form = QuoteForm::new(SpeakerForm::Owner, &"a".repeat(1000), 0);
    assert_eq!(form.text.chars().count(), Quote::KEPT + 1);
}
