use super::*;

/// Opens a sealed stream chunk by chunk, as the format says it is made, and gives what was sealed.
pub(in crate::backup) fn opened(
    key: &Secret<Key>,
    header: &[u8],
    sealed: &[u8],
) -> Option<Vec<u8>> {
    let (prefix, rest) = sealed.split_first_chunk::<PREFIX_BYTES>()?;
    let cipher = XChaCha20Poly1305::new(key.expose().into());
    let chunks: Vec<&[u8]> = rest.chunks(CHUNK + 16).collect();
    let mut all = Vec::new();
    for (count, chunk) in chunks.iter().enumerate() {
        let last = count + 1 == chunks.len();
        let nonce = nonce(prefix, u32::try_from(count).ok()?, last);
        all.extend(
            cipher
                .decrypt(
                    &nonce,
                    Payload {
                        msg: chunk,
                        aad: header,
                    },
                )
                .ok()?,
        );
    }
    (!chunks.is_empty()).then_some(all)
}

/// The key `password` makes with what `about` says of the lock.
pub(in crate::backup) fn key_of(password: &str, about: &serde_json::Value) -> Secret<Key> {
    let lock = &about["sealed"];
    let number = |name: &str| {
        lock[name]
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .expect("a number")
    };
    let salt = STANDARD
        .decode(lock["salt"].as_str().expect("a salt"))
        .expect("base64");
    key(
        &Secret::from(password),
        &salt,
        (number("memory_kib"), number("passes"), number("lanes")),
    )
    .expect("a key")
}

const HEADER: &[u8] = b"a header";

fn sealed(key: &Secret<Key>, bytes: &[u8], step: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut sealing = Sealing::new(key, HEADER.to_vec(), &mut out).expect("started");
    for part in bytes.chunks(step) {
        sealing.write_all(part).expect("written");
    }
    sealing.finish().expect("finished");
    out
}

fn patterned(length: usize) -> Vec<u8> {
    (0..length).map(|at| (at % 251) as u8).collect()
}

#[test]
fn what_was_sealed_opens_whole_whatever_its_length() {
    let key = Secret::new([7; KEY_BYTES]);
    for length in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK] {
        let bytes = patterned(length);
        let found = opened(&key, HEADER, &sealed(&key, &bytes, 10_000));
        assert!(found.as_deref() == Some(&bytes[..]), "{length} bytes");
    }
}

#[test]
fn a_changed_or_cut_or_moved_part_does_not_open() {
    let key = Secret::new([7; KEY_BYTES]);
    let whole = sealed(&key, &patterned(3 * CHUNK), CHUNK);
    let chunk = CHUNK + 16;
    assert!(opened(&key, HEADER, &whole).is_some());

    assert!(opened(&key, b"another header", &whole).is_none());

    let mut changed = whole.clone();
    changed[PREFIX_BYTES + 5] ^= 1;
    assert!(opened(&key, HEADER, &changed).is_none());

    assert!(opened(&key, HEADER, &whole[..PREFIX_BYTES + 2 * chunk]).is_none());

    let mut moved = whole.clone();
    moved[PREFIX_BYTES..PREFIX_BYTES + 2 * chunk].rotate_left(chunk);
    assert!(opened(&key, HEADER, &moved).is_none());

    assert!(opened(&Secret::new([8; KEY_BYTES]), HEADER, &whole).is_none());
}

#[test]
fn each_lock_has_a_key_of_its_own_that_only_its_password_makes() {
    let password = Secret::from("paper lantern");
    let (lock, key) = Lock::new(&password).expect("locked");
    let (_, other) = Lock::new(&password).expect("locked");
    assert!(key != other);
    let about = serde_json::json!({ "sealed": lock });
    assert!(key_of("paper lantern", &about) == key);
    assert!(key_of("paper lanterns", &about) != key);
}
