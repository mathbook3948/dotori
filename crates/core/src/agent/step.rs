use std::collections::HashMap;
use std::mem;
use std::time::SystemTime;

use crate::agent::cut::HELD_AT_STOP;
use crate::agent::cut::STOPS_DOTORI;
use crate::agent::cut::last_result;
use crate::agent::cut::left_running;
use crate::agent::cut::still_unknown;
use crate::agent::cut::stops_dotori;
use crate::agent::effect::Effect;
use crate::agent::event::Beside;
use crate::agent::event::Event;
use crate::agent::ids::CallId;
use crate::agent::ids::GatherId;
use crate::agent::ids::SubSessionId;
use crate::agent::ids::SummaryId;
use crate::agent::ids::ToolRunId;
use crate::agent::state::AfterReply;
use crate::agent::state::AgentState;
use crate::agent::state::Arrival;
use crate::agent::state::CheckIn;
use crate::agent::state::MessageKey;
use crate::agent::state::Phase;
use crate::agent::state::Reply;
use crate::agent::state::Summarizing;
use crate::agent::unsent::ASKED;
use crate::agent::unsent::FAILED;
use crate::agent::unsent::REPEATED;
use crate::agent::unsent::RETOLD;
use crate::carried::Reason;
use crate::carried::Room;
use crate::carried::carried;
use crate::carried::lately;
use crate::carried::plan;
use crate::channel::Traffic;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::MessageRef;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::llm::Branch;
use crate::llm::Failure;
use crate::llm::ModelError;
use crate::llm::ModelReply;
use crate::llm::ModelRequest;
use crate::llm::SummaryRequest;
use crate::llm::Unsent;
use crate::message::Address;
use crate::message::CHECK_IN;
use crate::message::Content;
use crate::message::Incoming;
use crate::message::Message;
use crate::message::Role;
use crate::message::Sender;
use crate::message::TOPIC;
use crate::sub_session::CUT_OFF;
use crate::sub_session::ResultFiles;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;
use crate::sub_session::open_jobs;
use crate::tool::Origin;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;

use crate::agent::state::TopicState;

const MOST_TIMES_GOING_ON: usize = 8;

/// The whole agent behavior as a pure transition. No I/O, no clock, no tasks.
/// A stale or duplicate result matches no id and is ignored.
pub(crate) fn step(state: &mut AgentState, event: Event) -> Vec<Effect> {
    let effects = take(state, event);
    settled(state);
    effects
}

