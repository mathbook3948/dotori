use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::*;
use crate::seal::new_seal;

fn preview() -> Preview {
    Preview {
        tag: String::from("reply"),
        title: String::from("도토리"),
        body: String::from("내일 9시에 회의가 있어요"),
    }
}

#[test]
fn a_sealed_preview_opens_with_its_seal() {
    let key = new_seal().expect("seal");
    let sealed = seal(&key, &preview()).expect("sealed");
    assert_eq!(open(&key, &sealed), Some(preview()));
}

#[test]
fn a_sealed_preview_shows_none_of_its_words() {
    let key = new_seal().expect("seal");
    let sealed = seal(&key, &preview()).expect("sealed");
    let bytes = STANDARD.decode(&sealed).expect("base64");
    let shown = String::from_utf8_lossy(&bytes);
    assert!(!shown.contains("reply"));
    assert!(!shown.contains("회의"));
}

#[test]
fn each_seal_draws_a_new_nonce() {
    let key = new_seal().expect("seal");
    assert_ne!(seal(&key, &preview()), seal(&key, &preview()));
}

#[test]
fn another_seal_or_a_changed_byte_opens_nothing() {
    let key = new_seal().expect("seal");
    let sealed = seal(&key, &preview()).expect("sealed");
    assert_eq!(open(&new_seal().expect("seal"), &sealed), None);
    let mut bytes = STANDARD.decode(&sealed).expect("base64");
    if let Some(last) = bytes.last_mut() {
        *last ^= 1;
    }
    assert_eq!(open(&key, &STANDARD.encode(bytes)), None);
    assert_eq!(open(&key, "AAAA"), None);
}

#[test]
fn a_seal_that_is_not_a_key_seals_nothing() {
    assert_eq!(seal(&Secret::from("짧아요"), &preview()), None);
    assert_eq!(seal(&Secret::from("AAAA"), &preview()), None);
}

#[test]
fn a_seat_reads_as_the_phone_sends_it() {
    let line = r#"{"address":"ExponentPushToken[x]","seal":"c2VhbA==","pusher":"apple"}"#;
    let seat: Seat = serde_json::from_str(line).expect("seat");
    assert_eq!(seat.address.expose(), "ExponentPushToken[x]");
    assert_eq!(seat.pusher, Pusher::Apple);
}

/// A preview sealed by another ChaCha20-Poly1305 implementation, with the key 0 to 31 and the
/// nonce 100 to 111. The phone's own opening code checks the same one.
pub(crate) const ELSEWHERE_SEAL: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
pub(crate) const ELSEWHERE_SEALED: &str = "ZGVmZ2hpamtsbW5vTzPPq/+HTHCJu2UTi6v0sQSv5lj6ctGPLbByX3ySJ1Vmm57CzVUuCr3V6AZqFwRVePu28ZT32n7OnwYMiFrMafj8tURzK+iEffKAIUD9bnc9bhxqhgqHHqv3vilWDq8=";

#[test]
fn a_preview_sealed_elsewhere_opens_here() {
    assert_eq!(
        open(&Secret::from(ELSEWHERE_SEAL), ELSEWHERE_SEALED),
        Some(preview())
    );
}
