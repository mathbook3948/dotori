//! How a long record is cut into pieces that each get a vector, so search by meaning finds what
//! the end of a long text says.

/// Tokens in one piece, the model's own tokens included.
pub(crate) const SIZE: usize = 256;
/// Tokens of the end of one piece that start the next.
pub(crate) const OVERLAP: usize = 32;
/// Records this long or shorter are one piece with any model: a token holds at least half a
/// character.
pub(crate) const ALWAYS_ONE: usize = 120;

/// `text` cut into pieces of at most `budget` tokens as `count` counts them, at line and
/// sentence ends. Each piece after the first starts with the last sentences of the one before,
/// up to `overlap` tokens. A text that fits is one piece.
pub(crate) fn pieces(
    text: &str,
    budget: usize,
    overlap: usize,
    count: &impl Fn(&str) -> usize,
) -> Vec<String> {
    if count(text) <= budget {
        return vec![text.to_owned()];
    }
    let parts: Vec<(String, usize)> = sentences(text)
        .into_iter()
        .flat_map(|sentence| halved(sentence, budget, count))
        .map(|sentence| {
            let cost = count(&sentence) + 1;
            (sentence, cost)
        })
        .collect();
    let room = budget + 1;
    let mut pieces = Vec::new();
    let mut piece: Vec<&(String, usize)> = Vec::new();
    for part in &parts {
        if cost(&piece) + part.1 > room && !piece.is_empty() {
            pieces.push(joined(&piece));
            while !piece.is_empty() && (cost(&piece) > overlap || cost(&piece) + part.1 > room) {
                piece.remove(0);
            }
        }
        piece.push(part);
    }
    pieces.push(joined(&piece));
    pieces
}

fn cost(piece: &[&(String, usize)]) -> usize {
    piece.iter().map(|(_, cost)| cost).sum()
}

fn joined(piece: &[&(String, usize)]) -> String {
    piece
        .iter()
        .map(|(sentence, _)| sentence.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn sentences(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        let mut start = 0;
        let mut chars = line.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            let ends = matches!(c, '.' | '?' | '!' | '。')
                && chars.peek().is_none_or(|(_, next)| next.is_whitespace());
            if ends {
                found.push(&line[start..at + c.len_utf8()]);
                start = at + c.len_utf8();
            }
        }
        found.push(&line[start..]);
    }
    found
        .into_iter()
        .map(str::trim)
        .filter(|sentence| !sentence.is_empty())
        .map(str::to_owned)
        .collect()
}

fn halved(sentence: String, budget: usize, count: &impl Fn(&str) -> usize) -> Vec<String> {
    let length = sentence.chars().count();
    if length < 2 || count(&sentence) <= budget {
        return vec![sentence];
    }
    let middle = sentence
        .char_indices()
        .nth(length / 2)
        .map_or(sentence.len(), |(at, _)| at);
    let (head, tail) = sentence.split_at(middle);
    let mut halves = halved(head.to_owned(), budget, count);
    halves.extend(halved(tail.to_owned(), budget, count));
    halves
}

#[cfg(test)]
#[path = "chunks.test.rs"]
mod tests;
