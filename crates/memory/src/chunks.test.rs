use super::*;

fn chars(text: &str) -> usize {
    text.chars().count()
}

#[test]
fn a_text_that_fits_is_one_piece_as_it_is() {
    let text = "주인: 내일 아침 7시에 깨워 줘.\n고마워.";

    assert_eq!(pieces(text, 100, 10, &chars), [text]);
}

#[test]
fn a_long_text_is_cut_at_sentence_and_line_ends_within_the_budget() {
    let text = "첫 문장이에요. 둘째 문장이에요!\n셋째 줄이에요\n넷째 문장인가요? 다섯째요.";

    let cut = pieces(text, 20, 5, &chars);

    assert!(cut.len() > 1, "{cut:?}");
    assert!(cut.iter().all(|piece| chars(piece) <= 20), "{cut:?}");
    for sentence in [
        "첫 문장이에요.",
        "둘째 문장이에요!",
        "셋째 줄이에요",
        "넷째 문장인가요?",
        "다섯째요.",
    ] {
        assert!(
            cut.iter().any(|piece| piece.contains(sentence)),
            "{sentence} in {cut:?}"
        );
    }
}

#[test]
fn each_piece_after_the_first_starts_with_the_end_of_the_one_before() {
    let sentence = |n: usize| format!("문장{n:02}.");
    let text: Vec<String> = (0..40).map(sentence).collect();
    let text = text.join(" ");

    let cut = pieces(&text, 60, 15, &chars);

    for pair in cut.windows(2) {
        let before: Vec<&str> = pair[0].lines().collect();
        let after: Vec<&str> = pair[1].lines().collect();
        let shared = (1..before.len().min(after.len()))
            .rev()
            .find(|n| before[before.len() - n..] == after[..*n]);
        assert!(shared.is_some(), "{pair:?}");
    }
    assert!(cut.last().expect("a piece").ends_with(&sentence(39)));
}

#[test]
fn the_overlap_stays_within_its_tokens() {
    let text: Vec<String> = (0..10).map(|n| format!("{n}{}", "가".repeat(29))).collect();
    let text = text.join("\n");

    let cut = pieces(&text, 70, 32, &chars);

    for pair in cut.windows(2) {
        let shared = pair[1]
            .lines()
            .take_while(|line| pair[0].lines().any(|kept| kept == *line));
        assert!(
            shared.map(|line| chars(line) + 1).sum::<usize>() <= 32,
            "{pair:?}"
        );
    }
}

#[test]
fn a_sentence_longer_than_the_budget_is_cut_into_halves_that_fit() {
    let text = "아".repeat(100);

    let cut = pieces(&text, 30, 0, &chars);

    assert!(cut.iter().all(|piece| chars(piece) <= 30), "{cut:?}");
    assert_eq!(cut.concat().replace('\n', ""), text);
}

#[test]
fn blank_lines_do_not_become_pieces() {
    let text = format!("{}\n\n\n{}", "하".repeat(15), "나".repeat(15));

    let cut = pieces(&text, 20, 5, &chars);

    assert_eq!(cut, ["하".repeat(15), "나".repeat(15)]);
}
