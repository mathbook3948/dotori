use crate::agent::cut::cut_off;
use crate::agent::cut::is_cut_off;
use crate::agent::state::TopicState;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::message::Address;
use crate::tool::Toolbox;

/// A turn an agent stopped in the middle of: what it heard, did and said since the last turn
/// that ended. An agent on another PC goes on with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub topic: Option<String>,
    /// What the thread handles in `entries` stand for, in order.
    pub threads: Vec<Address>,
    /// `answered` of a reply counts from the first of these.
    pub entries: Vec<Entry>,
}

impl Left {
    /// The turn `topic` is in. Each call that still runs has the result the next start would give
    /// it, last of all, so the turn can go on before the call ends.
    pub(crate) fn of(topic: &Option<String>, ts: &TopicState, toolbox: &dyn Toolbox) -> Self {
        let start = turn_start(&ts.conversation);
        let turn = &ts.conversation[start..];
        let goes =
            |entry: &Entry| !matches!(entry, Entry::Summarized { .. } | Entry::ChannelEnded { .. });
        let entries = turn
            .iter()
            .filter(|entry| goes(entry))
            .cloned()
            .map(|entry| match entry {
                Entry::Acted {
                    actions,
                    answered,
                    trace,
                    more,
                } => Entry::Acted {
                    actions,
                    answered: turn[..answered.saturating_sub(start)]
                        .iter()
                        .filter(|entry| goes(entry))
                        .count(),
                    trace,
                    more,
                },
                entry => entry,
            })
            .chain(cut_off(&ts.conversation, toolbox))
            .collect();
        Self {
            topic: topic.clone(),
            threads: ts.threads.addresses().to_vec(),
            entries,
        }
    }

    pub(crate) fn waits_on_calls(&self) -> bool {
        self.entries.last().is_some_and(is_cut)
    }
}

/// Whether `entry` only says that dotori stopped while a call ran.
pub(super) fn is_cut(entry: &Entry) -> bool {
    matches!(entry, Entry::ToolReturned { result, .. } if is_cut_off(result))
}

/// Where the turn that `conversation` ends in began: right after the last turn that ended, or at
/// what arrived too late for that turn.
pub(crate) fn turn_start(conversation: &[Entry]) -> usize {
    let mut open = false;
    for (index, entry) in conversation.iter().enumerate().rev() {
        match entry {
            Entry::DeliveryFailed { .. } => open = true,
            Entry::Acted {
                actions,
                answered,
                more,
                ..
            } => {
                if !open && !more && !actions.iter().any(|action| action.tool_call().is_some()) {
                    let unread =
                        conversation[(*answered).min(index)..index]
                            .iter()
                            .position(|entry| {
                                matches!(
                                    entry,
                                    Entry::Heard { .. }
                                        | Entry::SubSessionReturned { .. }
                                        | Entry::SubSessionAway { .. }
                                        | Entry::ToolReturned { .. }
                                )
                            });
                    return unread.map_or(index + 1, |unread| (*answered).min(index) + unread);
                }
                open = false;
            }
            _ => {}
        }
    }
    0
}

/// `entry` with each thread handle put through `thread`.
pub(super) fn rethreaded(entry: Entry, thread: impl Fn(ThreadRef) -> ThreadRef) -> Entry {
    let action = |action| match action {
        Action::Say {
            thread: to,
            content,
            privately,
        } => Action::Say {
            thread: thread(to),
            content,
            privately,
        },
        action => action,
    };
    match entry {
        Entry::Heard {
            thread: on,
            message,
        } => Entry::Heard {
            thread: thread(on),
            message,
        },
        Entry::Acted {
            actions,
            answered,
            trace,
            more,
        } => Entry::Acted {
            actions: actions.into_iter().map(action).collect(),
            answered,
            trace,
            more,
        },
        Entry::DeliveryFailed {
            thread: to,
            text,
            detail,
        } => Entry::DeliveryFailed {
            thread: thread(to),
            text,
            detail,
        },
        entry => entry,
    }
}
