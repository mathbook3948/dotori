//! A notification a PC shows on a phone while the owner is away from the conversation.
//!
//! A phone that keeps its line open hears it as a line. A phone that sleeps is woken through
//! its platform's push service, which carries the preview sealed with a key only the PC and the
//! phone hold, so the service relays the notification without reading it.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::KeyInit;
use chacha20poly1305::Nonce;
use chacha20poly1305::aead::Aead;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

/// The length of the key a preview is sealed with.
pub const SEAL: usize = 32;
const NONCE: usize = 12;

/// What a notification shows, and `tag`, which a later notice about the same thing replaces it
/// by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub tag: String,
    pub title: String,
    pub body: String,
}

/// The push service that wakes a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pusher {
    /// Apple's, which shows the notification at once and lets the phone open the preview just
    /// before.
    Apple,
    /// Google's, which hands the sealed preview to the app to open and show.
    Google,
}

/// Where a PC pushes a phone's notifications: the phone's `address` at its push service, and
/// the key the previews are sealed with, as [`new_seal`] makes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub address: Secret<String>,
    pub seal: Secret<String>,
    pub pusher: Pusher,
}

/// A new key for sealing previews, in base64.
pub fn new_seal() -> Result<Secret<String>, String> {
    let mut seal = [0_u8; SEAL];
    getrandom::fill(&mut seal).map_err(|error| format!("no random source: {error}"))?;
    Ok(Secret::new(STANDARD.encode(seal)))
}

/// `preview` sealed with `seal`, in base64: the nonce, then the sealed words with their tag.
/// `None` when `seal` is not a key [`new_seal`] made.
pub fn seal(seal: &Secret<String>, preview: &Preview) -> Option<String> {
    let cipher = cipher(seal)?;
    let mut nonce = [0_u8; NONCE];
    getrandom::fill(&mut nonce).ok()?;
    let words = serde_json::to_vec(preview).ok()?;
    let sealed = cipher
        .encrypt(Nonce::from_slice(&nonce), words.as_slice())
        .ok()?;
    let mut whole = nonce.to_vec();
    whole.extend(sealed);
    Some(STANDARD.encode(whole))
}

/// The preview `sealed` holds, when `seal` is the key it was sealed with.
pub fn open(seal: &Secret<String>, sealed: &str) -> Option<Preview> {
    let cipher = cipher(seal)?;
    let whole = STANDARD.decode(sealed).ok()?;
    if whole.len() < NONCE {
        return None;
    }
    let (nonce, sealed) = whole.split_at(NONCE);
    let words = cipher.decrypt(Nonce::from_slice(nonce), sealed).ok()?;
    serde_json::from_slice(&words).ok()
}

fn cipher(seal: &Secret<String>) -> Option<ChaCha20Poly1305> {
    let bytes = STANDARD.decode(seal.expose()).ok()?;
    let bytes: [u8; SEAL] = bytes.try_into().ok()?;
    Some(ChaCha20Poly1305::new(&bytes.into()))
}

#[cfg(test)]
#[path = "notice.test.rs"]
mod tests;
