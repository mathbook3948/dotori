use super::*;

#[test]
fn a_wide_main_screen_zooms_the_windows() {
    assert_eq!(of_screen(Some(1920.)), WIDE_ZOOM);
    assert_eq!(of_screen(Some(WIDE_SCREEN)), WIDE_ZOOM);
    assert_eq!(of_screen(Some(2560.)), WIDE_ZOOM);
}

#[test]
fn a_screen_that_is_not_wide_keeps_the_points() {
    assert_eq!(of_screen(Some(1536.)), 1.);
    assert_eq!(of_screen(Some(1440.)), 1.);
    assert_eq!(of_screen(None), 1.);
}
