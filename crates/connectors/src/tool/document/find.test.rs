use super::*;
use crate::tool::document::fake::Fake;
use crate::tool::document::fake::finding;

fn search(fake: &mut Fake, input: &DocumentInput) -> Result<String, String> {
    find(
        fake,
        "a.pdf",
        input.find.as_deref().expect("a pattern"),
        input,
    )
}

#[test]
fn each_match_is_named_by_its_page_and_line() {
    let mut fake = Fake::new(&["intro\n마감은 5월", "none here", "a\n마감 연장"]);
    assert_eq!(
        search(&mut fake, &finding("마감")).expect("found"),
        "1쪽 2줄: 마감은 5월\n--\n3쪽 2줄: 마감 연장\n(2 matches in 3 pages)\n"
    );
}

#[test]
fn context_lines_come_around_a_match_without_repeating() {
    let mut fake = Fake::new(&["a\nb\nhit\nc\nhit\nd\ne"]);
    let mut input = finding("hit");
    input.context = Some(1);
    assert_eq!(
        search(&mut fake, &input).expect("found"),
        "1쪽 2줄- b\n1쪽 3줄: hit\n1쪽 4줄- c\n1쪽 5줄: hit\n1쪽 6줄- d\n(2 matches in 1 page)\n"
    );
}

#[test]
fn a_pattern_is_a_regular_expression_unless_it_is_literal() {
    let mut fake = Fake::new(&["cost 3.5\ncost 345\nCOST 9"]);
    let read = search(&mut fake, &finding("cost 3.5")).expect("found");
    assert!(read.contains("1쪽 2줄: cost 345"), "{read}");
    let mut literal = finding("cost 3.5");
    literal.literal = true;
    let read = search(&mut fake, &literal).expect("found");
    assert!(!read.contains("345"), "{read}");
    let mut any_case = finding("^cost");
    any_case.ignore_case = true;
    let read = search(&mut fake, &any_case).expect("found");
    assert!(read.contains("1쪽 3줄: COST 9"), "{read}");
    assert!(search(&mut fake, &finding("(")).is_err());
    assert!(search(&mut fake, &finding("")).is_err());
}

#[test]
fn past_the_limit_it_says_where_to_find_on() {
    let mut fake = Fake::new(&["x\nx", "x\nx"]);
    let mut input = finding("x");
    input.limit = Some(3);
    assert_eq!(
        search(&mut fake, &input).expect("found"),
        "1쪽 1줄: x\n1쪽 2줄: x\n--\n2쪽 1줄: x\n(the first 3 matches; find on with page 2, offset 2)\n"
    );
    input.page = Some(2);
    input.offset = Some(2);
    assert_eq!(
        search(&mut fake, &input).expect("found"),
        "2쪽 2줄: x\n(1 match in 2 pages)\n"
    );
}

#[test]
fn no_match_says_so_and_a_failed_page_keeps_what_was_found() {
    let mut fake = Fake::new(&["a", "b"]);
    let read = search(&mut fake, &finding("zzz")).expect("searched");
    assert_eq!(read, "no line of a.pdf matches `zzz`; it has 2 pages");
    let mut fake = Fake::new(&["hit", "b", "hit"]);
    fake.failing = Some(2);
    let read = search(&mut fake, &finding("hit")).expect("found");
    assert_eq!(
        read,
        "1쪽 1줄: hit\n(searching stopped at page 2: damaged; 1 match before it)\n"
    );
    let mut fake = Fake::new(&["a"]);
    fake.failing = Some(1);
    assert!(search(&mut fake, &finding("a")).is_err());
}

#[test]
fn a_page_left_to_a_later_read_is_where_to_find_on() {
    let mut fake = Fake::new(&["hit", "b", "hit"]);
    fake.left = Some(3);
    assert_eq!(
        search(&mut fake, &finding("hit")).expect("found"),
        "1쪽 1줄: hit\n(1 match before page 3 of 3; find on with page 3)\n"
    );
    assert_eq!(
        search(&mut fake, &finding("zzz")).expect("searched"),
        "(0 matches before page 3 of 3; find on with page 3)\n"
    );
}
