//! dotori's own look for something to bring up. It is a turn of the default conversation that
//! nobody asked for, so it starts only while nothing else is under way, leaves nothing behind when
//! nothing comes of it, and never keeps the owner waiting.

use std::mem;
use std::time::SystemTime;

use crate::agent::cut::BESIDE_A_RUNNING_CALL;
use crate::agent::cut::STILL_RUNS;
use crate::agent::effect::Effect;
use crate::agent::ids::ToolRunId;
use crate::agent::state::AgentState;
use crate::agent::state::CheckIn;
use crate::agent::state::Phase;
use crate::agent::state::Summarizing;
use crate::agent::state::TopicState;
use crate::conversation::Entry;
use crate::id::ChannelId;
use crate::message::Address;
use crate::message::Incoming;
use crate::message::Message;
use crate::message::Role;
use crate::message::Sender;
use crate::tool::Told;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;

use super::call_model;
use super::on_returned_late;
use super::settle;

const HELD_FOR_THE_OWNER: &str = "held back until the calls beside it were done, and the owner \
                                  wrote first";

pub(super) fn on_check_in(
    state: &mut AgentState,
    channel: ChannelId,
    incoming: Incoming,
    at: SystemTime,
    host: Option<String>,
    ack: u64,
) -> Vec<Effect> {
    let quiet = state.topics.values().all(|ts| {
        matches!(ts.phase, Phase::Idle) && !matches!(ts.summarizing, Summarizing::Running { .. })
    });
    if state.stopping || !quiet {
        return vec![Effect::Acknowledge(ack, false)];
    }
    let ts = state.topic_mut(&None);
    ts.check_in = Some(CheckIn::Looking {
        start: ts.conversation.len(),
        threads: ts.threads.addresses().len(),
        ack,
    });
    let address = Address {
        channel,
        place: incoming.place,
    };
    ts.conversation.push(Entry::Heard {
        thread: ts.threads.intern(address.clone()),
        message: Message {
            id: incoming.id,
            sender: Sender {
                id: incoming.sender_id,
                name: incoming.sender_name,
                role: Role::on(&address.channel),
            },
            address,
            content: incoming.content,
            audience: Some(incoming.audience),
            at: Some(at),
            pc: incoming.pc,
            host,
        },
    });
    call_model(state, &None)
}

/// Something came of the look: from here on it is a turn like any other.
pub(super) fn now_acting(ts: &mut TopicState) -> Option<Effect> {
    match ts.check_in {
        Some(CheckIn::Looking { start, ack, .. }) => {
            ts.check_in = Some(CheckIn::Acting { start });
            Some(Effect::Acknowledge(ack, true))
        }
        _ => None,
    }
}

/// The look ended and there was nothing to bring up.
pub(super) fn nothing_came_of_it(state: &mut AgentState) -> Vec<Effect> {
    take_back(state, true)
}

/// Gives up a look that did nothing yet, for what just came in or went wrong.
pub(super) fn give_up_looking(state: &mut AgentState) -> Vec<Effect> {
    take_back(state, false)
}

fn take_back(state: &mut AgentState, done: bool) -> Vec<Effect> {
    let ts = state.topic_mut(&None);
    let Some(CheckIn::Looking {
        start,
        threads,
        ack,
    }) = ts.check_in
    else {
        return Vec::new();
    };
    ts.check_in = None;
    ts.conversation.truncate(start);
    ts.threads.keep(threads);
    let mut effects = Vec::new();
    match mem::replace(&mut ts.phase, Phase::Idle) {
        Phase::Thinking { call, .. } => {
            if state.calls.remove(&call).is_some() {
                effects.push(Effect::CancelModel(call));
            }
        }
        Phase::UsingTools { waiting, .. } => {
            for run in waiting.keys() {
                state.tools.remove(run);
            }
        }
        Phase::Idle | Phase::Replied { .. } | Phase::Stopping { .. } => {}
    }
    effects.push(Effect::Acknowledge(ack, done));
    effects
}

/// Makes way for what just came in to `topic`. A look that did nothing yet is given up. One that
/// did goes on, but its calls no longer keep what came to the default conversation waiting: each
/// gets a result that says it still runs, and what comes of it follows as another one.
pub(super) fn give_way(state: &mut AgentState, topic: &Option<String>) -> Vec<Effect> {
    let effects = give_up_looking(state);
    let ts = state.topic_mut(&None);
    if topic.is_some() || !matches!(ts.check_in, Some(CheckIn::Acting { .. })) {
        return effects;
    }
    ts.check_in = None;
    let (waiting, held) = match mem::replace(&mut ts.phase, Phase::Idle) {
        Phase::UsingTools { waiting, held, .. } => (waiting, held),
        phase => {
            ts.phase = phase;
            return effects;
        }
    };
    let mut waiting: Vec<(ToolRunId, ToolCallId)> = waiting.into_iter().collect();
    waiting.sort_by_key(|(run, _)| *run);
    for (run, call) in waiting {
        ts.conversation.push(Entry::ToolReturned {
            call: call.clone(),
            result: Err(Told::happened(STILL_RUNS)
                .next(BESIDE_A_RUNNING_CALL)
                .into()),
        });
        ts.running_beside.insert(run, call);
    }
    settle(state, &None, held, Err(HELD_FOR_THE_OWNER));
    effects
}

/// A call that went on beside the owner's answer ended.
pub(super) fn on_ended_beside(
    state: &mut AgentState,
    topic: &Option<String>,
    call: ToolCallId,
    result: Result<ToolOutput, ToolError>,
    asked_owner: bool,
) -> Vec<Effect> {
    if asked_owner {
        state
            .topic_mut(topic)
            .conversation
            .push(Entry::ToolReturned { call, result });
        return Vec::new();
    }
    on_returned_late(state, topic, call, result, true).unwrap_or_default()
}

/// Ends a look that acted once its turn is over.
pub(super) fn settled(state: &mut AgentState) {
    let ts = state.topic_mut(&None);
    if matches!(ts.phase, Phase::Idle) {
        ts.check_in = None;
    }
}