fn take(state: &mut AgentState, event: Event) -> Vec<Effect> {
    match event {
        Event::Received {
            channel,
            incoming,
            at,
            host,
        } => on_received(state, channel, incoming, at, host),
        Event::CheckIn {
            channel,
            incoming,
            at,
            host,
            ack,
        } => on_check_in(state, channel, incoming, at, host, ack),
        Event::ModelDone {
            call,
            result,
            beside,
        } => on_model_done(state, call, result, beside),
        Event::Gathered(gather) => on_gathered(state, gather),
        Event::Retry { topic } => on_retry(state, &topic),
        Event::Resumed { owed } => on_resumed(state, owed),
        Event::Quiet { topic } => on_quiet(state, &topic),
        Event::SummaryDone { summary, result } => {
            on_summary_done(state, summary, result);
            Vec::new()
        }
        Event::ToolDone {
            run,
            result,
            asked_owner,
        } => on_tool_done(state, run, result, asked_owner),
        Event::SubSessionDone { sub_session, reply } => {
            on_sub_session_done(state, sub_session, reply)
        }
        Event::DeliveryDone {
            topic,
            thread,
            place,
            text,
            files,
            before_card,
            result,
        } => on_delivery_done(
            state,
            topic,
            Delivered {
                thread,
                place,
                text,
                files,
                before_card,
            },
            result,
        ),
        Event::ChannelEnded { channel, result } => on_channel_ended(state, channel, result),
        Event::SubSessionReturned {
            spec,
            reply,
            record,
            ack,
        } => on_returned(state, spec, reply, record, ack),
        Event::SubSessionAway { spec, pc } => on_away(state, spec, pc),
        Event::ReturnedLate {
            topic,
            call,
            result,
            record,
            ack,
        } => {
            let taken = on_returned_late(state, &topic, call, result, record);
            let acknowledged = ack.map(|ack| Effect::Acknowledge(ack, taken.is_some()));
            acknowledged
                .into_iter()
                .chain(taken.into_iter().flatten())
                .collect()
        }
        Event::TakenOver { left, ack } => on_taken_over(state, left, ack),
        Event::OpenJobs { ask } => {
            let conversations = state.topics.values().map(|ts| ts.conversation.as_slice());
            vec![Effect::TellOpenJobs(
                ask,
                conversations.flat_map(open_jobs).collect(),
            )]
        }
        Event::Forgotten { entries } => on_forgotten(state, &entries),
        Event::AttachmentErased { messages } => on_attachment_erased(state, &messages),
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
    let topic = incoming.topic;
    let address = Address {
        channel,
        place: incoming.place,
    };
    let role = Role::on(&address.channel);
    let mut effects = match (&topic, role) {
        (None, _) | (_, Role::Owner) => give_way(state, &topic),
        _ => Vec::new(),
    };
    let app = state.wiring.app.clone();
    let ts = state.topic_mut(&topic);
    let thread = ts.threads.intern(address.clone());
    if address.channel != app {
        effects.push(Effect::Show(Traffic {
            topic: topic.clone(),
            address: address.clone(),
            who: incoming.sender_name.clone(),
            text: incoming.content.as_str().to_owned(),
            files: incoming.content.traffic_files(&address.channel),
            before_card: false,
        }));
    }
    ts.conversation.push(Entry::Heard {
        thread,
        message: Message {
            id: incoming.id,
            address,
            sender: Sender {
                id: incoming.sender_id,
                name: incoming.sender_name,
                role,
            },
            content: incoming.content,
            audience: Some(incoming.audience),
            at: Some(at),
            pc: incoming.pc,
            host,
        },
    });
    effects.extend(absorb(state, &topic, Arrival::Interrupts));
    effects
}

fn on_forgotten(state: &mut AgentState, entries: &[Entry]) -> Vec<Effect> {
    let mut effects = give_up_looking(state);
    let topics: Vec<Option<String>> = state.topics.keys().cloned().collect();
    for topic in topics {
        let mut first: Option<usize> = None;
        let ts = state.topic_mut(&topic);
        for forgotten in entries {
            let Some(index) = ts
                .conversation
                .iter()
                .position(|entry| entry.is_same(forgotten))
            else {
                continue;
            };
            remove(ts, index);
            first = Some(first.map_or(index, |first| first.min(index)));
        }
        let Some(first) = first else {
            continue;
        };
        drop_summaries(ts, first);
        effects.extend(call_over(state, &topic));
    }
    effects
}

fn on_attachment_erased(state: &mut AgentState, messages: &[MessageRef]) -> Vec<Effect> {
    let topics: Vec<Option<String>> = state.topics.keys().cloned().collect();
    let mut effects = Vec::new();
    for topic in topics {
        let ts = state.topic_mut(&topic);
        let Some(first) = ts.conversation.iter().position(|entry| {
            matches!(entry, Entry::Heard { message, .. }
                if messages.contains(&MessageRef::of(message)))
        }) else {
            continue;
        };
        drop_summaries(ts, first);
        effects.extend(call_over(state, &topic));
    }
    effects
}

fn drop_summaries(ts: &mut TopicState, from: usize) {
    ts.summarizing = Summarizing::Idle;
    for index in (from..ts.conversation.len()).rev() {
        if matches!(ts.conversation[index], Entry::Summarized { .. }) {
            remove(ts, index);
        }
    }
}

fn remove(ts: &mut TopicState, index: usize) {
    ts.conversation.remove(index);
    if ts.flushed > index {
        ts.flushed -= 1;
    }
    if let Some(CheckIn::Looking { start, .. } | CheckIn::Acting { start }) = &mut ts.check_in
        && *start > index
    {
        *start -= 1;
    }
    if ts.settled > index {
        ts.settled -= 1;
    }
    for entry in &mut ts.conversation[index..] {
        if let Entry::Acted { answered, .. } = entry
            && *answered > index
        {
            *answered -= 1;
        }
    }
    if let Phase::Thinking { answered, .. } | Phase::Replied { answered, .. } = &mut ts.phase
        && *answered > index
    {
        *answered -= 1;
    }
}

fn on_model_done(
    state: &mut AgentState,
    call: CallId,
    result: Result<ModelReply, ModelError>,
    beside: Beside,
) -> Vec<Effect> {
    let Some(topic) = state.calls.remove(&call) else {
        return Vec::new();
    };
    let (after, answered, reminded, gather) = match state.topic(&topic).map(|ts| &ts.phase) {
        Some(Phase::Thinking {
            call: current,
            after,
            answered,
            reminded,
            gather,
        }) if *current == call => (*after, *answered, *reminded, *gather),
        _ => return Vec::new(),
    };
    let reply = Reply { result, beside };
    let Some(gather) = gather else {
        return run_reply(state, &topic, reply, after, answered, reminded);
    };
    state.topic_mut(&topic).phase = Phase::Replied {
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
    topic: &Option<String>,
    reply: Reply,
    after: AfterReply,
    answered: usize,
    reminded: bool,
) -> Vec<Effect> {
    let Reply { result, beside } = reply;
    let mut reply = match result {
        Ok(reply) => reply,
        Err(_) if state.topic_mut(topic).looking() => return give_up_looking(state),
        Err(error) => {
            let ts = state.topic_mut(topic);
            ts.conversation.push(Entry::ModelFailed {
                failure: error.failure,
                detail: error.detail.clone(),
            });
            if after == AfterReply::CallAgain {
                return call_model(state, topic);
            }
            ts.phase = Phase::Idle;
            if ts.check_in.is_some() {
                return summarize(state, topic, Reason::Full).into_iter().collect();
            }
            let origin = Origin::of(&ts.conversation[..answered]);
            let mut effects = vec![Effect::Failed {
                topic: topic.clone(),
                failure: error.failure,
                detail: error.detail,
                origin,
            }];
            effects.extend(summarize(state, topic, Reason::Full));
            return effects;
        }
    };
    let acted = beside.acts.then(|| now_acting(state.topic_mut(topic)));
    for action in &mut reply.actions {
        if let Action::Delegate(spec) = action {
            spec.topic = topic.clone();
        }
    }
    let calls = reply
        .actions
        .iter()
        .any(|action| action.tool_call().is_some());
    let conversation = &state.topic_mut(topic).conversation;
    let repeats = only_repeats(conversation, &reply.actions);
    let more = reply.more && !calls && !repeats && !went_on_enough_since_it_heard(conversation);
    state.topic_mut(topic).conversation.push(Entry::Acted {
        actions: reply.actions.clone(),
        answered,
        trace: reply.trace,
        more,
    });
    if repeats {
        let held = mem::take(&mut reply.actions);
        settle(state, topic, held, Err(REPEATED));
    }
    let (ran, waiting, held) = run_actions(state, topic, reply.actions, answered, beside);
    let mut effects: Vec<Effect> = acted.flatten().into_iter().chain(ran).collect();
    if !waiting.is_empty() {
        state.topic_mut(topic).phase = Phase::UsingTools {
            waiting,
            call_again: after == AfterReply::CallAgain,
            held,
            went: true,
            asked: false,
        };
    } else if after == AfterReply::CallAgain
        || more
        || held_back(&state.topic_mut(topic).conversation)
    {
        effects.extend(call_model(state, topic));
    } else if let Some(text) = reply
        .unsent
        .filter(|unsent| {
            let ts = state.topic_mut(topic);
            !reminded
                && !(unsent.ended && ts.looking())
                && worth_asking(topic, &ts.conversation, unsent)
        })
        .map(|unsent| unsent.text)
    {
        state
            .topic_mut(topic)
            .conversation
            .push(Entry::Unsent { text });
        let called = call_model(state, topic);
        if let Phase::Thinking { reminded, .. } = &mut state.topic_mut(topic).phase {
            *reminded = true;
        }
        effects.extend(called);
    } else if state.topic_mut(topic).looking() {
        effects.extend(nothing_came_of_it(state));
    } else {
        state.topic_mut(topic).phase = Phase::Idle;
        effects.extend(summarize(state, topic, Reason::Full));
    }
    effects
}

fn went_on_enough_since_it_heard(conversation: &[Entry]) -> bool {
    conversation
        .iter()
        .rev()
        .take_while(|entry| {
            !matches!(
                entry,
                Entry::Heard { .. }
                    | Entry::ToolReturned { .. }
                    | Entry::SubSessionReturned { .. }
                    | Entry::SubSessionAway { .. }
            )
        })
        .filter(|entry| matches!(entry, Entry::Acted { more: true, .. }))
        .count()
        >= MOST_TIMES_GOING_ON
}

fn only_repeats(conversation: &[Entry], actions: &[Action]) -> bool {
    let going_on = conversation
        .iter()
        .rev()
        .find(|entry| matches!(entry, Entry::Acted { .. } | Entry::Heard { .. }))
        .is_some_and(|entry| matches!(entry, Entry::Acted { more: true, .. }));
    going_on
        && !actions.is_empty()
        && actions.iter().all(|action| {
            matches!(action, Action::Say { .. })
                && said_since_it_heard(conversation).any(|earlier| earlier == action)
        })
}

fn worth_asking(topic: &Option<String>, conversation: &[Entry], unsent: &Unsent) -> bool {
    let text = unsent.text.as_str();
    if !text.chars().any(char::is_alphanumeric) {
        return false;
    }
    if unsent.ended && !owes_words(topic, conversation) {
        return false;
    }
    !said_since_it_heard(conversation).any(
        |action| matches!(action, Action::Say { content, .. } if content.as_str().contains(text)),
    )
}

fn owes_words(topic: &Option<String>, conversation: &[Entry]) -> bool {
    conversation
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Acted { actions, .. } => actions
                .iter()
                .any(|action| matches!(action, Action::Say { .. }))
                .then_some(false),
            Entry::Heard { message, .. } => {
                let already_shown = topic.is_none() && message.address.is_answer();
                Some(!already_shown)
            }
            Entry::DeliveryFailed { detail, .. } if detail == RETOLD || detail == REPEATED => {
                Some(false)
            }
            Entry::ToolReturned { .. }
            | Entry::SubSessionReturned { .. }
            | Entry::SubSessionAway { .. }
            | Entry::Refused(_)
            | Entry::DeliveryFailed { .. }
            | Entry::ModelFailed { .. }
            | Entry::ChannelEnded { .. } => Some(true),
            Entry::Unsent { .. }
            | Entry::Summarized { .. }
            | Entry::Card(_)
            | Entry::Recalled { .. } => None,
        })
        .unwrap_or(false)
}

