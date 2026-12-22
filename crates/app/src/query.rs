//! What the owner typed in a search field: which texts it finds, and where in them its words are.

use std::ops::Range;

/// The words of a search, letter case aside.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Query(Vec<String>);

impl Query {
    pub(crate) fn of(typed: &str) -> Self {
        Self(
            typed
                .to_lowercase()
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        )
    }

    /// Whether nothing was typed but blanks.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether every word shows up in one of `texts`. A query of no words finds everything.
    pub(crate) fn finds(&self, texts: &[&str]) -> bool {
        let texts: Vec<String> = texts.iter().map(|text| text.to_lowercase()).collect();
        self.0
            .iter()
            .all(|word| texts.iter().any(|text| text.contains(word)))
    }

    /// Where the words are in `text`, in order, with places that touch or overlap joined.
    pub(crate) fn places(&self, text: &str) -> Vec<Range<usize>> {
        let mut lower = String::with_capacity(text.len());
        let mut from = Vec::with_capacity(text.len());
        for (at, char) in text.char_indices() {
            lower.extend(char.to_lowercase());
            from.resize(lower.len(), at..at + char.len_utf8());
        }
        joined(self.0.iter().flat_map(|word| {
            lower
                .match_indices(word.as_str())
                .map(|(at, word)| from[at].start..from[at + word.len() - 1].end)
        }))
    }
}

/// `places` in order, with those that touch or overlap made one.
pub(crate) fn joined(places: impl IntoIterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = places.into_iter().collect();
    found.sort_unstable_by_key(|place| (place.start, place.end));
    found.dedup_by(|next, last| {
        let joins = next.start <= last.end;
        if joins {
            last.end = last.end.max(next.end);
        }
        joins
    });
    found
}

#[cfg(test)]
#[path = "query.test.rs"]
mod tests;
