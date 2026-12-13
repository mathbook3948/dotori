//! Waits between tries that grow and are spread, for every connection dotori keeps trying.

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::time::Duration;

use tokio::time;

/// Waits that double from `first` to `most`, each a random point in its upper half, so the many
/// clients that lost the same service do not all come back at once.
#[derive(Debug)]
pub struct Backoff {
    first: Duration,
    most: Duration,
    next: Duration,
}

impl Backoff {
    pub fn new(first: Duration, most: Duration) -> Self {
        Self {
            first,
            most,
            next: first,
        }
    }

    pub fn reset(&mut self) {
        self.next = self.first;
    }

    /// The wait before the next try: `asked` in full when the service named one, else the next
    /// doubling with jitter, which is never more than `most`.
    pub fn step(&mut self, asked: Option<Duration>) -> Duration {
        let base = self.next;
        self.next = (self.next * 2).min(self.most);
        asked.unwrap_or_else(|| jittered(base).min(self.most))
    }

    pub async fn wait(&mut self, asked: Option<Duration>) {
        time::sleep(self.step(asked)).await;
    }
}

fn jittered(base: Duration) -> Duration {
    let half = base / 2;
    let roll = RandomState::new().hash_one(0_u8);
    let span = u64::try_from(half.as_millis()).unwrap_or(u64::MAX).max(1);
    half + Duration::from_millis(roll % span)
}

#[cfg(test)]
#[path = "backoff.test.rs"]
mod tests;
