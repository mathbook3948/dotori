use super::*;

#[test]
fn every_word_must_show_up_in_some_text_letter_case_aside() {
    let query = Query::of(" 치과  Report ");
    assert!(query.finds(&["내일 치과 가기", "REPORT.pdf"]));
    assert!(!query.finds(&["내일 치과 가기"]));
    assert!(Query::of("  ").is_empty());
    assert!(Query::of("").finds(&["무엇이든"]));
}

#[test]
fn places_are_where_the_words_stand_in_the_text_as_written() {
    let text = "치과 예약, 그 치과에 Report 보내기";
    let shown: Vec<&str> = Query::of("report 치과")
        .places(text)
        .into_iter()
        .map(|place| &text[place])
        .collect();
    assert_eq!(shown, ["치과", "치과", "Report"]);
}

#[test]
fn places_that_overlap_are_one() {
    let places = Query::of("가나 나다").places("가나다");
    assert_eq!(places.len(), 1);
    assert_eq!(places[0], 0..9);
}

#[test]
fn a_letter_that_grows_in_lower_case_keeps_its_place() {
    let text = "İstanbul 여행";
    let places = Query::of("여행").places(text);
    assert_eq!(places.len(), 1);
    assert_eq!(&text[places[0].clone()], "여행");
}
