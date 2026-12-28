//! A notification a PC shows on a phone while the owner is away from the conversation.
//!
//! A phone that keeps its line open hears it as a line. A phone that sleeps is woken through
//! its platform's push service, which carries the preview sealed with a key only the PC and the
//! phone hold, so the service relays the notification without reading it.

use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use crate::seal;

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
/// the key the previews are sealed with, as [`seal::new_seal`] makes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seat {
    pub address: Secret<String>,
    pub seal: Secret<String>,
    pub pusher: Pusher,
}

/// `preview` sealed with `key`, in base64. `None` when `key` is not a key [`seal::new_seal`] made.
pub fn seal(key: &Secret<String>, preview: &Preview) -> Option<String> {
    seal::seal(key, b"", &serde_json::to_vec(preview).ok()?)
}

/// The preview `sealed` holds, when `key` is the key it was sealed with.
pub fn open(key: &Secret<String>, sealed: &str) -> Option<Preview> {
    serde_json::from_slice(&seal::open(key, b"", sealed)?).ok()
}

#[cfg(test)]
#[path = "notice.test.rs"]
mod tests;
