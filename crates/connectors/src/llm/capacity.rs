use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;

use dotori_core::carried::DEFAULT_CONTEXT_WINDOW;
use dotori_core::carried::Room;
use dotori_core::llm::ModelError;
use serde_json::Value;

const RESIZES: u32 = 4;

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

    /// Lowers the window when `error` is the provider saying the request does not fit: to the
    /// most it names, or to three quarters of the window now when it names none or the window is
    /// already there, as text can take more tokens than characters. True when the window got
    /// smaller, so the request is worth building again.
    pub(crate) fn shrink(&self, error: &ModelError) -> bool {
        let Some(named) = overflow(&error.detail) else {
            return false;
        };
        let now = self.tokens();
        let next = named.filter(|named| *named < now).unwrap_or(now / 4 * 3);
        if next == 0 || next >= now {
            return false;
        }
        self.hold(next);
        true
    }

    /// Follows one request as it is sent again at smaller windows.
    pub(crate) fn resizing(&self) -> Resizing<'_> {
        Resizing {
            capacity: self,
            resizes: 0,
            known: self.limit.load(Ordering::Relaxed),
        }
    }

    /// Posts what `write` builds for the room left beside `reply_tokens`, and posts it again at
    /// a smaller window while the provider says it does not fit.
    pub(crate) async fn post_sized<F>(
        &self,
        reply_tokens: u32,
        write: impl Fn(Room) -> Result<String, ModelError>,
        post: impl Fn(String) -> F,
    ) -> Result<String, ModelError>
    where
        F: Future<Output = Result<String, ModelError>>,
    {
        let mut resizing = self.resizing();
        let mut body = write(self.room(reply_tokens))?;
        loop {
            match post(body.clone()).await {
                Err(error) => {
                    let rebuilt = || write(self.room(reply_tokens));
                    match resizing.smaller(&error, &body, rebuilt) {
                        Some(smaller) => body = smaller,
                        None => return Err(error),
                    }
                }
                answer => return answer,
            }
        }
    }

    /// Keeps the window at or under `tokens`, the most the provider says the model takes.
    pub(crate) fn hold(&self, tokens: u32) {
        if tokens == 0 {
            return;
        }
        let _ = self
            .limit
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |limit| {
                (limit == 0 || tokens < limit).then_some(tokens)
            });
    }
}

/// One request on its way through smaller windows. A window the provider named stays. A window
/// that was only guessed stays once a request went through at it, and goes back when the request
/// fails anyway, so one request that cannot get smaller does not narrow every later one.
#[derive(Debug)]
pub(crate) struct Resizing<'a> {
    capacity: &'a Capacity,
    resizes: u32,
    known: u32,
}

impl Resizing<'_> {
    /// The request to send in place of `sent`, which failed with `error`: `rebuilt` at a smaller
    /// window when the provider said `sent` does not fit and the smaller window made it shorter.
    /// None when the request is not worth sending again.
    pub(crate) fn smaller(
        &mut self,
        error: &ModelError,
        sent: &str,
        rebuilt: impl FnOnce() -> Result<String, ModelError>,
    ) -> Option<String> {
        let next = self.shrunk(error).then(rebuilt).and_then(Result::ok);
        match next {
            Some(next) if next != sent => {
                self.resizes += 1;
                Some(next)
            }
            _ => {
                self.capacity.limit.store(self.known, Ordering::Relaxed);
                None
            }
        }
    }

    fn shrunk(&mut self, error: &ModelError) -> bool {
        if self.resizes >= RESIZES {
            return false;
        }
        let before = self.capacity.tokens();
        let named = overflow(&error.detail).flatten();
        if !self.capacity.shrink(error) {
            return false;
        }
        if let Some(named) = named.filter(|named| *named < before) {
            self.known = named;
        }
        true
    }
}

const LISTED_FIELDS: [&str; 3] = ["max_model_len", "context_length", "max_context_length"];

/// The window a model listing's `data` gives the model `id`: vLLM's `max_model_len`, or
/// `context_length` or `max_context_length` on other OpenAI-compatible servers.
pub(crate) fn listed(body: &str, id: &str) -> Option<u32> {
    let listing: Value = serde_json::from_str(body).ok()?;
    let entry = listing
        .get("data")?
        .as_array()?
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(id))?;
    LISTED_FIELDS
        .iter()
        .find_map(|field| entry.get(field).and_then(Value::as_u64))
        .and_then(|tokens| u32::try_from(tokens).ok())
}

/// The window llama.cpp's `/props` says the loaded model runs with.
pub(crate) fn served(body: &str) -> Option<u32> {
    let props: Value = serde_json::from_str(body).ok()?;
    props
        .pointer("/default_generation_settings/n_ctx")
        .or_else(|| props.get("n_ctx"))
        .and_then(Value::as_u64)
        .and_then(|tokens| u32::try_from(tokens).ok())
}

/// The input limit Anthropic's model description gives, in `max_input_tokens`.
pub(crate) fn described(body: &str) -> Option<u32> {
    let model: Value = serde_json::from_str(body).ok()?;
    model
        .get("max_input_tokens")
        .and_then(Value::as_u64)
        .and_then(|tokens| u32::try_from(tokens).ok())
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
