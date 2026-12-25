use std::collections::HashMap;
use std::mem;
use std::time::SystemTime;

use crate::agent::effect::Effect;
use crate::agent::event::Event;
use crate::agent::ids::CallId;
use crate::agent::ids::GatherId;
use crate::agent::ids::SubSessionId;
use crate::agent::ids::SummaryId;
use crate::agent::ids::ToolRunId;
use crate::agent::state::AfterReply;
use crate::agent::state::AgentState;
use crate::agent::state::Arrival;
use crate::agent::state::MessageKey;
use crate::agent::state::Phase;
use crate::agent::state::Reply;
use crate::agent::state::Summarizing;
use crate::carried::Reason;
use crate::carried::carried;
use crate::carried::plan;
use crate::channel::Traffic;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::llm::Branch;
use crate::llm::ModelError;
use crate::llm::ModelReply;
use crate::llm::ModelRequest;
use crate::llm::SummaryRequest;
use crate::message::Address;
use crate::message::Content;
use crate::message::Incoming;
use crate::message::Message;
use crate::message::Role;
use crate::message::Sender;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;
use crate::tool::Origin;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;

/// The whole agent behavior as a pure transition. No I/O, no clock, no tasks.
/// A stale or duplicate result matches no id and is ignored.
pub(crate) fn step(state: &mut AgentState, event: Event) -> Vec<Effect> {
    match event {
        Event::Received {
            channel,
            incoming,
            at,
            host,
        } => on_received(state, channel, incoming, at, host),
        Event::ModelDone {
            call,
            result,
            holds_words,
        } => on_model_done(state, call, result, holds_words),
        Event::Gathered(gather) => on_gathered(state, gather),
        Event::Retry => on_retry(state),
        Event::Resumed => on_resumed(state),
        Event::Quiet => on_quiet(state),
        Event::SummaryDone { summary, result } => {
            on_summary_done(state, summary, result);
            Vec::new()
        }
        Event::ToolDone {
            run,
            result,
            asked_owner,
        } => on_tool_done(state, run, result, asked_owner),
        Event::SubSessionDone {
            sub_session,
            outcome,
            session,
        } => on_sub_session_done(state, sub_session, outcome, session),
        Event::DeliveryDone {
            thread,
            place,
            text,
            result,
        } => on_delivery_done(state, thread, place, text, result),
        Event::ChannelEnded { channel, result } => on_channel_ended(state, channel, result),
        Event::SubSessionReturned {
            spec,
            outcome,
            session,
            record,
            ack,
        } => on_returned(state, spec, outcome, session, record, ack),
        Event::Forgotten { entries } => on_forgotten(state, &entries),
        Event::Shutdown { handing_off } => {
            state.handing_off |= handing_off;
            on_shutdown(state)
        }
    }
}

fn on_received(
    state: &mut AgentState,
    channel: ChannelId,
    incoming: Incoming,
    at: SystemTime,
    host: Option<String>,
) -> Vec<Effect> {
    let key = MessageKey {
        channel: channel.clone(),
        message: incoming.id.clone(),
    };
    if !state.seen.first_time(key) {
        return Vec::new();
    }
    let address = Address {
        channel,
        place: incoming.place,
    };
    let thread = state.threads.intern(address.clone());
    let mut effects = Vec::new();
    if address.channel != state.wiring.app {
        effects.push(Effect::Show(Traffic {
            address: address.clone(),
            who: incoming.sender_name.clone(),
            text: incoming.content.as_str().to_owned(),
        }));
    }
    state.conversation.push(Entry::Heard {
        thread,
        message: Message {
            id: incoming.id,
            address,
            sender: Sender {
                id: incoming.sender_id,
                name: incoming.sender_name,
                role: Role::Owner,
            },
            content: incoming.content,
            audience: Some(incoming.audience),
            at: Some(at),
            pc: incoming.pc,
            host,
        },
    });
    effects.extend(absorb(state, Arrival::Interrupts));
    effects
}

