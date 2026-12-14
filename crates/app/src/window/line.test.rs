use gpui::px;

use super::*;

fn ten_wide(at: usize) -> Pixels {
    px(at as f32 * 10.)
}

fn end(text: &str, room: f32) -> Option<(&str, &str)> {
    kept(
        text,
        ten_wide(text.len()),
        px(room),
        px(10.),
        Elide::End,
        ten_wide,
    )
}

fn path(text: &str, room: f32) -> Option<(&str, &str)> {
    kept(
        text,
        ten_wide(text.len()),
        px(room),
        px(10.),
        Elide::Path,
        ten_wide,
    )
}

#[test]
fn a_line_that_fits_is_shown_whole() {
    assert_eq!(end("hello", 50.), None);
    assert_eq!(end("hello", 80.), None);
    assert_eq!(path("a/b.txt", 70.), None);
}

#[test]
fn a_line_asks_for_whole_device_pixels_so_rounding_never_narrows_it() {
    assert_eq!(whole_pixels(px(33.12), 1.), px(34.));
    assert_eq!(whole_pixels(px(33.), 1.), px(33.));
    assert_eq!(whole_pixels(px(33.12), 2.), px(33.5));
    let at_150 = whole_pixels(px(33.12), 1.5);
    assert!(at_150 >= px(33.12));
    assert_eq!((f32::from(at_150) * 1.5).fract(), 0.);
}

#[test]
fn a_wider_line_keeps_what_fits_beside_the_ellipsis() {
    assert_eq!(end("abcdefghij", 60.), Some(("abcde", "")));
}

#[test]
fn the_cut_never_falls_inside_a_character() {
    let byte_wide = |at: usize| px(at as f32);
    for text in ["메일, 일정", "C:\\사용자\\문서\\보고서.pdf"] {
        for cut in [Elide::End, Elide::Path] {
            for room in 1..text.len() {
                let (head, tail) = kept(
                    text,
                    px(text.len() as f32),
                    px(room as f32),
                    px(0.),
                    cut,
                    byte_wide,
                )
                .expect("narrower than the line");
                assert!(text.starts_with(head));
                assert!(text.ends_with(tail));
                assert!(head.len() + tail.len() <= room);
            }
        }
    }
}

#[test]
fn spaces_beside_the_ellipsis_are_dropped() {
    assert_eq!(end("ab   cdefgh", 60.), Some(("ab", "")));
}

#[test]
fn a_room_narrower_than_the_ellipsis_keeps_nothing() {
    assert_eq!(end("abc", 5.), Some(("", "")));
    assert_eq!(path("a/bc", 5.), Some(("", "")));
}

#[test]
fn a_path_keeps_its_file_name_and_cuts_in_the_middle() {
    let chrome = "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe";
    let (head, tail) = path(chrome, 310.).expect("too wide");
    assert_eq!((head, tail), ("C:\\Program File", "tion\\chrome.exe"));
    let (head, tail) = path(chrome, 160.).expect("too wide");
    assert_eq!((head, tail), ("C:\\Pr", "chrome.exe"));
}

#[test]
fn a_path_whose_name_does_not_fit_keeps_the_end_of_its_name() {
    let (head, tail) = path("/usr/bin/google-chrome-stable", 70.).expect("too wide");
    assert_eq!((head, tail), ("", "stable"));
}

#[test]
fn a_folder_path_keeps_its_last_folder() {
    let (head, tail) = path("/home/someone/Applications/", 140.).expect("too wide");
    assert_eq!((head, tail), ("", "Applications/"));
}
