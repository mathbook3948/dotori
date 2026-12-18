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
fn a_new_quote_keeps_only_the_first_words() {
    let form = QuoteForm::new(SpeakerForm::Owner, &"a".repeat(1000), 0);
    assert_eq!(form.text.chars().count(), Quote::KEPT + 1);
}
