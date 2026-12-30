use super::*;

fn filler(word: &str, count: usize) -> String {
    (0..count)
        .map(|n| format!("{word} 이야기 {n}번이에요."))
        .collect::<Vec<_>>()
        .join("\n")
}

fn terms(query: &str) -> Vec<String> {
    Analyzer::Plain.terms(query)
}

#[test]
fn a_short_text_is_shown_whole_on_one_line() {
    assert_eq!(
        shown("하나\n둘", &terms("둘"), &Analyzer::Plain, None),
        "하나 둘"
    );
}

#[test]
fn a_long_text_that_holds_no_term_is_shown_from_its_start() {
    let text = filler("날씨", 100);

    let seen = shown(&text, &terms("수영장"), &Analyzer::Plain, None);

    assert!(seen.starts_with("날씨 이야기 0번이에요."), "{seen}");
    assert!(seen.ends_with('…'), "{seen}");
}

#[test]
fn the_end_of_a_text_is_not_marked_as_cut() {
    let text = format!("{}\n수영장은 쉬어요.", filler("날씨", 100));

    let seen = shown(&text, &terms("수영장"), &Analyzer::Plain, None);

    assert!(seen.starts_with("… "), "{seen}");
    assert!(seen.ends_with("수영장은 쉬어요."), "{seen}");
}

#[test]
fn a_term_few_parts_hold_counts_more_than_one_all_of_them_hold() {
    let text = format!(
        "{}\n수영장은 쉬어요.\n{}",
        filler("날씨", 60),
        filler("날씨", 60)
    );

    let seen = shown(&text, &terms("날씨 수영장"), &Analyzer::Plain, None);

    assert!(seen.contains("수영장은 쉬어요."), "{seen}");
}

#[test]
fn the_piece_closest_in_meaning_is_shown_when_no_word_matches() {
    let near = "물놀이하는 곳은 화요일에 닫아요.";
    let text = format!("{}\n{near}\n{}", filler("날씨", 60), filler("날씨", 60));

    let seen = shown(&text, &terms("수영장"), &Analyzer::Plain, Some(near));

    assert_eq!(seen, format!("… {near}…"));
}

#[test]
fn words_and_meaning_that_point_apart_are_both_shown_in_the_order_of_the_text() {
    let near = "물놀이하는 곳은 화요일에 닫아요.";
    let text = format!(
        "{}\n{near}\n{}\n수영장은 넓어요.\n{}",
        filler("날씨", 60),
        filler("점심", 60),
        filler("저녁", 60)
    );

    let seen = shown(&text, &terms("수영장"), &Analyzer::Plain, Some(near));

    let first = seen.find(near).expect("the near piece");
    let second = seen.find("수영장은 넓어요.").expect("the worded part");
    assert!(first < second, "{seen}");
    assert!(seen[first..second].contains(" … "), "{seen}");
    assert!(seen.chars().count() < 2 * SHOWN + 10, "{seen}");
}

#[test]
fn a_piece_that_holds_the_words_too_is_shown_alone() {
    let near = "수영장은 화요일에 닫아요.";
    let text = format!("{}\n{near}\n{}", filler("날씨", 60), filler("날씨", 60));

    let seen = shown(&text, &terms("수영장"), &Analyzer::Plain, Some(near));

    assert_eq!(seen, format!("… {near}…"));
}

#[test]
fn a_part_that_starts_with_a_repeated_line_is_found_where_it_is() {
    let text = format!("{}\n수영장은 쉬어요.", "같은 말이에요.\n".repeat(100));

    let seen = shown(&text, &terms("수영장"), &Analyzer::Plain, None);

    assert!(seen.starts_with("… 같은 말이에요."), "{seen}");
    assert!(seen.ends_with("수영장은 쉬어요."), "{seen}");
    assert!(seen.chars().count() <= SHOWN + 2, "{seen}");
}
