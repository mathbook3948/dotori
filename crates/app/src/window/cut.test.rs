use super::*;

#[test]
fn text_on_one_line_needs_no_mark() {
    assert_eq!(
        first_line(&[[0., 0., 30., 24.], [34., 0., 20., 24.]], 24.),
        None
    );
    assert_eq!(first_line(&[], 24.), None);
}

#[test]
fn the_mark_follows_the_rightmost_word_of_the_first_line() {
    let words = [[0., 0., 30., 24.], [34., 0., 50., 24.], [0., 24., 40., 24.]];
    assert_eq!(first_line(&words, 24.), Some((1, 0.)));
}

#[test]
fn a_word_too_long_for_the_line_goes_on_inside_itself() {
    assert_eq!(first_line(&[[0., 0., 300., 48.]], 24.), Some((0, 0.)));
    assert_eq!(
        first_line(&[[0., 0., 40., 24.], [44., 0., 256., 48.]], 24.),
        Some((1, 0.))
    );
}
