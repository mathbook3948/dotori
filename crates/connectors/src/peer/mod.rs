//! The owner's PCs, linked into one assistant. Each PC has a lasting key, and only PCs the owner
//! approved by a one-time invite can link. Everything between PCs is encrypted with Noise.

pub mod copies;
pub mod hub;
pub mod lease;
mod route;

use std::collections::BTreeSet;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_link::SECRET;
use dotori_link::hex;
use dotori_link::unhex;
use dotori_link::wire;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

/// Which devices the owner approved, and which they took away. Every PC keeps a copy and the
/// copies are merged. Only an invite approves a device, and a key taken away stays away in every
/// merge, whatever the clocks say, so a device comes back only with a new key and a new invite.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    #[serde(default)]
    pub peers: Vec<Peer>,
    #[serde(default)]
    pub removed: BTreeSet<String>,
}

/// An approved device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub device: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "key")]
    pub public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// When the device joined with an invite.
    pub since: u64,
    /// When a PC last heard the device's name and address from the device itself. The latest
    /// wins when books are merged, and it approves nothing.
    #[serde(default)]
    pub heard: u64,
    /// The device is a chat window, such as a phone, that joined with a code. It opens lines to
    /// a PC only as a window and is never dialed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window: bool,
}

impl Peer {
    /// What the owner knows the device as: its name, or the start of its id while it has none.
    pub fn called(&self) -> String {
        if self.name.trim().is_empty() {
            format!("PC {}", self.device.get(..6).unwrap_or(&self.device))
        } else {
            self.name.clone()
        }
    }

    fn hear(&mut self, other: &Peer) -> bool {
        if other.heard <= self.heard {
            if self.address.is_none() && other.address.is_some() {
                self.address.clone_from(&other.address);
                return true;
            }
            return false;
        }
        let address = other.address.clone().or_else(|| self.address.clone());
        let changed =
            self.device != other.device || self.name != other.name || self.address != address;
        self.device.clone_from(&other.device);
        self.name.clone_from(&other.name);
        self.address = address;
        self.heard = other.heard;
        changed
    }
}

impl Book {
    pub fn find(&self, key: &str) -> Option<&Peer> {
        self.peers.iter().find(|peer| peer.public_key == key)
    }

    /// Approves `peer`, which just joined with an invite, unless its key was ever taken away.
    /// Says whether the book changed.
    pub fn approve(&mut self, peer: Peer) -> bool {
        if self.removed.contains(&peer.public_key) {
            return false;
        }
        match self
            .peers
            .iter_mut()
            .find(|known| known.public_key == peer.public_key)
        {
            Some(known) => known.hear(&peer),
            None => {
                self.peers.push(peer);
                true
            }
        }
    }

    /// Takes the device with `key` away for good.
    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.peers.len();
        self.peers.retain(|peer| peer.public_key != key);
        self.removed.insert(key.to_owned()) || before != self.peers.len()
    }

    /// Takes in the book the PC with key `from` sent, leaving out what it says about this PC,
    /// `own`, and about itself. Says whether this book changed. Times from the future are taken
    /// as `now`.
    pub fn merge(&mut self, other: &Book, own: &str, from: &str, now: u64) -> bool {
        let mut changed = false;
        for key in &other.removed {
            changed |= self.remove(key);
        }
        for peer in &other.peers {
            if peer.public_key == own || peer.public_key == from {
                continue;
            }
            changed |= self.approve(Peer {
                heard: peer.heard.min(now),
                ..peer.clone()
            });
        }
        changed
    }

    /// Records the name and address a linked device gives for itself now.
    pub fn moved(&mut self, key: &str, hello: &wire::Hello) -> bool {
        let Some(peer) = self.peers.iter_mut().find(|peer| peer.public_key == key) else {
            return false;
        };
        peer.hear(&Peer {
            device: hello.device.clone(),
            name: hello.name.clone(),
            address: hello.address.clone(),
            heard: now().max(peer.heard.saturating_add(1)),
            ..peer.clone()
        })
    }
}

/// A one-time invite a PC hands out so that another PC can join it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub secret: Secret<String>,
    pub until: u64,
}

impl Invite {
    /// A new invite, good until `until`, and its secret as the code carries it.
    pub fn new(until: u64) -> Result<(Self, Secret<[u8; SECRET]>), String> {
        let mut secret = [0u8; SECRET];
        getrandom::fill(&mut secret).map_err(|error| format!("no random source: {error}"))?;
        let invite = Self {
            secret: Secret::new(hex(&secret)),
            until,
        };
        Ok((invite, Secret::new(secret)))
    }

    /// The secret of this invite, if it is still good at `now`.
    pub fn open(&self, now: u64) -> Option<Secret<[u8; SECRET]>> {
        (self.until > now)
            .then(|| unhex(self.secret.expose()))
            .flatten()
            .and_then(|bytes| <[u8; SECRET]>::try_from(bytes).ok())
            .map(Secret::new)
    }
}

/// Seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
