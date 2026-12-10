use super::*;

fn client(id: Xid, title: &str, rect: (i32, i32, i32, i32)) -> Client {
    Client {
        id,
        title: title.to_owned(),
        rect,
    }
}

#[test]
fn the_one_window_of_the_app_with_the_title_is_chosen() {
    let found = vec![
        client(1, "Settings", (0, 0, 400, 300)),
        client(2, "Inbox", (10, 10, 800, 600)),
    ];
    assert_eq!(choose(found, "Inbox", None), Ok(2));
}

#[test]
fn windows_with_the_same_title_are_told_apart_by_where_they_are() {
    let found = vec![
        client(1, "Untitled", (0, 0, 400, 300)),
        client(2, "Untitled", (500, 40, 800, 600)),
    ];
    assert_eq!(choose(found, "Untitled", Some((502, 41, 800, 600))), Ok(2));
}

#[test]
fn a_window_that_cannot_be_told_apart_is_never_captured() {
    let same = vec![
        client(1, "Untitled", (0, 0, 400, 300)),
        client(2, "Untitled", (0, 0, 400, 300)),
    ];
    assert!(choose(same.clone(), "Untitled", Some((0, 0, 400, 300))).is_err());
    assert!(choose(same, "Untitled", None).is_err());
    let other_title = vec![client(1, "Inbox", (0, 0, 400, 300))];
    assert!(choose(other_title, "Settings", Some((0, 0, 400, 300))).is_err());
}
