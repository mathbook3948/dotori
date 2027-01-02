use crate::agent::effect::Effect;
use crate::agent::ids::SubSessionId;
use crate::agent::state::AgentState;
use crate::agent::state::Arrival;
use crate::agent::state::Phase;
use crate::agent::state::TopicState;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionReply;
use crate::sub_session::SubSessionSpec;

use super::absorb;
use super::give_up_looking;

pub(super) fn on_sub_session_done(
    state: &mut AgentState,
    sub_session: SubSessionId,
    reply: SubSessionReply,
) -> Vec<Effect> {
    let Some(topic) = state.subs.remove(&sub_session) else {
        return Vec::new();
    };
    let Some(spec) = state.topic_mut(&topic).sub_sessions.remove(&sub_session) else {
        return Vec::new();
    };
    let mut effects = give_up_looking(state);
    state
        .topic_mut(&topic)
        .conversation
        .push(returned(spec, reply));
    effects.extend(absorb(state, &topic, Arrival::Joins));
    effects
}

pub(super) fn on_returned(
    state: &mut AgentState,
    spec: SubSessionSpec,
    reply: SubSessionReply,
    record: bool,
    ack: u64,
) -> Vec<Effect> {
    let topic = spec.topic.clone();
    let started = state.topic(&topic).and_then(|ts| {
        ts.sub_sessions
            .iter()
            .filter(|(_, running)| **running == spec)
            .map(|(id, _)| *id)
            .min()
    });
    let open = state
        .topic(&topic)
        .is_some_and(|ts| still_open(&ts.conversation, &spec));
    if started.is_none() && !open {
        let needs_answer = !record
            && state
                .topic(&topic)
                .is_some_and(|ts| unanswered(&ts.conversation, &spec, &reply.outcome));
        if needs_answer {
            let mut effects = vec![Effect::Acknowledge(ack, true)];
            if !being_answered(state.topic_mut(&topic)) {
                effects.extend(absorb(state, &topic, Arrival::Joins));
            }
            return effects;
        }
        return vec![Effect::Acknowledge(ack, false)];
    }
    if let Some(id) = started {
        state.subs.remove(&id);
        state.topic_mut(&topic).sub_sessions.remove(&id);
    }
    let mut effects = give_up_looking(state);
    let ts = state.topic_mut(&topic);
    ts.conversation.push(returned(spec, reply));
    if !record {
        ts.flushed = ts.conversation.len();
    }
    effects.push(Effect::Acknowledge(ack, true));
    effects.extend(absorb(state, &topic, Arrival::Joins));
    effects
}

/// Has the model tell the owner that the job waits on a PC out of reach, once for each time it was
/// handed out.
pub(super) fn on_away(state: &mut AgentState, spec: SubSessionSpec, pc: String) -> Vec<Effect> {
    let topic = spec.topic.clone();
    let untold = state.topic(&topic).is_some_and(|ts| {
        still_open(&ts.conversation, &spec) && !told_away(&ts.conversation, &spec)
    });
    if state.stopping || !untold {
        return Vec::new();
    }
    let mut effects = give_up_looking(state);
    state
        .topic_mut(&topic)
        .conversation
        .push(Entry::SubSessionAway { spec, pc });
    effects.extend(absorb(state, &topic, Arrival::Joins));
    effects
}

fn told_away(conversation: &[Entry], spec: &SubSessionSpec) -> bool {
    conversation
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::SubSessionAway { spec: away, .. } if away == spec => Some(true),
            Entry::Acted { actions, .. } => actions
                .iter()
                .any(|action| matches!(action, Action::Delegate(handed) if handed == spec))
                .then_some(false),
            _ => None,
        })
        .unwrap_or(false)
}

fn returned(spec: SubSessionSpec, reply: SubSessionReply) -> Entry {
    let SubSessionReply {
        outcome,
        session,
        files,
        ran,
    } = reply;
    Entry::SubSessionReturned {
        spec,
        outcome,
        session,
        files,
        ran,
    }
}

fn being_answered(ts: &TopicState) -> bool {
    matches!(ts.phase, Phase::Thinking { answered, .. } | Phase::Replied { answered, .. }
        if answered == ts.conversation.len())
}

fn unanswered(conversation: &[Entry], spec: &SubSessionSpec, outcome: &SubSessionOutcome) -> bool {
    conversation
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry, Entry::Acted { .. }))
        .any(|entry| {
            matches!(entry, Entry::SubSessionReturned { spec: returned, outcome: came, .. } if returned == spec && came == outcome)
        })
}

fn still_open(conversation: &[Entry], spec: &SubSessionSpec) -> bool {
    let mut open = 0usize;
    for entry in conversation {
        match entry {
            Entry::Acted { actions, .. } => {
                open += actions
                    .iter()
                    .filter(
                        |action| matches!(action, Action::Delegate(delegated) if delegated == spec),
                    )
                    .count();
            }
            Entry::SubSessionReturned { spec: returned, .. } if returned == spec => {
                open = open.saturating_sub(1);
            }
            _ => {}
        }
    }
    open > 0
}
