//! The owner's PCs, linked into one assistant. Each PC has a lasting key, and only PCs the owner
//! approved by a one-time invite can link. Everything between PCs is encrypted with Noise.

pub mod copies;
pub mod hub;
pub mod lease;
mod route;

use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_link::SECRET;
use dotori_link::hex;
use dotori_link::unhex;
use dotori_link::wire;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

/// Which PCs the owner approved, and which they took away. Every PC keeps a copy and the copies
/// are merged, so a later approval or removal wins.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Book {
    #[serde(default)]
    pub peers: Vec<Peer>,
    #[serde(default)]
    pub removed: Vec<Removed>,
}

/// An approved PC.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub device: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "key")]
    pub public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub since: u64,
    /// The device is a chat window, such as a phone, that joined with a code. It opens lines to
    /// a PC only as a window and is never dialed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window: bool,
}

/// A PC the owner took away, and when.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removed {
    #[serde(rename = "key")]
    pub public_key: String,
    pub at: u64,
}

impl Book {
    pub fn find(&self, key: &str) -> Option<&Peer> {
        self.peers.iter().find(|peer| peer.public_key == key)
    }

    /// Approves `peer`, unless it was removed later than it was approved. Says whether the book
    /// changed.
    pub fn approve(&mut self, peer: Peer) -> bool {
        if let Some(removed) = self
            .removed
            .iter()
            .position(|removed| removed.public_key == peer.public_key)
        {
            if self.removed[removed].at >= peer.since {
                return false;
            }
            self.removed.remove(removed);
        }
        match self
            .peers
            .iter_mut()
            .find(|known| known.public_key == peer.public_key)
        {
            Some(known) if *known == peer => false,
            Some(known) if peer.since > known.since => {
                let address = peer.address.clone().or_else(|| known.address.clone());
                *known = Peer { address, ..peer };
                true
            }
            Some(known) if known.address.is_none() && peer.address.is_some() => {
                known.address = peer.address;
                true
            }
            Some(_) => false,
            None => {
                self.peers.push(peer);
                true
            }
        }
    }

    /// Takes a PC away at `at`, unless it was approved again later.
    pub fn remove(&mut self, key: &str, at: u64) -> bool {
        if self.find(key).is_some_and(|peer| peer.since > at) {
            return false;
        }
        let before = self.peers.len();
        self.peers.retain(|peer| peer.public_key != key);
        match self
            .removed
            .iter_mut()
            .find(|removed| removed.public_key == key)
        {
            Some(removed) if removed.at >= at => before != self.peers.len(),
            Some(removed) => {
                removed.at = at;
                true
            }
            None => {
                self.removed.push(Removed {
                    public_key: key.to_owned(),
                    at,
                });
                true
            }
        }
    }

    /// Takes in what another PC's book says, leaving out this PC's own key. Says whether this
    /// book changed.
    /// Times from the future are taken as now, so no PC can make an approval that later
    /// removals cannot undo.
    pub fn merge(&mut self, other: &Book, own: &str, now: u64) -> bool {
        let mut changed = false;
        for removed in &other.removed {
            changed |= self.remove(&removed.public_key, removed.at.min(now));
        }
        for peer in &other.peers {
            if peer.public_key != own {
                changed |= self.approve(Peer {
                    since: peer.since.min(now),
                    ..peer.clone()
                });
            }
        }
        changed
    }

    /// Records where a linked PC says it can be reached now.
    pub fn moved(&mut self, key: &str, hello: &wire::Hello) -> bool {
        let Some(peer) = self.peers.iter_mut().find(|peer| peer.public_key == key) else {
            return false;
        };
        let address = hello.address.clone().or_else(|| peer.address.clone());
        let changed =
            peer.device != hello.device || peer.name != hello.name || peer.address != address;
        if changed {
            peer.device = hello.device.clone();
            peer.name = hello.name.clone();
            peer.address = address;
            peer.since = peer.since.max(now());
        }
        changed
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
