//! The wall clock, read the same way by every crate that stamps a time.

use std::time::SystemTime;
use std::time::UNIX_EPOCH;

/// Milliseconds since the Unix epoch, now. A clock set before 1970 reads 0, and one past what an
/// `i64` holds reads `i64::MAX`, so the result is never negative.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
#[path = "clock.test.rs"]
mod tests;