fn said_since_it_heard(conversation: &[Entry]) -> impl Iterator<Item = &Action> {
    conversation
        .iter()
        .rev()
        .take_while(|entry| !matches!(entry, Entry::Heard { .. }))
        .filter_map(|entry| match entry {
            Entry::Acted { actions, .. } => Some(actions),
            _ => None,
        })
        .flatten()
}

fn on_retry(state: &mut AgentState, topic: &Option<String>) -> Vec<Effect> {
    let Some(ts) = state.topic(topic) else {
        return Vec::new();
    };
    if !matches!(ts.phase, Phase::Idle) || !retryable(&ts.conversation) {
        return Vec::new();
    }
    std::iter::once(Effect::Retried {
        topic: topic.clone(),
    })
    .chain(call_model(state, topic))
    .collect()
}

fn on_resumed(state: &mut AgentState, owed: Vec<Option<String>>) -> Vec<Effect> {
    let topics: Vec<Option<String>> = state.topics.keys().cloned().collect();
    let mut effects: Vec<Effect> = topics
        .iter()
        .flat_map(|topic| await_ends(state, topic))
        .collect();
    for topic in owed {
        let ts = state.topic_mut(&topic);
        if !matches!(ts.phase, Phase::Idle) {
            continue;
        }
        if !stops_dotori(&ts.conversation) {
            effects.extend(call_model(state, &topic));
            continue;
        }
        let failure = Failure::Unfinished;
        let detail = String::from(STOPS_DOTORI);
        ts.conversation.push(Entry::ModelFailed {
            failure,
            detail: detail.clone(),
        });
        let origin = Origin::of(&ts.conversation);
        effects.push(Effect::Failed {
            topic,
            failure,
            detail,
            origin,
        });
    }
    effects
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
    let Some(topic) = state.gathers.remove(&gather) else {
        return Vec::new();
    };
    let ts = state.topic_mut(&topic);
    match &mut ts.phase {
        Phase::Thinking { gather: waited, .. } if *waited == Some(gather) => {
            *waited = None;
            Vec::new()
        }
        Phase::Replied {
            gather: current, ..
        } if *current == gather => match mem::replace(&mut ts.phase, Phase::Idle) {
            Phase::Replied {
                reply,
                after,
                answered,
                reminded,
                ..
            } => run_reply(state, &topic, *reply, after, answered, reminded),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn on_quiet(state: &mut AgentState, topic: &Option<String>) -> Vec<Effect> {
    let Some(ts) = state.topic(topic) else {
        return Vec::new();
    };
    if !matches!(ts.phase, Phase::Idle) || !matches!(ts.summarizing, Summarizing::Idle) {
        return Vec::new();
    }
    summarize(state, topic, Reason::Quiet).into_iter().collect()
}

fn summarize(state: &mut AgentState, topic: &Option<String>, reason: Reason) -> Option<Effect> {
    let room = state.room;
    let plan = {
        let ts = state.topic(topic)?;
        let plan = plan(&ts.conversation, room, reason)?;
        match ts.summarizing {
            Summarizing::Idle => {}
            Summarizing::Failed { weight } if plan.weight >= weight + room.step() => {}
            Summarizing::Running { .. } | Summarizing::Failed { .. } => return None,
        }
        plan
    };
    let summary = state.ids.next_summary();
    state.summaries.insert(summary, topic.clone());
    let ts = state.topic_mut(topic);
    let branch = (carried(&ts.conversation, room).start <= plan.covered.start).then(|| Branch {
        request: ModelRequest {
            conversation: ts.conversation.clone(),
            tools: Vec::new(),
            context: None,
            attached: Vec::new(),
            time_zone: None,
            topic: topic.clone(),
            files: crate::llm::FilesHere::default(),
        },
        kept: plan.kept.clone(),
    });
    ts.summarizing = Summarizing::Running {
        summary,
        kept: plan.kept,
        reason,
    };
    Some(Effect::Summarize {
        summary,
        request: SummaryRequest {
            previous: plan.previous,
            conversation: ts.conversation[plan.covered].to_vec(),
            time_zone: None,
            branch,
        },
    })
}

fn on_summary_done(state: &mut AgentState, summary: SummaryId, result: Result<String, ModelError>) {
    let Some(topic) = state.summaries.remove(&summary) else {
        return;
    };
    let room = state.room;
    let ts = state.topic_mut(&topic);
    match &ts.summarizing {
        Summarizing::Running {
            summary: current, ..
        } if *current == summary => {}
        _ => return,
    }
    let Summarizing::Running { kept, .. } = mem::replace(&mut ts.summarizing, Summarizing::Idle)
    else {
        return;
    };
    match result {
        Ok(text) => ts.conversation.push(Entry::Summarized { kept, text }),
        Err(_) => {
            if let Some(plan) = plan(&ts.conversation, room, Reason::Full) {
                ts.summarizing = Summarizing::Failed {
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
    let Some(topic) = state.tools.remove(&run) else {
        return Vec::new();
    };
    if let Some(call) = state.topic_mut(&topic).running_beside.remove(&run) {
        return on_ended_beside(state, &topic, call, result, asked_owner);
    }
    let failed = result.is_err();
    let done = {
        let ts = state.topic_mut(&topic);
        let (waiting, using) = match &mut ts.phase {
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
        ts.conversation.push(Entry::ToolReturned { call, result });
        done
    };
    let mut effects = await_ends(state, &topic);
    if !done {
        return effects;
    }
    effects.extend(match &mut state.topic_mut(&topic).phase {
        Phase::UsingTools {
            held, went, asked, ..
        } => {
            let held = mem::take(held);
            let went = match (*went, *asked) {
                (false, _) => Err(FAILED),
                (true, true) => Err(ASKED),
                (true, false) => Ok(()),
            };
            settle(state, &topic, held, went)
        }
        _ => Vec::new(),
    });
    match state.topic(&topic).map(|ts| &ts.phase) {
        Some(Phase::UsingTools {
            call_again: true, ..
        }) => effects.extend(call_model(state, &topic)),
        Some(Phase::UsingTools { .. }) => {
            state.topic_mut(&topic).phase = Phase::Idle;
            effects.extend(summarize(state, &topic, Reason::Full));
        }
        _ => {}
    }
    effects
}

fn on_returned_late(
    state: &mut AgentState,
    topic: &Option<String>,
    call: ToolCallId,
    result: Result<ToolOutput, ToolError>,
    record: bool,
) -> Option<Vec<Effect>> {
    if !state.topic(topic).is_some_and(|ts| {
        still_unknown(&ts.conversation, &call)
            && last_result(&ts.conversation, &call) != Some(&result)
    }) {
        return None;
    }
    let mut effects = match topic {
        None => give_up_looking(state),
        Some(_) => Vec::new(),
    };
    let ts = state.topic_mut(topic);
    ts.awaited.remove(&call);
    ts.conversation.push(Entry::ToolReturned { call, result });
    if !record {
        ts.flushed = ts.conversation.len();
    }
    effects.extend(await_ends(state, topic));
    effects.extend(absorb(state, topic, Arrival::Joins));
    Some(effects)
}

fn await_ends(state: &mut AgentState, topic: &Option<String>) -> Vec<Effect> {
    if state.stopping {
        return Vec::new();
    }
    let ts = state.topic_mut(topic);
    left_running(&ts.conversation[ts.settled..])
        .into_iter()
        .filter(|(call, _)| ts.awaited.insert(call.clone()))
        .map(|(call, running)| Effect::AwaitEnd {
            topic: topic.clone(),
            call,
            running,
        })
        .collect()
}

fn settle(
    state: &mut AgentState,
    topic: &Option<String>,
    held: Vec<Action>,
    went: Result<(), &str>,
) -> Vec<Effect> {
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
            Ok(()) => {
                let words = Words {
                    thread,
                    content,
                    privately,
                    before_card: false,
                };
                say(state, topic, words, &mut effects);
            }
            Err(detail) => state
                .topic_mut(topic)
                .conversation
                .push(Entry::DeliveryFailed {
                    thread,
                    text: content.as_str().to_owned(),
                    detail: detail.to_owned(),
                }),
        }
    }
    effects
}

fn stop(state: &mut AgentState) -> Effect {
    state.subs.clear();
    if state.handing_off {
        for ts in state.topics.values_mut() {
            ts.sub_sessions.clear();
        }
        return Effect::Stop;
    }
    for ts in state.topics.values_mut() {
        let mut stopped: Vec<(SubSessionId, SubSessionSpec)> = ts.sub_sessions.drain().collect();
        stopped.sort_by_key(|(id, _)| *id);
        for (_, spec) in stopped {
            ts.conversation.push(Entry::SubSessionReturned {
                spec,
                outcome: SubSessionOutcome::Failed(String::from(CUT_OFF)),
                session: None,
                files: ResultFiles::default(),
                ran: None,
            });
        }
    }
    Effect::Stop
}

fn on_shutdown(state: &mut AgentState) -> Vec<Effect> {
    if state.stopping {
        return Vec::new();
    }
    let mut effects = give_up_looking(state);
    state.stopping = true;
    let topics: Vec<Option<String>> = state.topics.keys().cloned().collect();
    for topic in topics {
        let mut waiting = match mem::replace(&mut state.topic_mut(&topic).phase, Phase::Idle) {
            Phase::Idle | Phase::Replied { .. } => HashMap::new(),
            Phase::Thinking { call, .. } => {
                state.calls.remove(&call);
                effects.push(Effect::CancelModel(call));
                HashMap::new()
            }
            Phase::UsingTools { waiting, held, .. } => {
                settle(state, &topic, held, Err(HELD_AT_STOP));
                waiting
            }
            stopping @ Phase::Stopping { .. } => {
                state.topic_mut(&topic).phase = stopping;
                continue;
            }
        };
        let ts = state.topic_mut(&topic);
        waiting.extend(mem::take(&mut ts.running_beside));
        ts.phase = Phase::Stopping { waiting };
    }
    effects.push(stop(state));
    effects
}

fn absorb(state: &mut AgentState, topic: &Option<String>, arrival: Arrival) -> Vec<Effect> {
    let phase_action = match (&mut state.topic_mut(topic).phase, arrival) {
        (Phase::Idle, Arrival::Joins) => 1,
        (Phase::Idle | Phase::Replied { .. }, Arrival::Interrupts) => 2,
        (Phase::Thinking { call, .. }, Arrival::Interrupts) => {
            let dropped = *call;
            state.calls.remove(&dropped);
            let mut effects = vec![Effect::CancelModel(dropped)];
            effects.extend(call_and_gather(state, topic));
            return effects;
        }
        (
            Phase::Thinking {
                gather: Some(_), ..
            }
            | Phase::Replied { .. },
            Arrival::Joins,
        ) => 3,
        (Phase::Thinking { after, .. }, Arrival::Joins) => {
            *after = AfterReply::CallAgain;
            return Vec::new();
        }
        (Phase::UsingTools { call_again, .. }, _) => {
            *call_again = true;
            return Vec::new();
        }
        (Phase::Stopping { .. }, _) => return Vec::new(),
    };
    match phase_action {
        1 => call_model(state, topic),
        2 => call_and_gather(state, topic),
        _ => call_over(state, topic),
    }
}

fn destination(
    state: &AgentState,
    topic: &Option<String>,
    thread: ThreadRef,
    privately: bool,
) -> Option<Address> {
    let address = state.topic(topic)?.threads.resolve(thread)?;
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
    topic: &Option<String>,
    actions: Vec<Action>,
    answered: usize,
    beside: Beside,
) -> (Vec<Effect>, HashMap<ToolRunId, ToolCallId>, Vec<Action>) {
    let origin = Origin::of(&state.topic_mut(topic).conversation[..answered]);
    let mut effects = Vec::new();
    let mut waiting = HashMap::new();
    let mut held = Vec::new();
    for (n, action) in actions.into_iter().enumerate() {
        match action {
            said @ Action::Say { .. } if beside.holds_from.is_some_and(|from| n >= from) => {
                held.push(said);
            }
            Action::Say {
                thread,
                content,
                privately,
            } => {
                let before_card = beside.card_at.is_some_and(|card| n < card);
                let words = Words {
                    thread,
                    content,
                    privately,
                    before_card,
                };
                say(state, topic, words, &mut effects);
            }
            Action::UseTool(call) => {
                let run = state.ids.next_tool_run();
                state.tools.insert(run, topic.clone());
                waiting.insert(run, call.id.clone());
                effects.push(Effect::RunTool {
                    topic: topic.clone(),
                    run,
                    call,
                    origin: origin.clone(),
                });
            }
            Action::Delegate(spec) => {
                let sub_session = state.ids.next_sub_session();
                state.subs.insert(sub_session, topic.clone());
                state
                    .topic_mut(topic)
                    .sub_sessions
                    .insert(sub_session, spec.clone());
                effects.push(Effect::SpawnSubSession {
                    topic: topic.clone(),
                    sub_session,
                    spec,
                    origin: origin.clone(),
                });
            }
        }
    }
    (effects, waiting, held)
}

struct Words {
    thread: ThreadRef,
    content: Content,
    privately: bool,
    before_card: bool,
}

fn say(state: &mut AgentState, topic: &Option<String>, words: Words, effects: &mut Vec<Effect>) {
    let Words {
        thread,
        content,
        privately,
        before_card,
    } = words;
    let app = state.wiring.app.clone();
    match destination(state, topic, thread, privately) {
        Some(to)
            if topic.is_none()
                && !before_card
                && retells(&state.topic_mut(topic).conversation, &app, &to, &content) =>
        {
            state
                .topic_mut(topic)
                .conversation
                .push(Entry::DeliveryFailed {
                    thread,
                    text: content.as_str().to_owned(),
                    detail: String::from(RETOLD),
                })
        }
        Some(to) if to.channel == app || [TOPIC, CHECK_IN].contains(&to.channel.as_str()) => {
            effects.push(Effect::Deliver {
                topic: topic.clone(),
                thread,
                to,
                content,
                before_card,
            })
        }
        Some(to) => {
            let (text, files) = content.split();
            effects.extend(
                text.into_iter()
                    .chain(files)
                    .map(|content| Effect::Deliver {
                        topic: topic.clone(),
                        thread,
                        to: to.clone(),
                        content,
                        before_card,
                    }),
            );
        }
        None => state
            .topic_mut(topic)
            .conversation
            .push(Entry::Refused(Action::Say {
                thread,
                content,
                privately,
            })),
    }
}

fn call_and_gather(state: &mut AgentState, topic: &Option<String>) -> Vec<Effect> {
    let gather = state.ids.next_gather();
    state.gathers.insert(gather, topic.clone());
    let mut effects = vec![Effect::Gather {
        topic: topic.clone(),
        gather,
    }];
    effects.extend(call(state, topic, Some(gather)));
    effects
}

fn call_over(state: &mut AgentState, topic: &Option<String>) -> Vec<Effect> {
    match state.topic_mut(topic).phase {
        Phase::Thinking {
            call: dropped,
            gather: Some(gather),
            ..
        } => {
            state.calls.remove(&dropped);
            let mut effects = vec![Effect::CancelModel(dropped)];
            effects.extend(call(state, topic, Some(gather)));
            effects
        }
        Phase::Replied { gather, .. } => call(state, topic, Some(gather)),
        _ => Vec::new(),
    }
}

fn call_model(state: &mut AgentState, topic: &Option<String>) -> Vec<Effect> {
    call(state, topic, None)
}

fn call(state: &mut AgentState, topic: &Option<String>, gather: Option<GatherId>) -> Vec<Effect> {
    let mut effects = Vec::new();
    if let Summarizing::Running {
        summary,
        reason: Reason::Quiet,
        ..
    } = state.topic_mut(topic).summarizing
    {
        state.topic_mut(topic).summarizing = Summarizing::Idle;
        state.summaries.remove(&summary);
        effects.push(Effect::CancelSummary(summary));
    }
    let call = state.ids.next_call();
    state.calls.insert(call, topic.clone());
    let room = state.room;
    let ts = state.topic_mut(topic);
    let unasked = ts.unasked_since();
    ts.phase = Phase::Thinking {
        call,
        after: AfterReply::Finish,
        answered: ts.conversation.len(),
        reminded: false,
        gather,
    };
    effects.push(Effect::CallModel {
        topic: topic.clone(),
        call,
        conversation: match unasked {
            Some(since) => lately(&ts.conversation, since, room.at_most(Room::UNASKED)),
            None => ts.conversation.clone(),
        },
        gather,
        apart: unasked.is_some(),
    });
    effects
}

mod check_in;
mod deliveries;
mod left;
mod retold;
mod sub_sessions;

use check_in::give_up_looking;
use check_in::give_way;
use check_in::nothing_came_of_it;
use check_in::now_acting;
use check_in::on_check_in;
use check_in::on_ended_beside;
use check_in::settled;
use deliveries::Delivered;
use deliveries::on_channel_ended;
use deliveries::on_delivery_done;
use left::on_taken_over;
use retold::held_back;
use retold::retells;
use sub_sessions::on_away;
use sub_sessions::on_returned;
use sub_sessions::on_sub_session_done;

#[cfg(test)]
#[path = "step.test.rs"]
mod tests;