fn on_forgotten(state: &mut AgentState, entries: &[Entry]) -> Vec<Effect> {
    let mut first: Option<usize> = None;
    for forgotten in entries {
        let Some(index) = state
            .conversation
            .iter()
            .position(|entry| entry.is_same(forgotten))
        else {
            continue;
        };
        remove(state, index);
        first = Some(first.map_or(index, |first| first.min(index)));
    }
    let Some(first) = first else {
        return Vec::new();
    };
    state.summarizing = Summarizing::Idle;
    for index in (first..state.conversation.len()).rev() {
        if matches!(state.conversation[index], Entry::Summarized { .. }) {
            remove(state, index);
        }
    }
    call_over(state)
}

fn remove(state: &mut AgentState, index: usize) {
    state.conversation.remove(index);
    for entry in &mut state.conversation[index..] {
        if let Entry::Acted { answered, .. } = entry
            && *answered > index
        {
            *answered -= 1;
        }
    }
    if let Phase::Thinking { answered, .. } | Phase::Replied { answered, .. } = &mut state.phase
        && *answered > index
    {
        *answered -= 1;
    }
}

fn on_model_done(
    state: &mut AgentState,
    call: CallId,
    result: Result<ModelReply, ModelError>,
    holds_words: bool,
) -> Vec<Effect> {
    let (after, answered, reminded, gather) = match state.phase {
        Phase::Thinking {
            call: current,
            after,
            answered,
            reminded,
            gather,
        } if current == call => (after, answered, reminded, gather),
        _ => return Vec::new(),
    };
    let reply = Reply {
        result,
        holds_words,
    };
    let Some(gather) = gather else {
        return run_reply(state, reply, after, answered, reminded);
    };
    state.phase = Phase::Replied {
        gather,
        reply: Box::new(reply),
        after,
        answered,
        reminded,
    };
    Vec::new()
}

fn run_reply(
    state: &mut AgentState,
    reply: Reply,
    after: AfterReply,
    answered: usize,
    reminded: bool,
) -> Vec<Effect> {
    let Reply {
        result,
        holds_words,
    } = reply;
    let reply = match result {
        Ok(reply) => reply,
        Err(error) => {
            state.conversation.push(Entry::ModelFailed {
                failure: error.failure,
                detail: error.detail.clone(),
            });
            if after == AfterReply::CallAgain {
                return call_model(state);
            }
            state.phase = Phase::Idle;
            let mut effects = vec![Effect::Failed {
                failure: error.failure,
                detail: error.detail,
                origin: origin(&state.conversation[..answered]),
            }];
            effects.extend(summarize(state, Reason::Full));
            return effects;
        }
    };
    state.conversation.push(Entry::Acted {
        actions: reply.actions.clone(),
        answered,
        trace: reply.trace,
    });
    let (mut effects, waiting, held) = run_actions(state, reply.actions, answered, holds_words);
    if !waiting.is_empty() {
        state.phase = Phase::UsingTools {
            waiting,
            call_again: after == AfterReply::CallAgain,
            held,
            went: true,
            asked: false,
        };
    } else if after == AfterReply::CallAgain {
        effects.extend(call_model(state));
    } else if let Some(text) = reply
        .unsent
        .filter(|text| !reminded && worth_asking(&state.conversation, text))
    {
        state.conversation.push(Entry::Unsent { text });
        let called = call_model(state);
        if let Phase::Thinking { reminded, .. } = &mut state.phase {
            *reminded = true;
        }
        effects.extend(called);
    } else {
        state.phase = Phase::Idle;
        effects.extend(summarize(state, Reason::Full));
    }
    effects
}

fn worth_asking(conversation: &[Entry], text: &str) -> bool {
    if !text.chars().any(char::is_alphanumeric) {
        return false;
    }
    let mut said = conversation
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry, Entry::Heard { .. }))
        .filter_map(|entry| match entry {
            Entry::Acted { actions, .. } => Some(actions),
            _ => None,
        })
        .flatten();
    !said.any(
        |action| matches!(action, Action::Say { content, .. } if content.as_str().contains(text)),
    )
}

fn on_retry(state: &mut AgentState) -> Vec<Effect> {
    if !matches!(state.phase, Phase::Idle) || !retryable(&state.conversation) {
        return Vec::new();
    }
    std::iter::once(Effect::Retried)
        .chain(call_model(state))
        .collect()
}

