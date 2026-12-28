//! What the judge is shown of the conversation: what the owner said and which calls were made,
//! the newest first to be kept. Results and other people's words stay out, and of what the
//! assistant wrote only the message an owner's answer came right after, so a bare "yes" has a
//! meaning. Each line is one JSON object, so nothing inside a line can pass for another one.

use std::collections::HashMap;

use dotori_connectors::channel::DECISION;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::message::Message;
use dotori_core::message::Role;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use serde_json::Value;
use serde_json::json;

use crate::confirm;
use crate::routines::ROUTINE;
use crate::routines::Ran;
use crate::routines::ran;
use crate::topics;

const SAID_IN_ALL: usize = 24_000;
const SAID_EACH: usize = 6_000;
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
    pub(super) fn of(conversation: &[Entry]) -> Self {
        let mut outcomes: HashMap<&str, String> = HashMap::new();
        let mut decided: HashMap<String, &'static str> = HashMap::new();
        let mut lines = Vec::new();
        let (mut said, mut called) = (0, 0);
        let mut answers = false;
        let mut passed_by = None;
        for entry in conversation.iter().rev() {
            match entry {
                Entry::Heard { message, .. } if channel(message) == DECISION => {
                    if let Some((_, Some(call))) = confirm::told_about(&message.id) {
                        let declined = message.content.as_str().contains(confirm::DECLINED);
                        let outcome = if declined {
                            "the owner declined it"
                        } else {
                            "the owner allowed it"
                        };
                        decided.insert(call.as_str().to_owned(), outcome);
                    }
                }
                Entry::Heard { message, .. } => {
                    if passed_by.is_none() {
                        passed_by = requester(message);
                    }
                    let line = spoken(message);
                    let fits = said < SAID_IN_ALL;
                    answers = fits && line["from"] == "owner";
                    if fits {
                        said += line.to_string().len();
                        lines.push((None, line));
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
                Entry::Acted { actions, .. } if called < CALLS_IN_ALL => {
                    if let Some(told) = actions.iter().rev().find_map(told).filter(|_| answers) {
                        answers = false;
                        called += told.to_string().len();
                        lines.push((None, told));
                    }
                    for call in actions.iter().rev().filter_map(used) {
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

    pub(super) fn acts(&mut self, actions: &[Action]) {
        self.lines.extend(
            actions
                .iter()
                .filter_map(used)
                .map(|call| (Some(call.id.clone()), made(call))),
        );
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

fn used(action: &Action) -> Option<&ToolCall> {
    match action {
        Action::UseTool(call) => Some(call),
        _ => None,
    }
}

fn told(action: &Action) -> Option<Value> {
    match action {
        Action::Say { content, .. } => {
            Some(json!({ "assistant_told_owner": cut(content.as_str(), TOLD) }))
        }
        _ => None,
    }
}

fn spoken(message: &Message) -> Value {
    let text = message.content.as_str();
    if channel(message) == ROUTINE {
        return match ran(text) {
            Ran::Task(task) => json!({ "from": "routine", "task": cut(task, SAID_EACH) }),
            Ran::Watch => json!({ "from": "watch" }),
        };
    }
    if channel(message) == topics::TOPIC {
        let label = topics::sender_label(&message.sender.name).unwrap_or(&message.sender.name);
        return json!({ "from": "topic", "topic": label, "said": cut(text, SAID_EACH) });
    }
    if message.sender.role != Role::Owner {
        return json!({ "from": "someone_else" });
    }
    json!({ "from": "owner", "said": cut(text, SAID_EACH) })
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
