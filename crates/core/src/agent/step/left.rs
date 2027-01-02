use crate::agent::cut::MOVED;
use crate::agent::cut::still_unknown;
use crate::agent::effect::Effect;
use crate::agent::left::Left;
use crate::agent::left::is_cut;
use crate::agent::left::rethreaded;
use crate::agent::state::AgentState;
use crate::agent::state::Arrival;
use crate::agent::state::MessageKey;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;

use super::absorb;
use super::await_ends;
use super::give_up_looking;

/// Goes on with a turn another PC left. When the conversation, loaded from the record, has none
/// of it, the turn joins whole, so no call it made is made again. When it has some of it, the
/// turn already goes on here from there, and only messages, words not sent and what came of calls
/// that were still running are added.
pub(super) fn on_taken_over(state: &mut AgentState, left: Left, ack: u64) -> Vec<Effect> {
    if state.stopping {
        return Vec::new();
    }
    let Left {
        topic,
        threads,
        entries,
    } = left;
    let mut effects = give_up_looking(state);
    let ts = state.topic_mut(&topic);
    let known: Vec<bool> = entries
        .iter()
        .map(|entry| ts.conversation.iter().any(|have| have.is_same(entry)))
        .collect();
    let whole = !known.contains(&true);
    let handles: Vec<ThreadRef> = threads
        .into_iter()
        .map(|address| ts.threads.intern(address))
        .collect();
    let nowhere = ThreadRef::new(u32::MAX);
    let thread = |thread: ThreadRef| {
        handles
            .get(thread.get() as usize)
            .copied()
            .unwrap_or(nowhere)
    };
    let before = ts.conversation.len();
    let mut replied_here = false;
    let mut heard = false;
    let mut joining = Vec::new();
    let mut places = Vec::new();
    for (entry, known) in entries.into_iter().zip(known) {
        places.push(before + joining.len());
        if matches!(entry, Entry::Acted { .. }) {
            replied_here = known;
        }
        let joins = match &entry {
            _ if known => false,
            Entry::Heard { message, .. } => {
                let first = state.seen.first_time(MessageKey {
                    channel: message.address.channel.clone(),
                    message: message.id.clone(),
                });
                heard |= first;
                first
            }
            Entry::DeliveryFailed { detail, .. } => whole || (replied_here && detail == MOVED),
            Entry::ToolReturned { call, .. } if !whole => {
                let conversation = &state.topic_mut(&topic).conversation;
                !is_cut(&entry) && still_unknown(conversation, call)
            }
            _ => whole,
        };
        if joins {
            joining.push(match rethreaded(entry, thread) {
                Entry::Acted {
                    actions,
                    answered,
                    trace,
                    more,
                } => Entry::Acted {
                    actions,
                    answered: places[answered.min(places.len() - 1)],
                    trace,
                    more,
                },
                entry => entry,
            });
        }
    }
    effects.push(Effect::Acknowledge(ack, true));
    if joining.is_empty() {
        return effects;
    }
    let recorded = joining.len()
        - joining
            .iter()
            .rev()
            .take_while(|entry| is_cut(entry))
            .count();
    let ts = state.topic_mut(&topic);
    ts.conversation.extend(joining);
    ts.flushed = before + recorded;
    let arrival = if heard {
        Arrival::Interrupts
    } else {
        Arrival::Joins
    };
    effects.extend(await_ends(state, &topic));
    effects.extend(absorb(state, &topic, arrival));
    effects
}
