use super::*;

#[test]
fn output_cut_inside_a_character_still_reads_as_utf8() {
    let text = "도토리가 읽은 출력";
    let cut = &text.as_bytes()[1..];

    assert_eq!(console_text(cut, true), "토리가 읽은 출력");
}

#[test]
fn output_that_ends_inside_a_character_keeps_what_came_before() {
    let text = "도토리";
    let unfinished = &text.as_bytes()[..text.len() - 1];

    assert_eq!(console_text(unfinished, false), "도토\u{FFFD}");
}

#[test]
fn long_output_keeps_its_end_on_a_character_boundary() {
    let long = format!("{}끝", "가".repeat(OUTPUT));
    let shown = tail(&long);
    assert!(shown.ends_with('끝'));
    assert!(shown.len() <= OUTPUT + 40);
}
