use super::*;

fn cut(text: &str, name: &str) -> String {
    let mentions: Vec<_> = text
        .match_indices(name)
        .map(|(at, found)| at..at + found.len())
        .collect();
    without(text, &mentions)
}

#[test]
fn a_mention_goes_with_the_spaces_beside_it() {
    assert_eq!(cut("@bot 내일 일정", "@bot"), "내일 일정");
    assert_eq!(cut("내일  @bot \t일정", "@bot"), "내일 일정");
    assert_eq!(cut("내일 일정 @bot", "@bot"), "내일 일정");
    assert_eq!(cut("@bot@bot 일정 @bot", "@bot"), "일정");
    assert_eq!(cut("@bot", "@bot"), "");
    assert_eq!(cut("그냥 말", "@bot"), "그냥 말");
}

#[test]
fn the_lines_and_indents_the_owner_wrote_stay() {
    let code = "@bot 이 코드 봐 줘\n```py\nfor x in y:\n    print(x)\n```";

    assert_eq!(
        cut(code, "@bot"),
        "이 코드 봐 줘\n```py\nfor x in y:\n    print(x)\n```"
    );
    assert_eq!(
        cut("첫 줄\n@bot\n  - 둘째  줄", "@bot"),
        "첫 줄\n\n  - 둘째  줄"
    );
    assert_eq!(cut("첫 줄 @bot\n둘째 줄", "@bot"), "첫 줄\n둘째 줄");
}
