use super::*;
use crate::window::select::Selection;

fn lines(count: usize) -> String {
    let lines: Vec<_> = (1..=count).map(|n| format!("line {n}")).collect();
    lines.join("\n")
}

fn wrapped(text: &str) -> Vec<&str> {
    rows(text).map(|row| row.text).collect()
}

#[test]
fn a_text_of_a_few_rows_shows_whole() {
    for text in ["", "done\n", &lines(12), &format!("{}\n\n", lines(12))] {
        assert_eq!(first_rows(text), None, "{text}");
    }
}

#[test]
fn a_long_text_shows_its_first_rows() {
    assert_eq!(first_rows(&lines(13)), Some(lines(8).as_str()));
    assert_eq!(first_rows(&lines(90_000)), Some(lines(8).as_str()));
}

#[test]
fn one_long_line_folds_by_the_rows_it_wraps_to() {
    assert_eq!(first_rows(&"a".repeat(80 * 12)), None);
    assert_eq!(
        first_rows(&"a".repeat(80 * 12 + 1)),
        Some("a".repeat(80 * 8).as_str())
    );
    assert_eq!(
        first_rows(&"가".repeat(40 * 12 + 1)),
        Some("가".repeat(40 * 8).as_str()),
        "a Hangul syllable takes two columns"
    );
}

#[test]
fn a_row_ends_between_words_and_keeps_every_character() {
    let text = format!("{}\n\n\tend", "word ".repeat(40));

    let rows = wrapped(&text);

    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0], "word ".repeat(16));
    assert_eq!(rows.join(""), text.replace('\n', ""));
    assert_eq!(wrapped("one\r\ntwo"), ["one", "two"]);
}

#[test]
fn a_wrapped_line_copies_as_the_line_it_was() {
    let selection = Selection::default();
    selection.begin(gpui::black());
    let text = format!("{}\n\nend", "word ".repeat(40).trim_end());

    drop(Face::Code.body(&text, &selection.pen(0)));

    selection.press_all(0);
    assert_eq!(selection.copied(|_| None).as_deref(), Some(text.as_str()));
}
