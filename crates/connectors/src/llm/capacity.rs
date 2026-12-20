use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;

use dotori_core::carried::DEFAULT_CONTEXT_WINDOW;
use dotori_core::carried::Room;
use dotori_core::llm::ModelError;

/// How many times one request is sent again at a smaller window after the provider said it does
/// not fit.
pub(crate) const RESIZES: u32 = 3;

const OVERFLOW_WORDS: [&str; 5] = [
    "prompt is too long",
    "context length",
    "context window",
    "context size",
    "context_length_exceeded",
];

const LIMIT_BEFORE: [&str; 3] = [
    "maximum context length is",
    "context size (",
    "context length of only",
];

const LIMIT_AFTER: &str = "maximum";

/// The context window a model is given: the owner's setting, or [`DEFAULT_CONTEXT_WINDOW`] when
/// they set none, lowered to the most the provider said the model takes.
#[derive(Debug)]
pub(crate) struct Capacity {
    set: Option<u32>,
    limit: AtomicU32,
}

impl Capacity {
    pub(crate) fn new(set: Option<u32>) -> Self {
        Self {
            set,
            limit: AtomicU32::new(0),
        }
    }

    pub(crate) fn tokens(&self) -> u32 {
        let wanted = self.set.unwrap_or(DEFAULT_CONTEXT_WINDOW);
        match self.limit.load(Ordering::Relaxed) {
            0 => wanted,
            limit => wanted.min(limit),
        }
    }

    pub(crate) fn room(&self, reply_tokens: u32) -> Room {
        Room::for_window(self.tokens(), reply_tokens)
    }

    /// Lowers the window when `error` is the provider saying the request does not fit, to the
    /// most it names or, when it names none, to three quarters of the window now. True when the
    /// window got smaller, so the request is worth building again.
    pub(crate) fn shrink(&self, error: &ModelError) -> bool {
        let Some(named) = overflow(&error.detail) else {
            return false;
        };
        let now = self.tokens();
        let next = named.unwrap_or(now / 4 * 3).max(1);
        if next >= now {
            return false;
        }
        self.limit.store(next, Ordering::Relaxed);
        true
    }
}

fn overflow(detail: &str) -> Option<Option<u32>> {
    let lower = detail.to_lowercase();
    if !OVERFLOW_WORDS.iter().any(|words| lower.contains(words)) {
        return None;
    }
    let before = LIMIT_BEFORE.iter().find_map(|phrase| {
        let at = lower.find(phrase)? + phrase.len();
        number(lower[at..].trim_start().chars())
    });
    let after = || {
        let at = lower.find(&format!(" {LIMIT_AFTER}"))?;
        let head = lower[..at].trim_end();
        let digits: String = head
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit() || *c == ',')
            .collect();
        number(digits.chars().rev())
    };
    Some(before.or_else(after))
}

fn number(chars: impl Iterator<Item = char>) -> Option<u32> {
    let digits: String = chars
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|tokens| *tokens > 0)
}

#[cfg(test)]
#[path = "capacity.test.rs"]
mod tests;