fn on_resumed(state: &mut AgentState) -> Vec<Effect> {
    if !matches!(state.phase, Phase::Idle) || !owed(&state.conversation) {
        return Vec::new();
    }
    call_model(state)
}

fn owed(conversation: &[Entry]) -> bool {
    conversation
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Heard { .. } => Some(true),
            Entry::Acted { .. } | Entry::ModelFailed { .. } | Entry::Unsent { .. } => Some(false),
            _ => None,
        })
        .unwrap_or(false)
}

fn retryable(conversation: &[Entry]) -> bool {
    conversation
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Heard { .. } | Entry::Acted { .. } => Some(false),
            Entry::ModelFailed { .. } => Some(true),
            _ => None,
        })
        .unwrap_or(false)
}

fn on_gathered(state: &mut AgentState, gather: GatherId) -> Vec<Effect> {
    match &mut state.phase {
        Phase::Thinking { gather: waited, .. } if *waited == Some(gather) => {
            *waited = None;
            Vec::new()
        }
        Phase::Replied {
            gather: current, ..
        } if *current == gather => match mem::replace(&mut state.phase, Phase::Idle) {
            Phase::Replied {
                reply,
                after,
                answered,
                reminded,
                ..
            } => run_reply(state, *reply, after, answered, reminded),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn on_quiet(state: &mut AgentState) -> Vec<Effect> {
    if !matches!(state.phase, Phase::Idle) || !matches!(state.summarizing, Summarizing::Idle) {
        return Vec::new();
    }
    summarize(state, Reason::Quiet).into_iter().collect()
}

fn summarize(state: &mut AgentState, reason: Reason) -> Option<Effect> {
    let plan = plan(&state.conversation, state.room, reason)?;
    match state.summarizing {
        Summarizing::Idle => {}
        Summarizing::Failed { weight } if plan.weight >= weight + state.room.step() => {}
        Summarizing::Running { .. } | Summarizing::Failed { .. } => return None,
    }
    let summary = state.ids.next_summary();
    let branch =
        (carried(&state.conversation, state.room).start <= plan.covered.start).then(|| Branch {
            request: ModelRequest {
                conversation: state.conversation.clone(),
                tools: Vec::new(),
                context: None,
                attached: Vec::new(),
                time_zone: None,
            },
            kept: plan.kept.clone(),
        });
    state.summarizing = Summarizing::Running {
        summary,
        kept: plan.kept,
        reason,
    };
    Some(Effect::Summarize {
        summary,
        request: SummaryRequest {
            previous: plan.previous,
            conversation: state.conversation[plan.covered].to_vec(),
            time_zone: None,
            branch,
        },
    })
}

fn on_summary_done(state: &mut AgentState, summary: SummaryId, result: Result<String, ModelError>) {
    match &state.summarizing {
        Summarizing::Running {
            summary: current, ..
        } if *current == summary => {}
        _ => return,
    }
    let Summarizing::Running { kept, .. } = mem::replace(&mut state.summarizing, Summarizing::Idle)
    else {
        return;
    };
    match result {
        Ok(text) => state.conversation.push(Entry::Summarized { kept, text }),
        Err(_) => {
            if let Some(plan) = plan(&state.conversation, state.room, Reason::Full) {
                state.summarizing = Summarizing::Failed {
                    weight: plan.weight,
                };
            }
        }
    }
}

fn on_tool_done(
    state: &mut AgentState,
    run: ToolRunId,
    result: Result<ToolOutput, ToolError>,
    asked_owner: bool,
) -> Vec<Effect> {
    let failed = result.is_err();
    let (waiting, using) = match &mut state.phase {
        Phase::UsingTools {
            waiting,
            call_again,
            went,
            asked,
            ..
        } => (waiting, Some((call_again, went, asked))),
        Phase::Stopping { waiting } => (waiting, None),
        Phase::Idle | Phase::Thinking { .. } | Phase::Replied { .. } => return Vec::new(),
    };
    let Some(call) = waiting.remove(&run) else {
        return Vec::new();
    };
    if let Some((call_again, went, asked)) = using {
        *call_again |= !asked_owner;
        *went &= !failed;
        *asked |= asked_owner;
    }
    let done = waiting.is_empty();
    state
        .conversation
        .push(Entry::ToolReturned { call, result });
    if !done {
        return Vec::new();
    }
    let mut effects = match &mut state.phase {
        Phase::UsingTools {
            held, went, asked, ..
        } => {
            let held = mem::take(held);
            let went = match (*went, *asked) {
                (false, _) => Err(FAILED),
                (true, true) => Err(ASKED),
                (true, false) => Ok(()),
            };
            settle(state, held, went)
        }
        _ => Vec::new(),
    };
    match &state.phase {
        Phase::UsingTools {
            call_again: true, ..
        } => effects.extend(call_model(state)),
        Phase::UsingTools { .. } => {
            state.phase = Phase::Idle;
            effects.extend(summarize(state, Reason::Full));
        }
        Phase::Stopping { .. } => effects.push(stop(state)),
        _ => {}
    }
    effects
}

const FAILED: &str = "held back until the calls beside it were done, and one failed, so it may \
                      not be true";
const ASKED: &str = "held back until the calls beside it were done, and one waits for the \
                     owner's answer on a card, so it may not be true yet";
const STOPPED: &str = "held back until the calls beside it were done, and dotori stopped first";

fn settle(state: &mut AgentState, held: Vec<Action>, went: Result<(), &str>) -> Vec<Effect> {
    let mut effects = Vec::new();
    for action in held {
        let Action::Say {
            thread,
            content,
            privately,
        } = action
        else {
            continue;
        };
        match went {
            Ok(()) => say(state, thread, content, privately, &mut effects),
            Err(detail) => state.conversation.push(Entry::DeliveryFailed {
                thread,
                text: content.as_str().to_owned(),
                detail: detail.to_owned(),
            }),
        }
    }
    effects
}

fn stop(state: &mut AgentState) -> Effect {
    if state.handing_off {
        state.sub_sessions.clear();
        return Effect::Stop;
    }
    let mut stopped: Vec<(SubSessionId, SubSessionSpec)> = state.sub_sessions.drain().collect();
    stopped.sort_by_key(|(id, _)| *id);
    for (_, spec) in stopped {
        state.conversation.push(Entry::SubSessionReturned {
            spec,
            outcome: SubSessionOutcome::Failed(String::from(
                "stopped: the main session stopped running on this PC",
            )),
            session: None,
        });
    }
    Effect::Stop
}

fn on_shutdown(state: &mut AgentState) -> Vec<Effect> {
    let mut effects = Vec::new();
    let waiting = match mem::replace(&mut state.phase, Phase::Idle) {
        Phase::Idle | Phase::Replied { .. } => HashMap::new(),
        Phase::Thinking { call, .. } => {
            effects.push(Effect::CancelModel(call));
            HashMap::new()
        }
        Phase::UsingTools { waiting, held, .. } => {
            settle(state, held, Err(STOPPED));
            waiting
        }
        stopping @ Phase::Stopping { .. } => {
            state.phase = stopping;
            return Vec::new();
        }
    };
    if waiting.is_empty() {
        effects.push(stop(state));
    }
    state.phase = Phase::Stopping { waiting };
    effects
}

fn absorb(state: &mut AgentState, arrival: Arrival) -> Vec<Effect> {
    match (&mut state.phase, arrival) {
        (Phase::Idle, Arrival::Joins) => call_model(state),
        (Phase::Idle | Phase::Replied { .. }, Arrival::Interrupts) => call_and_gather(state),
        (Phase::Thinking { call, .. }, Arrival::Interrupts) => {
            let mut effects = vec![Effect::CancelModel(*call)];
            effects.extend(call_and_gather(state));
            effects
        }
        (
            Phase::Thinking {
                gather: Some(_), ..
            }
            | Phase::Replied { .. },
            Arrival::Joins,
        ) => call_over(state),
        (Phase::Thinking { after, .. }, Arrival::Joins) => {
            *after = AfterReply::CallAgain;
            Vec::new()
        }
        (Phase::UsingTools { call_again, .. }, _) => {
            *call_again = true;
            Vec::new()
        }
        (Phase::Stopping { .. }, _) => Vec::new(),
    }
}

fn destination(state: &AgentState, thread: ThreadRef, privately: bool) -> Option<Address> {
    let address = state.threads.resolve(thread)?;
    if !privately {
        return Some(address.clone());
    }
    let place = state.wiring.private.get(&address.channel)?;
    Some(Address {
        channel: address.channel.clone(),
        place: place.clone(),
    })
}

fn run_actions(
    state: &mut AgentState,
    actions: Vec<Action>,
    answered: usize,
    hold: bool,
) -> (Vec<Effect>, HashMap<ToolRunId, ToolCallId>, Vec<Action>) {
    let origin = origin(&state.conversation[..answered]);
    let mut effects = Vec::new();
    let mut waiting = HashMap::new();
    let mut held = Vec::new();
    for action in actions {
        match action {
            said @ Action::Say { .. } if hold => held.push(said),
            Action::Say {
                thread,
                content,
                privately,
            } => say(state, thread, content, privately, &mut effects),
            Action::UseTool(call) => {
                let run = state.ids.next_tool_run();
                waiting.insert(run, call.id.clone());
                effects.push(Effect::RunTool {
                    run,
                    call,
                    origin: origin.clone(),
                });
            }
            Action::Delegate(spec) => {
                let sub_session = state.ids.next_sub_session();
                state.sub_sessions.insert(sub_session, spec.clone());
                effects.push(Effect::SpawnSubSession {
                    sub_session,
                    spec,
                    origin: origin.clone(),
                });
            }
        }
    }
    (effects, waiting, held)
}

fn say(
    state: &mut AgentState,
    thread: ThreadRef,
    content: Content,
    privately: bool,
    effects: &mut Vec<Effect>,
) {
    match destination(state, thread, privately) {
        Some(to) if to.channel == state.wiring.app => effects.push(Effect::Deliver {
            thread,
            to,
            content,
        }),
        Some(to) => {
            let (text, files) = content.split();
            effects.extend(
                text.into_iter()
                    .chain(files)
                    .map(|content| Effect::Deliver {
                        thread,
                        to: to.clone(),
                        content,
                    }),
            );
        }
        None => state.conversation.push(Entry::Refused(Action::Say {
            thread,
            content,
            privately,
        })),
    }
}

fn origin(seen: &[Entry]) -> Option<Origin> {
    for entry in seen.iter().rev() {
        match entry {
            Entry::Heard { message, .. } => {
                return Some(Origin {
                    address: message.address.clone(),
                    owner: message.sender.name.clone(),
                    audience: message.audience.clone(),
                });
            }
            Entry::SubSessionReturned { .. } => return None,
            _ => {}
        }
    }
    None
}

fn call_and_gather(state: &mut AgentState) -> Vec<Effect> {
    let gather = state.ids.next_gather();
    let mut effects = vec![Effect::Gather(gather)];
    effects.extend(call(state, Some(gather)));
    effects
}

fn call_over(state: &mut AgentState) -> Vec<Effect> {
    match state.phase {
        Phase::Thinking {
            call: dropped,
            gather: Some(gather),
            ..
        } => {
            let mut effects = vec![Effect::CancelModel(dropped)];
            effects.extend(call(state, Some(gather)));
            effects
        }
        Phase::Replied { gather, .. } => call(state, Some(gather)),
        _ => Vec::new(),
    }
}

fn call_model(state: &mut AgentState) -> Vec<Effect> {
    call(state, None)
}

fn call(state: &mut AgentState, gather: Option<GatherId>) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let Summarizing::Running {
        summary,
        reason: Reason::Quiet,
        ..
    } = state.summarizing
    {
        state.summarizing = Summarizing::Idle;
        effects.push(Effect::CancelSummary(summary));
    }
    let call = state.ids.next_call();
    state.phase = Phase::Thinking {
        call,
        after: AfterReply::Finish,
        answered: state.conversation.len(),
        reminded: false,
        gather,
    };
    effects.push(Effect::CallModel {
        call,
        conversation: state.conversation.clone(),
        gather,
    });
    effects
}

mod deliveries;
mod sub_sessions;

use deliveries::on_channel_ended;
use deliveries::on_delivery_done;
use sub_sessions::on_returned;
use sub_sessions::on_sub_session_done;

#[cfg(test)]
#[path = "step.test.rs"]
mod tests;
