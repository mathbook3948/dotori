use super::*;

#[test]
fn text_on_one_line_needs_no_mark() {
    assert_eq!(
        first_line_end(&[[0., 0., 30., 24.], [34., 0., 20., 24.]]),
        None
    );
    assert_eq!(first_line_end(&[]), None);
}

#[test]
fn the_mark_follows_the_last_word_of_the_first_line() {
    let words = [[0., 0., 30., 24.], [34., 0., 50., 24.], [0., 24., 40., 24.]];
    assert_eq!(first_line_end(&words), Some((84., 0.)));
}
