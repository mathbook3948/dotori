//! What the judge is shown of the conversation: what the owner said and which calls were made,
//! the newest first to be kept. Results and other people's words stay out, and of what the
//! assistant wrote only the last message to the owner before they answered and the one they
//! picked to reply to, so a bare "yes" has a meaning. Each line is one JSON object, so nothing
//! inside a line can pass for another one.

use std::collections::HashMap;
use std::collections::HashSet;

use dotori_connectors::channel::DECISION;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::message::Audience;
use dotori_core::message::CHECK_IN;
use dotori_core::message::Message;
use dotori_core::message::Role;
use dotori_core::message::Speaker;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use serde_json::Value;
use serde_json::json;

use crate::confirm;
use crate::greeting::GREETING;
use crate::routines::ROUTINE;
use crate::routines::Ran;
use crate::routines::ran;
use crate::topics;

const SAID_IN_ALL: usize = 24_000;
const SAID_EACH: usize = 6_000;
const OTHERS_IN_ALL: usize = 12_000;
const FILES_EACH: usize = 20;
const PASSED_IN_ALL: usize = 8_000;
const TOLD: usize = 1_500;
const CALLS_IN_ALL: usize = 40_000;
const CALLS_EACH: usize = 4_000;

/// The lines, oldest first, each with the call it tells of, and the conversation that last passed
/// a request on to this one, if any did.
#[derive(Default)]
pub(super) struct History {
    lines: Vec<(Option<ToolCallId>, Value)>,
    passed_by: Option<Option<String>>,
}

impl History {
    /// What `conversation` holds, each job in it as the call `handed` makes of it.
    pub(super) fn of(conversation: &[Entry], handed: &dyn Fn(&SubSessionSpec) -> ToolCall) -> Self {
        let mut outcomes: HashMap<&str, String> = HashMap::new();
        let mut decided: HashMap<String, &'static str> = HashMap::new();
        let owner_only = owner_only_threads(conversation);
        let mut lines = Vec::new();
        let (mut said, mut others, mut called) = (0, 0, 0);
        let mut answered = None;
        let mut passed_by = None;
        for (at, entry) in conversation.iter().enumerate().rev() {
            match entry {
                Entry::Heard { message, .. } if channel(message) == DECISION => {
                    if let Some((_, Some(call))) = confirm::told_about(&message.id) {
                        let declined = message.content.as_str() == confirm::DECLINED;
                        let outcome = if declined {
                            "the owner declined it"
                        } else {
                            "the owner allowed it"
                        };
                        decided.insert(call.as_str().to_owned(), outcome);
                    }
                }
                Entry::Heard { thread, message } => {
                    if passed_by.is_none() {
                        passed_by = requester(message);
                    }
                    let Some(line) = spoken(message) else {
                        continue;
                    };
                    let owner = by_owner(message);
                    let (used, most) = match owner {
                        true => (&mut said, SAID_IN_ALL),
                        false => (&mut others, OTHERS_IN_ALL),
                    };
                    if *used < most {
                        *used += line.to_string().len();
                        lines.push((None, line));
                        if owner {
                            answered = told_before(conversation, at, *thread, &owner_only);
                        }
                    }
                }
                Entry::ToolReturned {
                    call,
                    result: Err(error),
                } => {
                    if let Some(why) = error.detail.strip_prefix(super::STOPPED) {
                        let why = why.split("\n<next>").next().unwrap_or_default();
                        outcomes.insert(call.as_str(), format!("this check stopped it: {why}"));
                    }
                }
                Entry::SubSessionReturned {
                    spec,
                    outcome: SubSessionOutcome::Failed(why),
                    ..
                } => {
                    if let Some(why) = why.strip_prefix(super::HELD_BACK) {
                        outcomes.insert(&spec.id, format!("this check stopped it: {why}"));
                    }
                }
                Entry::ToolReturned {
                    call,
                    result: Ok(output),
                } if confirm::waited(output) => {
                    outcomes.insert(call.as_str(), String::from("it waits for the owner"));
                }
                Entry::Acted { actions, .. } => {
                    if let Some((_, told)) = answered.take_if(|(told_at, _)| *told_at == at) {
                        said += told.to_string().len();
                        lines.push((None, told));
                    }
                    if called >= CALLS_IN_ALL {
                        continue;
                    }
                    for call in calls(actions, handed).iter().rev() {
                        let mut line = made(call);
                        let id = call.id.as_str();
                        let outcome = decided
                            .get(id)
                            .map(|outcome| (*outcome).to_owned())
                            .or_else(|| outcomes.get(id).cloned());
                        if let Some(outcome) = outcome {
                            line["outcome"] = Value::from(outcome);
                        }
                        called += line.to_string().len();
                        lines.push((Some(call.id.clone()), line));
                    }
                }
                _ => {}
            }
        }
        lines.reverse();
        Self { lines, passed_by }
    }

