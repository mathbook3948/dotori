//! Characters that hide or reorder text where the owner reads it: bidirectional controls,
//! zero-width and other invisible characters, and control characters such as the escape that
//! starts a terminal's color code. Whatever the owner is asked to allow shows each of them as a
//! visible escape, and a skill that holds one is refused, by this one definition.

use std::borrow::Cow;

const JOINER: char = '\u{200d}';
const EMOJI_STYLE: char = '\u{fe0f}';

/// Why the owner cannot see a character as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseen {
    /// It changes the order the text around it shows in.
    Reorders,
    /// It shows as nothing, or as a blank.
    Invisible,
    /// It is a control character, which a terminal or a chat app may act on.
    Control,
}

impl Unseen {
    /// What the character is, in a few words.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Reorders => "bidirectional control",
            Self::Invisible => "zero-width or invisible",
            Self::Control => "control",
        }
    }
}

/// Each character of `text` the owner cannot see as it is, with its place counted in
/// characters. A line break, a tab, a carriage return before a line break, an emoji style
/// selector and a joiner between two emoji show as what they are, so they are not counted.
pub fn find(text: &str) -> impl Iterator<Item = (usize, char, Unseen)> + '_ {
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len()).filter_map(move |at| {
        let found = chars[at];
        let kind = kind(found)?;
        let before = at.checked_sub(1).map(|before| chars[before]);
        let after = chars.get(at + 1).copied();
        let seen = match found {
            '\r' => after == Some('\n'),
            JOINER => {
                before.is_some_and(|before| pictured(before) || before == EMOJI_STYLE)
                    && after.is_some_and(pictured)
            }
            _ => false,
        };
        (!seen).then_some((at, found, kind))
    })
}

/// `text` with each character [`find`] names written as `<U+XXXX>`, so the owner sees it.
pub fn shown(text: &str) -> Cow<'_, str> {
    let mut found = find(text).map(|(at, _, _)| at).peekable();
    if found.peek().is_none() {
        return Cow::Borrowed(text);
    }
    let mut shown = String::with_capacity(text.len() + 16);
    for (at, character) in text.chars().enumerate() {
        if found.next_if_eq(&at).is_some() {
            shown.push_str(&format!("<U+{:04X}>", character as u32));
        } else {
            shown.push(character);
        }
    }
    Cow::Owned(shown)
}

fn kind(found: char) -> Option<Unseen> {
    match found {
        '\n' | '\t' | '\u{fe0e}' | EMOJI_STYLE => None,
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
            Some(Unseen::Reorders)
        }
        '\u{ad}'
        | '\u{34f}'
        | '\u{600}'..='\u{605}'
        | '\u{6dd}'
        | '\u{70f}'
        | '\u{890}'..='\u{891}'
        | '\u{8e2}'
        | '\u{115f}'..='\u{1160}'
        | '\u{17b4}'..='\u{17b5}'
        | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200d}'
        | '\u{2028}'..='\u{2029}'
        | '\u{2060}'..='\u{2065}'
        | '\u{206a}'..='\u{206f}'
        | '\u{3164}'
        | '\u{fe00}'..='\u{fe0d}'
        | '\u{feff}'
        | '\u{ffa0}'
        | '\u{fff0}'..='\u{fffb}'
        | '\u{110bd}'
        | '\u{110cd}'
        | '\u{13430}'..='\u{1343f}'
        | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}' => Some(Unseen::Invisible),
        _ if found.is_control() => Some(Unseen::Control),
        _ => None,
    }
}

fn pictured(found: char) -> bool {
    matches!(found, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}')
}

#[cfg(test)]
#[path = "unseen.test.rs"]
mod tests;
