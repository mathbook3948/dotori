//! Which message the assistant is at work for, so its calls count as asked in that room.

use crate::agent::turn_start;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::message::Message;
use crate::tool::Origin;

/// Where in `seen`, what the model has read, the message its next actions follow is. In a turn
/// that began with a sub-session's result and heard no one since, that is the message the job was
/// handed out for. `None` when `seen` does not hold that message.
pub fn asked_at(seen: &[Entry]) -> Option<usize> {
    let mut seen = seen;
    loop {
        let start = turn_start(seen);
        let turn = &seen[start..];
        if let Some(heard) = turn.iter().rposition(is_heard) {
            return Some(start + heard);
        }
        let Some(returned) = turn
            .iter()
            .rposition(|entry| matches!(entry, Entry::SubSessionReturned { .. }))
        else {
            return seen.iter().rposition(is_heard);
        };
        seen = read_before_handing_out(seen, start + returned)?;
    }
}

fn is_heard(entry: &Entry) -> bool {
    matches!(entry, Entry::Heard { .. })
}

fn read_before_handing_out(seen: &[Entry], returned: usize) -> Option<&[Entry]> {
    let Entry::SubSessionReturned { spec, .. } = &seen[returned] else {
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