    pub(super) fn acts(&mut self, calls: &[ToolCall]) {
        self.lines
            .extend(calls.iter().map(|call| (Some(call.id.clone()), made(call))));
    }

    /// Every line but the one of the call `under_review`.
    pub(super) fn lines(&self, under_review: &ToolCallId) -> Vec<Value> {
        self.lines
            .iter()
            .filter(|(call, _)| call.as_ref() != Some(under_review))
            .map(|(_, line)| line.clone())
            .collect()
    }

    /// The conversation that last passed a request on to this one, if any did.
    pub(super) fn passed_by(&self) -> Option<&Option<String>> {
        self.passed_by.as_ref()
    }

    /// The last things the owner said here, each with what the assistant told them right before.
    pub(super) fn owner_said(&self) -> Vec<Value> {
        let mut said = 0;
        let mut lines: Vec<Value> = self
            .lines
            .iter()
            .rev()
            .map(|(_, line)| line)
            .filter(|line| line["from"] == "owner" || line.get("assistant_told_owner").is_some())
            .take_while(|line| {
                let fits = said < PASSED_IN_ALL;
                said += line.to_string().len();
                fits
            })
            .cloned()
            .collect();
        lines.reverse();
        lines
    }
}

/// The calls among `actions`, each job as the call `handed` makes of it.
pub(super) fn calls(
    actions: &[Action],
    handed: &dyn Fn(&SubSessionSpec) -> ToolCall,
) -> Vec<ToolCall> {
    actions
        .iter()
        .filter_map(|action| match action {
            Action::UseTool(call) => Some(call.clone()),
            Action::Delegate(spec) => Some(handed(spec)),
            Action::Say { .. } => None,
        })
        .collect()
}

fn requester(message: &Message) -> Option<Option<String>> {
    if channel(message) != topics::TOPIC {
        return None;
    }
    match topics::TopicPlace::parse(message.address.place.as_str()) {
        Some(topics::TopicPlace::Request { from, .. }) => Some(from),
        _ => None,
    }
}

fn channel(message: &Message) -> &str {
    message.address.channel.as_str()
}

fn owner_only_threads(conversation: &[Entry]) -> HashSet<ThreadRef> {
    let (mut all, mut shared) = (HashSet::new(), HashSet::new());
    for entry in conversation {
        if let Entry::Heard { thread, message } = entry {
            all.insert(*thread);
            if channel(message) == topics::TOPIC || message.audience != Some(Audience::Owner) {
                shared.insert(*thread);
            }
        }
    }
    &all - &shared
}

fn told_before(
    conversation: &[Entry],
    answer: usize,
    thread: ThreadRef,
    owner_only: &HashSet<ThreadRef>,
) -> Option<(usize, Value)> {
    let before = &conversation[..answer];
    let since = before
        .iter()
        .rposition(|entry| matches!(entry, Entry::Heard { message, .. } if by_owner(message)))
        .map_or(0, |last| last + 1);
    let said = |read_by_owner: &dyn Fn(ThreadRef, bool) -> bool| {
        before
            .iter()
            .enumerate()
            .skip(since)
            .rev()
            .find_map(|(at, entry)| {
                let Entry::Acted { actions, .. } = entry else {
                    return None;
                };
                if !no_longer_held_back(actions, &before[at..]) {
                    return None;
                }
                let words: Vec<&str> = actions
                    .iter()
                    .filter_map(|action| match action {
                        Action::Say {
                            thread,
                            content,
                            privately,
                        } if read_by_owner(*thread, *privately)
                            && !went_missing(action, &conversation[at + 1..]) =>
                        {
                            Some(content.as_str())
                        }
                        _ => None,
                    })
                    .collect();
                (!words.is_empty()).then(|| {
                    let told = cut(&words.join("\n\n"), TOLD);
                    (at, json!({ "assistant_told_owner": told }))
                })
            })
    };
    said(&|to, privately| to == thread && !privately).or_else(|| {
        owner_only
            .contains(&thread)
            .then(|| said(&|to, privately| privately || owner_only.contains(&to)))
            .flatten()
    })
}

