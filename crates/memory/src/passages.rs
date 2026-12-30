//! The parts of a long record that a search shows: those that match, wherever they are, instead of
//! its start.

use std::collections::BTreeMap;
use std::collections::HashSet;
use std::ops::Range;

use super::SHOWN;
use super::analyzer::Analyzer;
use super::chunks;

const OVERLAP: usize = 80;

/// `text` on one line, or when it is long, the part that holds most of `terms`, counting a term
/// more the fewer parts hold it, and with it the part of `near`, the piece closest in meaning,
/// when that is elsewhere. What is left out is marked with `…`.
pub(crate) fn shown(
    text: &str,
    terms: &[String],
    analyzer: &Analyzer,
    near: Option<&str>,
) -> String {
    if text.chars().count() <= SHOWN {
        return text.replace('\n', " ");
    }
    let parts = Part::all(text, analyzer);
    let weights = weights(terms, &parts);
    let (worded, weight) = best(parts, &weights);
    let near = near.map(|near| best(Part::all(near, analyzer), &weights));
    let mut chosen = Vec::new();
    if near.as_ref().is_none_or(|(_, nears)| *nears < weight) {
        chosen.push(worded);
    }
    chosen.extend(near.map(|(near, _)| near));
    let mut places: Vec<Range<usize>> =
        chosen.iter().filter_map(|part| place(text, part)).collect();
    places.sort_by_key(|place| place.start);
    joined(text, places)
}

struct Part {
    text: String,
    terms: HashSet<String>,
}

impl Part {
    fn all(text: &str, analyzer: &Analyzer) -> Vec<Self> {
        chunks::pieces(text, SHOWN, OVERLAP, &|text: &str| text.chars().count())
            .into_iter()
            .map(|text| Self {
                terms: analyzer.terms(&text).into_iter().collect(),
                text,
            })
            .collect()
    }
}

fn weights<'a>(terms: &'a [String], parts: &[Part]) -> BTreeMap<&'a str, f64> {
    terms
        .iter()
        .filter_map(|term| {
            let holding = parts
                .iter()
                .filter(|part| part.terms.contains(term))
                .count();
            (holding > 0).then(|| (term.as_str(), 1.0 / holding as f64))
        })
        .collect()
}

fn best(parts: Vec<Part>, weights: &BTreeMap<&str, f64>) -> (String, f64) {
    let mut best = (String::new(), -1.0);
    for part in parts {
        let weight = weights
            .iter()
            .filter(|(term, _)| part.terms.contains(**term))
            .map(|(_, weight)| weight)
            .sum();
        if weight > best.1 {
            best = (part.text, weight);
        }
    }
    best
}

fn place(text: &str, part: &str) -> Option<Range<usize>> {
    let mut lines = part.lines();
    let first = lines.next()?;
    let rest: Vec<&str> = lines.map(str::trim_start).collect();
    text.match_indices(first).find_map(|(start, _)| {
        let mut left = &text[start + first.len()..];
        for line in &rest {
            left = left.trim_start().strip_prefix(line)?;
        }
        Some(start..text.len() - left.len())
    })
}

fn joined(text: &str, places: Vec<Range<usize>>) -> String {
    let mut shown = String::new();
    let mut end = 0;
    for place in places {
        let start = place.start.max(end);
        if start >= place.end {
            continue;
        }
        if !text[end..start].trim().is_empty() {
            shown.push_str(if end == 0 { "… " } else { " … " });
        } else if end > 0 {
            shown.push(' ');
        }
        shown.push_str(text[start..place.end].trim());
        end = place.end;
    }
    if !text[end..].trim().is_empty() {
        shown.push('…');
    }
    shown.replace('\n', " ")
}

#[cfg(test)]
#[path = "passages.test.rs"]
mod tests;
