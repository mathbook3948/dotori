//! Words sealed with a key only the owner's devices hold: a notification on its way to a phone,
//! and the conversation a phone keeps to draw before a PC answers.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::KeyInit;
use chacha20poly1305::Nonce;
use chacha20poly1305::aead::Aead;
use chacha20poly1305::aead::Payload;
use dotori_secret::Secret;

/// The length of the key words are sealed with.
pub const SEAL: usize = 32;
const NONCE: usize = 12;

/// A new key for sealing, in base64.
pub fn new_seal() -> Result<Secret<String>, String> {
    let mut seal = [0_u8; SEAL];
    getrandom::fill(&mut seal).map_err(|error| format!("no random source: {error}"))?;
    Ok(Secret::new(STANDARD.encode(seal)))
}

/// `words` sealed with `seal`, in base64: the nonce, then the sealed words with their tag. They
/// open only with the same `place`, which is not in the result.
/// `None` when `seal` is not a key [`new_seal`] made.
pub fn seal(seal: &Secret<String>, place: &[u8], words: &[u8]) -> Option<String> {
    let cipher = cipher(seal)?;
    let mut nonce = [0_u8; NONCE];
    getrandom::fill(&mut nonce).ok()?;
    let sealed = cipher
        .encrypt(
            &Nonce::from(nonce),
            Payload {
                msg: words,
                aad: place,
            },
        )
        .ok()?;
    let mut whole = nonce.to_vec();
    whole.extend(sealed);
    Some(STANDARD.encode(whole))
}

/// The words `sealed` holds, when `seal` and `place` are what they were sealed with.
pub fn open(seal: &Secret<String>, place: &[u8], sealed: &str) -> Option<Vec<u8>> {
    let cipher = cipher(seal)?;
    let whole = STANDARD.decode(sealed).ok()?;
    if whole.len() < NONCE {
        return None;
    }
    let (nonce, sealed) = whole.split_at(NONCE);
    cipher
        .decrypt(
            &Nonce::try_from(nonce).ok()?,
            Payload {
                msg: sealed,
                aad: place,
            },
        )
        .ok()
}

fn cipher(seal: &Secret<String>) -> Option<ChaCha20Poly1305> {
    let bytes = STANDARD.decode(seal.expose()).ok()?;
    let bytes: [u8; SEAL] = bytes.try_into().ok()?;
    Some(ChaCha20Poly1305::new(&bytes.into()))
}

#[cfg(test)]
#[path = "seal.test.rs"]
mod tests;
