use super::*;

#[test]
fn the_hash_names_the_parsers_and_the_bytes() {
    assert_ne!(hash(b"a"), hash(b"b"));
    assert_eq!(hash(b"a"), hash(b"a"));
    assert_eq!(hash(b"a").len(), 64);
}
