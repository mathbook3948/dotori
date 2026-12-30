//! Keeping what the owner typed into cards out of what the model reads back.

use std::collections::HashSet;
use std::fmt;
use std::ops::Range;

use dotori_secret::Secret;
use reqwest::Url;

const HIDDEN_KEPT: usize = 64;
const SHORTEST_ANYWHERE: usize = 8;
const MASK: &str = "[hidden by dotori]";

#[derive(Clone, PartialEq, Eq)]
struct Kept {
    value: Secret<String>,
    once_in: Option<String>,
}

/// The passwords and codes dotori typed into pages and keeps. The model never reads one: it is
/// taken out of what a browser tool gives back, and the rest of the result stays.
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
    /// Keeps `value` from now on, and the way it reads inside an address. A code that
    /// works once is kept while the document `once_in` it was typed into is open. A value short enough to be part of other words and
    /// numbers counts only where it stands on its own.
    pub(crate) fn add(&mut self, value: &str, once_in: Option<&str>) {
        for value in forms(value) {
            let kept = Kept {
                value,
                once_in: once_in.map(str::to_owned),
            };
            if !self.values.contains(&kept) {
                if self.values.len() == HIDDEN_KEPT {
                    self.values.remove(0);
                }
                self.values.push(kept);
            }
        }
    }

    /// These values and `more` besides.
    pub(crate) fn with(&self, more: &[Secret<String>]) -> Self {
        let mut with = self.clone();
        for value in more.iter().flat_map(|value| forms(value.expose())) {
            with.values.push(Kept {
                value,
                once_in: None,
            });
        }
        with
    }

    /// Forgets the codes that work once whose document is not among those `open`.
    pub(crate) fn spend_codes(&mut self, open: &HashSet<String>) {
        self.values.retain(|kept| {
            kept.once_in
                .as_ref()
                .is_none_or(|typed| open.contains(typed))
        });
    }

    /// Whether `text` holds a password or code.
    pub(crate) fn holds(&self, text: &str) -> bool {
        self.values
            .iter()
            .any(|kept| found(text, kept.value.expose()).next().is_some())
    }

    /// `text` with every password and code in it taken out.
    pub(crate) fn masked(&self, text: &str) -> String {
        let mut at: Vec<Range<usize>> = self
            .values
            .iter()
            .flat_map(|kept| found(text, kept.value.expose()))
            .collect();
        at.sort_by_key(|range| range.start);
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        for range in at {
            if range.start >= done {
                out.push_str(&text[done..range.start]);
                out.push_str(MASK);
            }
            done = done.max(range.end);
        }
        out.push_str(&text[done..]);
        out
    }

    /// Whether the address `url` holds a password, read as typed, as escaped, and as a form puts
    /// it in a query. A short one counts only as the whole of a query's value, and a code that
    /// works once never does, since sites put those in addresses to check them.
    pub(crate) fn in_address(&self, url: &str) -> bool {
        let query: Vec<String> = Url::parse(url)
            .map(|url| {
                url.query_pairs()
                    .flat_map(|(key, value)| [key.into_owned(), value.into_owned()])
                    .collect()
            })
            .unwrap_or_default();
        self.values
            .iter()
            .filter(|kept| kept.once_in.is_none())
            .any(|kept| {
                let value = kept.value.expose().as_str();
                if is_short(value) {
                    query.iter().any(|part| part == value)
                } else {
                    url.contains(value) || query.iter().any(|part| part.contains(value))
                }
            })
    }
}

fn forms(value: &str) -> Vec<Secret<String>> {
    let value = value.trim();
    if value.is_empty() {
        return Vec::new();
    }
    let mut forms = vec![value.to_owned()];
    let escaped = escaped(value);
    if escaped != value {
        forms.push(escaped);
    }
    forms.into_iter().map(Secret::new).collect()
}

fn is_short(value: &str) -> bool {
    value.chars().count() < SHORTEST_ANYWHERE
}

fn found<'a>(text: &'a str, value: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
    let short = is_short(value);
    let part_of_a_word = |c: char| c.is_ascii_alphanumeric();
    text.match_indices(value)
        .map(|(at, _)| at..at + value.len())
        .filter(move |range| {
            !short
                || !text[..range.start].ends_with(part_of_a_word)
                    && !text[range.end..].starts_with(part_of_a_word)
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
