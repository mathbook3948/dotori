//! Which message the assistant is at work for, so its calls count as asked in that room.

use std::collections::HashMap;

use crate::agent::came_late;
use crate::agent::made;
use crate::agent::turn_start;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::message::Audience;
use crate::message::Message;
use crate::tool::Origin;

/// Where in `seen`, what the model has read, the message its next actions follow is. In a turn
/// that a sub-session's result came into, or the end of what a call left running, that is the
/// message the job was handed out or the call was made for, unless
/// the owner spoke in the turn. When results came in after that, or several did, one asked for
/// where others can read wins, so nothing private is taken for asked in a room of the owner's
/// alone. `None` when `seen` does not hold the message of one of them.
pub fn asked_at(seen: &[Entry]) -> Option<usize> {
    settled(seen, &mut HashMap::new())
}

fn settled(seen: &[Entry], known: &mut HashMap<usize, Option<usize>>) -> Option<usize> {
    if let Some(at) = known.get(&seen.len()) {
        return *at;
    }
    let at = narrowest(seen, known);
    known.insert(seen.len(), at);
    at
}

fn narrowest(seen: &[Entry], known: &mut HashMap<usize, Option<usize>>) -> Option<usize> {
    let start = turn_start(seen);
    let heard = seen[start..]
        .iter()
        .rposition(is_heard)
        .map(|at| start + at);
    let since = heard.map_or(start, |at| at + 1);
    let mut asked = Vec::new();
    for (at, entry) in seen.iter().enumerate().skip(since) {
        match entry {
            Entry::SubSessionReturned { .. } | Entry::SubSessionAway { .. } => {
                asked.push(settled(read_before_handing_out(seen, at)?, known)?);
            }
            Entry::ToolReturned { call, .. } if came_late(&seen[..at], call) => {
                let (made, _) = made(&seen[..at], call)?;
                let Entry::Acted { answered, .. } = &seen[made] else {
                    continue;
                };
                asked.push(settled(&seen[..(*answered).min(made)], known)?);
            }
            _ => {}
        }
    }
    asked.extend(heard);
    asked
        .iter()
        .rfind(|at| !owner_alone(&seen[**at]))
        .or(asked.last())
        .copied()
        .or_else(|| seen.iter().rposition(is_heard))
}

fn owner_alone(entry: &Entry) -> bool {
    matches!(entry, Entry::Heard { message, .. } if message.audience == Some(Audience::Owner))
}

fn is_heard(entry: &Entry) -> bool {
    matches!(entry, Entry::Heard { .. })
}

fn read_before_handing_out(seen: &[Entry], returned: usize) -> Option<&[Entry]> {
    let (Entry::SubSessionReturned { spec, .. } | Entry::SubSessionAway { spec, .. }) =
        &seen[returned]
    else {
        return None;
    };
    seen[..returned]
        .iter()
        .enumerate()
        .rev()
        .find_map(|(at, entry)| match entry {
            Entry::Acted {
                actions, answered, ..
            } if actions
                .iter()
                .any(|action| matches!(action, Action::Delegate(handed) if handed == spec)) =>
            {
                Some(&seen[..(*answered).min(at)])
            }
            _ => None,
        })
}

impl Origin {
    /// Where the owner asked for what the model does after it read `seen`.
    pub(crate) fn of(seen: &[Entry]) -> Option<Self> {
        let Entry::Heard { message, .. } = &seen[asked_at(seen)?] else {
            return None;
        };
        Some(Self::from(message))
    }
}

impl From<&Message> for Origin {
    fn from(message: &Message) -> Self {
        Self {
            address: message.address.clone(),
            owner: message.sender.name.clone(),
            audience: message.audience.clone(),
        }
    }
}
