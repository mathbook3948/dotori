use super::*;

#[test]
fn saying_the_same_link_again_wakes_nobody() {
    let (link, mut seen) = watch::channel(Link::Starting);
    seen.borrow_and_update();
    say(&link, Link::Starting);
    assert!(!seen.has_changed().expect("open"));
    say(&link, Link::Up);
    assert!(seen.has_changed().expect("open"));
}
