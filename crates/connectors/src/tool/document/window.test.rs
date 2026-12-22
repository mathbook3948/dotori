use super::*;
use crate::tool::document::LINE;
use crate::tool::document::SHOWN;
use crate::tool::document::fake::Fake;
use crate::tool::document::fake::input;

#[test]
fn each_page_starts_with_its_marker_and_the_end_is_named() {
    let mut fake = Fake::new(&["one\ntwo", "three"]);
    assert_eq!(
        window(&mut fake, "a.pdf", &input(None, None, None)).expect("read"),
        "--- 1쪽 ---\none\ntwo\n--- 2쪽 ---\nthree\n(the end; 2 pages in all)\n"
    );
}

#[test]
fn only_the_pages_the_window_needs_are_asked_for() {
    let mut fake = Fake::new(&["a\nb", "c\nd", "e", "f"]);
    assert_eq!(
        window(&mut fake, "a.pdf", &input(Some(2), None, Some(2))).expect("read"),
        "--- 2쪽 ---\nc\nd\n(4 pages in all; read on with page 3)\n"
    );
    assert_eq!(fake.asked, [2, 3]);
}

#[test]
fn lines_count_from_the_page_asked_for_and_run_into_the_next() {
    let mut fake = Fake::new(&["a", "b\nc", "d\ne"]);
    assert_eq!(
        window(&mut fake, "a.pdf", &input(Some(2), Some(2), Some(2))).expect("read"),
        "--- 2쪽 2줄부터 ---\nc\n--- 3쪽 ---\nd\n(3 pages in all; read on with page 3, offset 2)\n"
    );
    assert_eq!(fake.asked, [2, 3]);
}

#[test]
fn a_document_of_empty_pages_says_it_has_no_text() {
    let mut fake = Fake::new(&["", "", ""]);
    let read = window(&mut fake, "scan.pdf", &input(None, None, None)).expect("read");
    assert!(
        read.starts_with("scan.pdf has no text in its 3 pages"),
        "{read}"
    );
    let mut fake = Fake::new(&[]);
    let read = window(&mut fake, "none.pdf", &input(None, None, None)).expect("read");
    assert!(read.contains("no pages"), "{read}");
}

#[test]
fn reading_past_the_last_line_says_so() {
    let mut fake = Fake::new(&["a", "b"]);
    let read = window(&mut fake, "a.pdf", &input(None, Some(9), None)).expect("read");
    assert!(read.contains("no text from line 9 of page 1"), "{read}");
}

#[test]
fn a_page_past_the_end_is_refused() {
    let mut fake = Fake::new(&["a"]);
    let error = window(&mut fake, "a.pdf", &input(Some(3), None, None)).expect_err("refused");
    assert!(error.contains("there is no page 3"), "{error}");
}

#[test]
fn a_page_that_fails_after_some_text_keeps_what_was_read() {
    let mut fake = Fake::new(&["a", "b", "c"]);
    fake.failing = Some(2);
    let read = window(&mut fake, "a.pdf", &input(None, None, None)).expect("read");
    assert_eq!(
        read,
        "--- 1쪽 ---\na\n(reading stopped at page 2: damaged; 3 pages in all)\n"
    );
    let mut fake = Fake::new(&["a"]);
    fake.failing = Some(1);
    assert!(window(&mut fake, "a.pdf", &input(None, None, None)).is_err());
}

#[test]
fn a_page_left_to_a_later_read_is_where_to_read_on() {
    let mut fake = Fake::new(&["a", "b\nc", "d"]);
    fake.left = Some(3);
    assert_eq!(
        window(&mut fake, "a.pdf", &input(None, None, None)).expect("read"),
        "--- 1쪽 ---\na\n--- 2쪽 ---\nb\nc\n(3 pages in all; read on with page 3)\n"
    );
    assert_eq!(
        window(&mut fake, "a.pdf", &input(None, Some(6), None)).expect("read"),
        "(3 pages in all; read on with page 3, offset 3)\n"
    );
    let mut blank = Fake::new(&["", "", "text"]);
    blank.left = Some(3);
    let read = window(&mut blank, "a.pdf", &input(None, None, None)).expect("read");
    assert!(read.ends_with("read on with page 3)\n"), "{read}");
}

#[test]
fn a_long_line_is_split_rather_than_cut() {
    let long = "가".repeat(LINE * 2 + 5);
    let parts: Vec<&str> = lines(&long).collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts.concat(), long);
    assert_eq!(lines("a\n\nb").collect::<Vec<_>>(), ["a", "", "b"]);
}

#[test]
fn the_output_stops_short_of_its_size_and_says_where_to_go_on() {
    let line = "x".repeat(LINE);
    let page = vec![line.as_str(); 100].join("\n");
    let mut fake = Fake::new(&[&page]);
    let read = window(&mut fake, "a.pdf", &input(None, None, None)).expect("read");
    assert!(read.len() <= SHOWN + 200, "{}", read.len());
    assert!(
        read.ends_with("(1 page in all; read on with page 1, offset 66)\n"),
        "{}",
        &read[read.len() - 80..]
    );
}
