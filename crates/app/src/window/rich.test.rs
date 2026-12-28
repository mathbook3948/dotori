use super::*;

#[test]
fn a_table_copies_as_rows_of_tab_separated_cells() {
    let (theme, _) = crate::window::theme::named("acorn").expect("the default theme");
    let selection = crate::window::select::Selection::default();
    selection.begin(theme.selection.into());
    let pen = selection.pen(0);
    let _ = rich(
        "| | 월 **$100** | 비고 |\n|---|--:|---|\n| 기본 할인 | | 없음 |",
        &theme,
        &pen,
    );
    selection.press_all(0);

    assert_eq!(
        selection.copied(|_| None).as_deref(),
        Some("\t월 $100\t비고\n기본 할인\t\t없음"),
        "an empty cell keeps its place, so each row pastes into the same columns"
    );
}

#[test]
fn a_wide_table_of_short_rows_draws_only_the_cells_written() {
    let (theme, _) = crate::window::theme::named("acorn").expect("the default theme");
    let selection = crate::window::select::Selection::default();
    selection.begin(theme.selection.into());
    let pen = selection.pen(0);
    let text = format!(
        "|{}|\n|{}|\n{}",
        vec!["a"; 1500].join("|"),
        vec!["-"; 1500].join("|"),
        vec!["|x"; 1000].join("\n")
    );
    let _ = rich(&text, &theme, &pen);

    assert_eq!(
        selection.pieces(0),
        1500 + 1000,
        "a short row is not filled out cell by cell to the header's width"
    );
}

#[test]
fn italic_and_strikethrough_copy_without_marks_and_keep_particles_joined() {
    let (theme, _) = crate::window::theme::named("acorn").expect("the default theme");
    let selection = crate::window::select::Selection::default();
    selection.begin(theme.selection.into());
    let pen = selection.pen(0);
    let _ = rich(
        "1. *퍼블로그*: *12/28(월) 16:00 마감*이고 ~~포기~~ 없음",
        &theme,
        &pen,
    );
    selection.press_all(0);

    assert_eq!(
        selection.copied(|_| None).as_deref(),
        Some("퍼블로그: 12/28(월) 16:00 마감이고 포기 없음")
    );
}

#[test]
fn one_paragraph_heading_or_item_is_one_line_and_anything_more_is_not() {
    for one in ["네, 했어요.", "# 제목", "- 우유", "`main`은 그대로예요.\n"] {
        assert!(is_one_line(one), "{one:?}");
    }
    for more in [
        "첫 줄\n둘째 줄",
        "- 우유\n- 달걀",
        "| 구분 | 값 |\n|---|---|\n| 어른 | 1 |",
        "```\ncargo test\n```",
    ] {
        assert!(!is_one_line(more), "{more:?}");
    }
}
