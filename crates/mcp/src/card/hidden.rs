//! Keeping what the owner typed into cards out of what the model reads back.

use std::fmt;

use dotori_secret::Secret;
use reqwest::Url;

const HIDDEN_KEPT: usize = 64;
const SHORTEST_ALONE: usize = 4;

/// A password or one-time code dotori typed into a page or keeps in the vault, and the site it
/// belongs to.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Kept {
    pub(crate) value: Secret<String>,
    pub(crate) origin: String,
}

/// The passwords and codes dotori typed into pages and keeps. A browser result that holds one is
/// withheld whole.
#[derive(Clone, Default)]
pub(crate) struct Hidden {
    values: Vec<Kept>,
}

impl fmt::Debug for Hidden {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hidden")
            .field("count", &self.values.len())
            .finish()
    }
}

impl Hidden {
    /// Keeps `value` from now on, and the way it reads inside an address. A value too short to
    /// tell from ordinary words counts only where it stands on its own.
    pub(crate) fn add(&mut self, value: &str, origin: &str) {
        for kept in forms(value, origin) {
            if !self.values.contains(&kept) {
                if self.values.len() == HIDDEN_KEPT {
                    self.values.remove(0);
                }
                self.values.push(kept);
            }
        }
    }

    /// These values and `more` besides.
    pub(crate) fn with(&self, more: &[Kept]) -> Self {
        let mut with = self.clone();
        for each in more {
            for kept in forms(each.value.expose(), &each.origin) {
                if !with.values.contains(&kept) {
                    with.values.push(kept);
                }
            }
        }
        with
    }

    /// The sites whose password or code `text` holds.
    pub(crate) fn found_in(&self, text: &str) -> Vec<String> {
        let mut origins: Vec<String> = Vec::new();
        for kept in &self.values {
            if found(text, kept.value.expose()) && !origins.contains(&kept.origin) {
                origins.push(kept.origin.clone());
            }
        }
        origins
    }

    /// The sites whose password or code the address `url` holds, read as typed, as escaped, and
    /// as a form puts it in a query.
    pub(crate) fn found_in_address(&self, url: &str) -> Vec<String> {
        let mut origins = self.found_in(url);
        let Ok(parsed) = Url::parse(url) else {
            return origins;
        };
        for (key, value) in parsed.query_pairs() {
            for origin in self.found_in(&key).into_iter().chain(self.found_in(&value)) {
                if !origins.contains(&origin) {
                    origins.push(origin);
                }
            }
        }
        origins
    }
}

fn forms(value: &str, origin: &str) -> Vec<Kept> {
    let value = value.trim();
    if value.is_empty() {
        return Vec::new();
    }
    let mut forms = vec![value.to_owned()];
    let escaped = escaped(value);
    if escaped != value {
        forms.push(escaped);
    }
    forms
        .into_iter()
        .map(|value| Kept {
            value: Secret::new(value),
            origin: origin.to_owned(),
        })
        .collect()
}

fn found(text: &str, value: &str) -> bool {
    if value.chars().count() >= SHORTEST_ALONE {
        return text.contains(value);
    }
    text.match_indices(value).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + value.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn escaped(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
#[path = "hidden.test.rs"]
mod tests;
