use gpui::px;

use super::*;

fn ten_wide(x: Pixels) -> usize {
    (f32::from(x) / 10.) as usize
}

#[test]
fn a_line_that_fits_is_shown_whole() {
    assert_eq!(kept("hello", px(50.), px(50.), px(10.), ten_wide), None);
    assert_eq!(kept("hello", px(50.), px(80.), px(10.), ten_wide), None);
}

#[test]
fn a_line_the_layout_rounded_down_by_under_a_pixel_is_shown_whole() {
    assert_eq!(kept("사이트", px(33.12), px(33.), px(10.), ten_wide), None);
    assert_eq!(kept("hello", px(51.), px(50.), px(10.), ten_wide), None);
    assert_eq!(
        kept("hello", px(51.5), px(50.), px(10.), ten_wide),
        Some("hell")
    );
}

#[test]
fn a_wider_line_keeps_what_fits_beside_the_ellipsis() {
    assert_eq!(
        kept("abcdefghij", px(100.), px(60.), px(10.), ten_wide),
        Some("abcde")
    );
}

#[test]
fn the_cut_never_falls_inside_a_character() {
    let text = "메일, 일정";
    let byte_wide = |x: Pixels| f32::from(x) as usize;
    for room in 1..text.len() - 1 {
        let kept = kept(
            text,
            px(text.len() as f32),
            px(room as f32),
            px(0.),
            byte_wide,
        )
        .expect("narrower than the line");
        assert!(text.starts_with(kept));
    }
}

#[test]
fn spaces_before_the_ellipsis_are_dropped() {
    assert_eq!(
        kept("ab   cdefgh", px(110.), px(60.), px(10.), ten_wide),
        Some("ab")
    );
}

#[test]
fn a_room_narrower_than_the_ellipsis_keeps_nothing() {
    assert_eq!(kept("abc", px(30.), px(5.), px(10.), ten_wide), Some(""));
}
