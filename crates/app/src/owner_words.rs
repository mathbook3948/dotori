//! The addresses the owner wrote themselves, found in the raw record, which every PC has whole.
//! Nothing else is kept of them, so forgetting what was said also closes what it opened.

use std::ops::ControlFlow;
use std::path::PathBuf;

use dotori_connectors::channel::DECISION;
use dotori_connectors::record::sqlite::Past;
use dotori_core::message::CHECK_IN;
use dotori_core::message::Role;
use dotori_mcp::intranet::OwnerNamed;

use crate::greeting::GREETING;
use crate::routines::ROUTINE;
use crate::topics::TOPIC;

const NOT_THE_OWNER: [&str; 5] = [DECISION, GREETING, ROUTINE, CHECK_IN, TOPIC];

/// What the owner wrote, in the record kept in one folder. A host counts as named when it stands
/// as an address and not as a part of a longer one. A name of one word, such as `wiki`, may be
/// any word, so it counts only behind `://`.
#[derive(Debug)]
pub(crate) struct OwnerWords {
    record: PathBuf,
}

impl OwnerWords {
    pub(crate) fn new(record: PathBuf) -> Self {
        Self { record }
    }
}

impl OwnerNamed for OwnerWords {
    fn named(&self, host: &str) -> bool {
        let mut found = false;
        let read = Past::open(&self.record).and_then(|past| {
            past.heard_holding(host, |message| {
                found = message.sender.role == Role::Owner
                    && !NOT_THE_OWNER.contains(&message.address.channel.as_str())
                    && names(message.content.as_str(), host);
                if found {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            })
        });
        if let Err(error) = read {
            eprintln!("dotori: what the owner said could not be read: {error}");
        }
        found
    }
}

fn names(text: &str, host: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let one_word = !host.contains(['.', ':']);
    text.match_indices(host).any(|(at, _)| {
        let before = &text[..at];
        let mut after = text[at + host.len()..].chars();
        let starts = if one_word {
            before.ends_with("://")
        } else {
            !before
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || "-_.@".contains(c))
        };
        let ends = match after.next() {
            Some('.') => !after.next().is_some_and(|c| c.is_ascii_alphanumeric()),
            Some(c) => !(c.is_ascii_alphanumeric() || "-_@".contains(c)),
            None => true,
        };
        starts && ends
    })
}

#[cfg(test)]
#[path = "owner_words.test.rs"]
mod tests;