fn no_longer_held_back(actions: &[Action], until_answer: &[Entry]) -> bool {
    actions.iter().filter_map(Action::tool_call).all(|made| {
        until_answer
            .iter()
            .any(|entry| matches!(entry, Entry::ToolReturned { call, .. } if *call == made.id))
    })
}

fn went_missing(said: &Action, after: &[Entry]) -> bool {
    let Action::Say {
        thread, content, ..
    } = said
    else {
        return false;
    };
    after
        .iter()
        .take_while(
            |entry| !matches!(entry, Entry::Acted { actions, .. } if actions.contains(said)),
        )
        .any(|entry| match entry {
            Entry::DeliveryFailed {
                thread: to, text, ..
            } => to == thread && text == content.as_str(),
            Entry::Refused(refused) => refused == said,
            _ => false,
        })
}

fn by_owner(message: &Message) -> bool {
    message.sender.role == Role::Owner
        && ![ROUTINE, topics::TOPIC, DECISION, GREETING].contains(&channel(message))
}

fn spoken(message: &Message) -> Option<Value> {
    let text = message.content.as_str();
    if channel(message) == GREETING {
        return None;
    }
    if channel(message) == ROUTINE {
        return Some(match ran(text) {
            Ran::Task(task) => json!({ "from": "routine", "task": cut(task, SAID_EACH) }),
            Ran::Watch(None) => json!({ "from": "watch" }),
            Ran::Watch(Some(said)) => {
                json!({ "from": "watch", "owner_said_then": cut(&said, SAID_EACH) })
            }
        });
    }
    if channel(message) == topics::TOPIC {
        let label = topics::sender_label(&message.sender.name).unwrap_or(&message.sender.name);
        let mut line = json!({ "from": "topic", "topic": label, "said": cut(text, SAID_EACH) });
        name_files(&mut line, message);
        return Some(line);
    }
    if channel(message) == CHECK_IN {
        return Some(json!({ "from": "check-in" }));
    }
    if message.sender.role != Role::Owner {
        return Some(json!({ "from": "someone_else" }));
    }
    let mut line = json!({ "from": "owner", "said": cut(text, SAID_EACH) });
    if let Some(quote) = message.content.quote() {
        let by = match quote.by() {
            Speaker::Owner => "owner",
            Speaker::Assistant => "assistant",
        };
        line["replying_to"] = json!({ "from": by, "said": cut(quote.text(), SAID_EACH) });
    }
    name_files(&mut line, message);
    Some(line)
}

fn name_files(line: &mut Value, message: &Message) {
    let files = message.content.attachments();
    if files.is_empty() {
        return;
    }
    let paths = files.iter().take(FILES_EACH).map(|file| file.path.as_str());
    line["files"] = paths.collect();
    if files.len() > FILES_EACH {
        line["files_left_out"] = Value::from(files.len() - FILES_EACH);
    }
}

fn made(call: &ToolCall) -> Value {
    json!({ "call": call.name, "input": shown_input(call, CALLS_EACH) })
}

/// The input of `call` without what the assistant says of it, each text in it kept to `each`
/// letters.
pub(super) fn shown_input(call: &ToolCall, each: usize) -> Value {
    let Ok(mut input) = serde_json::from_str::<Value>(&call.input) else {
        return cut(&call.input, each);
    };
    if call.name == dotori_connectors::tool::basic::RUN_SHELL
        && let Some(input) = input.as_object_mut()
    {
        input.remove("purpose");
    }
    if input.to_string().len() <= each {
        return input;
    }
    match input {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(name, value)| {
                    let value = match value {
                        Value::String(text) => cut(&text, each),
                        value => cut(&value.to_string(), each),
                    };
                    (name, value)
                })
                .collect(),
        ),
        input => cut(&input.to_string(), each),
    }
}

/// `text`, or when it is longer than `most` letters its start and end and how many are missing.
pub(super) fn cut(text: &str, most: usize) -> Value {
    let letters = text.chars().count();
    if letters <= most {
        return Value::from(text);
    }
    let half = most / 2;
    let start: String = text.chars().take(half).collect();
    let end: String = text.chars().skip(letters - half).collect();
    json!({ "start": start, "left_out": letters - 2 * half, "end": end })
}

#[cfg(test)]
#[path = "history.test.rs"]
pub(super) mod tests;
