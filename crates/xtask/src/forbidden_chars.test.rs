use super::*;

#[test]
fn reports_line_and_name_of_each_forbidden_char() {
    let text = "plain - hyphen\na \u{2014} b\n\u{300C}quoted\u{300D}";

    assert_eq!(
        forbidden_chars_in(text),
        vec![
            ForbiddenChar {
                line: 2,
                name: "em dash"
            },
            ForbiddenChar {
                line: 3,
                name: "left corner bracket"
            },
            ForbiddenChar {
                line: 3,
                name: "right corner bracket"
            },
        ]
    );
}

#[test]
fn allows_ascii_punctuation() {
    assert!(forbidden_chars_in("a - b <T> . * | ~").is_empty());
}

#[test]
fn a_bullet_between_spaces_is_a_separator() {
    let text = "plain\na \u{2022} b\nc\u{2022} d\n\u{2022} e";

    assert_eq!(
        forbidden_chars_in(text),
        vec![ForbiddenChar {
            line: 2,
            name: "spaced bullet"
        }]
    );
}
