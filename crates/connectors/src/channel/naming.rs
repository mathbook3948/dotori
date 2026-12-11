//! What the owner sees a place in a chat channel called, so a window can say where a message was
//! said in the names the chat app shows, never in its ids.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;
use std::time::Instant;

use serde::Deserialize;
use serde::Serialize;

/// Where a message was said, as the chat app names it now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoomName {
    /// The owner's direct messages with dotori.
    Direct,
    /// A room other people may be in: `name` as the app writes it, such as `#general`, inside
    /// the server `group` where the owner may be in more than one, and in `thread` if the
    /// message was said in one.
    Shared {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        group: Option<String>,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<Thread>,
    },
}

/// A thread inside a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Thread {
    /// A thread the app gives no title, such as a Slack thread.
    Untitled,
    /// A thread with the title the app shows, such as a Discord thread.
    Titled { title: String },
}

/// Names looked up from a chat app, each kept for `fresh` so a rename shows within that time.
#[derive(Debug)]
pub(crate) struct Kept<K, V> {
    fresh: Duration,
    entries: HashMap<K, (Instant, V)>,
}

const KEPT: usize = 1024;

impl<K: Eq + Hash, V: Clone> Kept<K, V> {
    pub(crate) fn new(fresh: Duration) -> Self {
        Self {
            fresh,
            entries: HashMap::new(),
        }
    }

    pub(crate) fn get(&self, key: &K) -> Option<V> {
        self.entries
            .get(key)
            .filter(|(at, _)| at.elapsed() < self.fresh)
            .map(|(_, value)| value.clone())
    }

    pub(crate) fn put(&mut self, key: K, value: V) {
        if self.entries.len() >= KEPT {
            self.entries.retain(|_, (at, _)| at.elapsed() < self.fresh);
            if self.entries.len() >= KEPT {
                self.entries.clear();
            }
        }
        self.entries.insert(key, (Instant::now(), value));
    }
}

#[cfg(test)]
#[path = "naming.test.rs"]
mod tests;
