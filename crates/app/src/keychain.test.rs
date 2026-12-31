//! A keychain in memory in place of the one of the PC the tests run on, which counts how often
//! each item is asked for.

use super::*;

#[derive(Default)]
struct Item {
    key: Key,
    asked: usize,
    refused: bool,
}

static ITEMS: Mutex<BTreeMap<String, Item>> = Mutex::new(BTreeMap::new());

pub(super) fn read(account: &str) -> Found {
    match locked(&ITEMS).get_mut(account) {
        Some(item) => {
            item.asked += 1;
            if item.refused {
                Found::Unreadable(String::from("the owner said no"))
            } else {
                Found::Key(item.key)
            }
        }
        None => Found::Gone,
    }
}

pub(super) fn write(account: &str, key: &Key) -> bool {
    let item = Item {
        key: *key,
        ..Item::default()
    };
    locked(&ITEMS).insert(account.to_owned(), item);
    true
}

pub(super) fn forget(account: &str) {
    locked(&ITEMS).remove(account);
}

/// Drops what this process holds of `accounts`, as when a new dotori starts, and counts their
/// asks from zero.
pub(crate) fn start_again(accounts: &[&str]) {
    for account in accounts {
        locked(&HELD).remove(*account);
        if let Some(item) = locked(&ITEMS).get_mut(*account) {
            item.asked = 0;
        }
    }
}

/// How often the keychain was asked for `account` since [`start_again`].
pub(crate) fn asked(account: &str) -> usize {
    locked(&ITEMS).get(account).map_or(0, |item| item.asked)
}

/// The owner says no whenever `account` is asked for.
pub(crate) fn refuse(account: &str) {
    if let Some(item) = locked(&ITEMS).get_mut(account) {
        item.refused = true;
    }
}

#[test]
fn a_key_handed_over_is_not_asked_for_again() {
    let account = format!("test {}", new_id().expect("an id"));
    let key = new_key().expect("a key");
    assert!(write_keychain(&account, &key));
    let handed = serde_json::to_string(&to_hand()).expect("written");
    start_again(&[&account]);

    hold(serde_json::from_str(&handed).expect("read"));

    assert!(matches!(read_keychain(&account), Found::Key(found) if found == key));
    assert_eq!(asked(&account), 0);
}

#[test]
fn an_item_is_asked_for_once_however_often_it_is_read() {
    let account = format!("test {}", new_id().expect("an id"));
    assert!(write_keychain(&account, &new_key().expect("a key")));
    start_again(&[&account]);

    for _ in 0..3 {
        assert!(matches!(read_keychain(&account), Found::Key(_)));
    }

    assert_eq!(asked(&account), 1);
}
