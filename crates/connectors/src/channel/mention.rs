//! Taking the bot's own name out of what the owner wrote in a room, where a mention only calls
//! the bot.

use std::ops::Range;

/// `text` without the `mentions` in it, which are in order and apart. The spaces beside a
/// mention go with it, and every line break and indent the owner wrote stays.
pub(crate) fn without(text: &str, mentions: &[Range<usize>]) -> String {
    let blank = [' ', '\t'];
    let mut kept = String::new();
    let mut at = 0;
    for mention in mentions {
        let before = text[at..mention.start].trim_end_matches(blank);
        kept.push_str(before);
        let rest = text[mention.end..].trim_start_matches(blank);
        let joins = |side: &str| !side.is_empty() && !side.ends_with('\n');
        if joins(&kept) && !rest.is_empty() && !rest.starts_with(['\n', '\r']) {
            kept.push(' ');
        }
        at = text.len() - rest.len();
    }
    kept.push_str(&text[at..]);
    kept.trim().to_owned()
}

#[cfg(test)]
#[path = "mention.test.rs"]
mod tests;
