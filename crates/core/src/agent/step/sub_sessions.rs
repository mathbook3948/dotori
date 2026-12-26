use crate::agent::effect::Effect;
use crate::agent::ids::SubSessionId;
use crate::agent::state::AgentState;
use crate::agent::state::Arrival;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;

use super::absorb;

pub(super) fn on_sub_session_done(
    state: &mut AgentState,
    sub_session: SubSessionId,
    outcome: SubSessionOutcome,
    session: Option<String>,
) -> Vec<Effect> {
    let Some(spec) = state.sub_sessions.remove(&sub_session) else {
        return Vec::new();
    };
    state.conversation.push(Entry::SubSessionReturned {
        spec,
        outcome,
        session,
    });
    absorb(state, Arrival::Joins)
}

pub(super) fn on_returned(
    state: &mut AgentState,
    spec: SubSessionSpec,
    outcome: SubSessionOutcome,
    session: Option<String>,
    record: bool,
    ack: u64,
) -> Vec<Effect> {
    let started = state
        .sub_sessions
        .iter()
        .filter(|(_, running)| **running == spec)
        .map(|(id, _)| *id)
        .min();
    if started.is_none() && !still_open(&state.conversation, &spec) {
        if !record && unanswered(&state.conversation, &spec, &outcome) {
            let mut effects = vec![Effect::Acknowledge(ack, true)];
            effects.extend(absorb(state, Arrival::Joins));
            return effects;
        }
        return vec![Effect::Acknowledge(ack, false)];
    }
    if let Some(id) = started {
        state.sub_sessions.remove(&id);
    }
    state.conversation.push(Entry::SubSessionReturned {
        spec,
        outcome,
        session,
    });
    if !record {
        state.unrecorded += 1;
    }
    let mut effects = vec![Effect::Acknowledge(ack, true)];
    effects.extend(absorb(state, Arrival::Joins));
    effects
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
