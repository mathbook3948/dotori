use std::io::Cursor;

use super::*;

fn served(format: Format, bytes: &[u8], asked: &[u32]) -> Vec<Answer> {
    let mut input = Vec::new();
    protocol::send_file(&mut input, format, bytes).expect("sent");
    for number in asked {
        protocol::ask_page(&mut input, *number).expect("asked");
    }
    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output).expect("served");
    let mut output = Cursor::new(output);
    let mut answers = Vec::new();
    while let Ok(answer) = protocol::read_answer(&mut output) {
        answers.push(answer);
    }
    answers
}

#[test]
fn a_pdf_answers_each_page_asked_for_without_its_marker() {
    let answers = served(
        Format::Pdf,
        include_bytes!("../fixtures/three.pdf"),
        &[2, 1],
    );
    assert_eq!(answers[0], Answer::Opened(3));
    let Answer::Page(second) = &answers[1] else {
        panic!("not a page: {answers:?}");
    };
    assert!(second.starts_with("# Part 2"), "{second}");
    assert!(!second.contains("<!-- page"), "{second}");
    let Answer::Page(first) = &answers[2] else {
        panic!("not a page: {answers:?}");
    };
    assert!(first.contains("Line 3 of page 1."), "{first}");
}

#[test]
fn a_scanned_pdf_answers_the_text_its_pictures_show() {
    let answers = served(
        Format::Pdf,
        include_bytes!("../fixtures/scanned.pdf"),
        &[1, 2],
    );
    assert_eq!(answers[0], Answer::Opened(2));
    let Answer::Page(first) = &answers[1] else {
        panic!("not a page: {answers:?}");
    };
    assert!(first.contains("도서관 이용 안내"), "{first}");
    assert!(first.contains("책은 한 번에 다섯 권까지"), "{first}");
    let Answer::Page(second) = &answers[2] else {
        panic!("not a page: {answers:?}");
    };
    assert!(second.contains("회의실 예약"), "{second}");
}

#[test]
fn a_docx_splits_into_the_pages_its_file_records() {
    let answers = served(
        Format::Docx,
        include_bytes!("../fixtures/pages.docx"),
        &[1, 2],
    );
    assert_eq!(answers[0], Answer::Opened(2));
    assert_eq!(
        answers[2],
        Answer::Page(String::from("The second page.\n\nAnother line."))
    );
    let Answer::Page(first) = &answers[1] else {
        panic!("not a page: {answers:?}");
    };
    assert!(first.starts_with("# Notice"), "{first}");
    assert!(first.contains("| Kim | May 1 |"), "{first}");
}

#[test]
fn an_hwp_and_an_hwpx_are_read_whole() {
    let answers = served(Format::Hwp, include_bytes!("../fixtures/hello.hwp"), &[1]);
    assert_eq!(answers[0], Answer::Opened(1));
    assert_eq!(
        answers[1],
        Answer::Page(String::from("안녕하세요.\n\n이것은 샘플입니다."))
    );
    let answers = served(
        Format::Hwpx,
        include_bytes!("../fixtures/sample.hwpx"),
        &[1],
    );
    assert_eq!(answers[0], Answer::Opened(1));
    let Answer::Page(page) = &answers[1] else {
        panic!("not a page: {answers:?}");
    };
    assert!(page.contains("우리는  이다."), "{page}");
    let unfilled_click_here_guide = "수학";
    assert!(!page.contains(unfilled_click_here_guide), "{page}");
}

#[test]
fn a_page_past_the_end_fails_and_the_next_still_answers() {
    let answers = served(
        Format::Docx,
        include_bytes!("../fixtures/plain.docx"),
        &[0, 2, 1],
    );
    assert_eq!(answers[0], Answer::Opened(1));
    assert!(matches!(answers[1], Answer::Failed(_)), "{answers:?}");
    assert!(matches!(answers[2], Answer::Failed(_)), "{answers:?}");
    assert_eq!(
        answers[3],
        Answer::Page(String::from("No page breaks here.\n\nSecond paragraph."))
    );
}

#[test]
fn a_file_that_is_not_its_format_fails_once() {
    let answers = served(Format::Docx, b"%PDF-1.4 not a zip", &[1]);
    assert_eq!(answers.len(), 1);
    assert!(matches!(answers[0], Answer::Failed(_)), "{answers:?}");
}

#[test]
fn markers_split_pages_and_text_before_the_first_marker_is_a_page() {
    assert_eq!(
        pages("<!-- page 1 -->\n\na\n\n<!-- page 2 -->\n\n\nb\n"),
        ["a", "b"]
    );
    assert_eq!(pages("\n\n<!-- page 1 -->\nonly"), ["only"]);
    assert_eq!(pages("lead\n<!-- page 2 -->\nnext"), ["lead", "next"]);
    assert_eq!(pages("<!-- page 1 -->\n<!-- page 2 -->\nx"), ["", "x"]);
    assert_eq!(pages(""), [""]);
    assert_eq!(
        pages("a \\<!-- page 3 --> b\n<!-- page x -->"),
        ["a \\<!-- page 3 --> b\n<!-- page x -->"]
    );
}
