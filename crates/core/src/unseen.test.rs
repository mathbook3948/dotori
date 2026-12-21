use super::*;

#[test]
fn reordering_invisible_and_control_characters_show_as_escapes() {
    assert_eq!(
        shown("rm -rf ~/\u{202e}txt.exe"),
        "rm -rf ~/<U+202E>txt.exe"
    );
    assert_eq!(shown("curl x\u{200b}y"), "curl x<U+200B>y");
    assert_eq!(shown("echo \u{1b}[2Kok"), "echo <U+001B>[2Kok");
    assert_eq!(shown("a\rb"), "a<U+000D>b");
    assert_eq!(shown("tag\u{e0041}\u{e0042}"), "tag<U+E0041><U+E0042>");
    assert_eq!(shown("\u{3164}"), "<U+3164>");
}

#[test]
fn line_breaks_tabs_and_emoji_stay_as_they_are() {
    for plain in [
        "line one\nline two\r\n\tindented",
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
        "다람쥐 헌 쳇바퀴",
    ] {
        assert!(matches!(shown(plain), Cow::Borrowed(_)), "{plain:?}");
    }
    assert_eq!(shown("a\u{200d}b"), "a<U+200D>b");
}

#[test]
fn each_finding_says_what_it_is_and_where() {
    let found: Vec<_> = find("a\u{202e}b\u{200b}\u{7}").collect();
    assert_eq!(
        found,
        [
            (1, '\u{202e}', Unseen::Reorders),
            (3, '\u{200b}', Unseen::Invisible),
            (4, '\u{7}', Unseen::Control),
        ]
    );
}
