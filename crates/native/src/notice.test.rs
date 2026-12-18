use super::*;

#[test]
fn a_tag_must_be_short_text_without_control_characters() {
    assert_eq!(checked_tag("ask:7"), Ok("ask:7"));
    assert!(checked_tag("").is_err());
    assert!(checked_tag("a\0b").is_err());
    assert!(checked_tag("a\nb").is_err());
    assert!(checked_tag(&"x".repeat(MAX_TAG)).is_ok());
    assert!(checked_tag(&"x".repeat(MAX_TAG + 1)).is_err());
}

#[test]
fn words_too_long_are_cut_with_an_ellipsis_and_controls_become_spaces() {
    assert_eq!(capped("짧은 글", 10), "짧은 글");
    assert_eq!(capped("가나다라마", 5), "가나다라마");
    assert_eq!(capped("가나다라마바", 5), "가나다라…");
    assert_eq!(capped("a\u{7}b\nc", 10), "a b\nc");
}

#[test]
fn a_name_that_is_empty_or_holds_a_control_character_is_refused() {
    assert!(plain_name("dotori", "the app name").is_ok());
    assert!(plain_name("", "the app name").is_err());
    assert!(plain_name("do\0tori", "the app name").is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_body_has_its_markup_escaped_before_a_server_that_reads_markup_sees_it() {
    assert_eq!(
        linux_bus::escaped("a & <b>bold</b> > c"),
        "a &amp; &lt;b&gt;bold&lt;/b&gt; &gt; c"
    );
}
