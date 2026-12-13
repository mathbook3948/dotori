//! When to try again the MCP servers that failed in a way that may pass by itself, such as a
//! server that was down when dotori started. The waits grow while they keep failing and start over
//! once none fails.

use std::time::Duration;
use std::time::Instant;

use dotori_connectors::backoff::Backoff;

/// How often the relaying processes look whether a retry is due.
pub(crate) const LOOK: Duration = Duration::from_secs(5);
const FIRST: Duration = Duration::from_secs(15);
const MOST: Duration = Duration::from_secs(10 * 60);

#[derive(Debug)]
pub(crate) struct Retries {
    backoff: Backoff,
    due: Option<Instant>,
}

impl Default for Retries {
    fn default() -> Self {
        Self {
            backoff: Backoff::new(FIRST, MOST),
            due: None,
        }
    }
}

impl Retries {
    /// Whether to try the failing servers again at `now`, given whether any is `failing`. The
    /// first look at a failure only plans the try.
    pub(crate) fn due(&mut self, failing: bool, now: Instant) -> bool {
        if !failing {
            self.backoff.reset();
            self.due = None;
            return false;
        }
        match self.due {
            Some(due) if now < due => false,
            planned => {
                self.due = Some(now + self.backoff.step(None));
                planned.is_some()
            }
        }
    }
}

#[cfg(test)]
#[path = "relay_retries.test.rs"]
mod tests;
