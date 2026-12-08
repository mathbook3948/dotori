use std::path::PathBuf;

use super::*;

#[test]
fn a_thing_without_a_picture_shows_its_first_letter() {
    assert_eq!(
        Mark::picture_or_letter(None, "microsoft"),
        Mark::Letter(String::from("M"))
    );
    assert_eq!(
        Mark::picture_or_letter(None, "쿠팡"),
        Mark::Letter(String::from("쿠"))
    );
    assert_eq!(
        Mark::picture_or_letter(None, "e\u{301}cole"),
        Mark::Letter(String::from("E\u{301}"))
    );
    assert_eq!(
        Mark::picture_or_letter(None, ""),
        Mark::Letter(String::from("?"))
    );
}

#[test]
fn a_thing_with_a_picture_shows_it() {
    let path = PathBuf::from("/cache/sites/crates.io.png");
    assert_eq!(
        Mark::picture_or_letter(Some(path.clone()), "crates.io"),
        Mark::Picture(path)
    );
}
