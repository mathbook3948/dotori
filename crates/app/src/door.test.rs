use super::*;

#[test]
fn a_door_never_shows_its_token_in_debug_output() {
    let door = Door {
        port: 4242,
        token: Secret::from("0123456789abcdef0123456789abcdef"),
    };

    let shown = format!("{door:?}");

    assert!(shown.contains("4242"));
    assert!(!shown.contains("0123456789abcdef"));
}

#[test]
fn tokens_are_long_and_differ() {
    let first = token().expect("random");
    let second = token().expect("random");

    assert_eq!(first.expose().len(), 32);
    assert_ne!(first, second);
}
