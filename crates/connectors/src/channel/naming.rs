//! What the owner sees a place in a chat channel called, so a window can say where a message was
//! said in the names the chat app shows, never in its ids.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::Duration;
use std::time::Instant;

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
