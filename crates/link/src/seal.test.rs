use dotori_secret::Secret;

use super::new_seal;
use super::open;
use super::seal;

#[test]
fn sealed_words_open_only_with_their_own_key_and_unchanged() {
    let key = new_seal().expect("a key");
    let other = new_seal().expect("another key");
    let sealed = seal(&key, "치과는 세 시예요".as_bytes()).expect("sealed");

    assert_eq!(
        open(&key, &sealed),
        Some("치과는 세 시예요".as_bytes().to_vec())
    );
    assert_eq!(open(&other, &sealed), None);
    let (cut, _) = sealed.split_at(sealed.len() - 4);
    assert_eq!(open(&key, cut), None);
    assert_eq!(open(&key, ""), None);
    assert_eq!(seal(&Secret::new(String::from("short")), b"words"), None);
}
