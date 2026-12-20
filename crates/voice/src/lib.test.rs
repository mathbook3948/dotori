use super::*;

#[test]
fn words_are_counted_by_spaces_and_marks_alone_are_not_words() {
    assert_eq!(word_count("내일 세 시에 알려 줘"), 5);
    assert_eq!(word_count("  hello,  world . "), 2);
    assert_eq!(word_count("네"), 1);
    assert_eq!(word_count(""), 0);
}

#[test]
fn each_language_has_its_code() {
    assert_eq!(Language::Korean.code(), "ko");
    assert_eq!(Language::English.code(), "en");
}
