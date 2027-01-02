//! What the model is told about what comes from another topic. A job passed on here comes with how
//! to run it. An answer to a job passed on there comes with whether the owner has read it. The default conversation shows these answers itself, on every PC and
//! phone, so telling them again there makes the owner read them twice. Nothing else shows them,
//! neither a messenger the owner asked from nor another topic, so there the model has to.

use std::collections::BTreeSet;
use std::collections::HashMap;

use dotori_connectors::channel::DECISION;
use dotori_connectors::channel::app::APP;
use dotori_core::asker::asked_at;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::llm::Added;
use dotori_core::llm::Attached;
use dotori_core::message::Role;
use serde_json::Value;

use crate::answer_place::is_request;
use crate::greeting::GREETING;
use crate::topics;
use crate::topics::TopicPlace;
use dotori_core::message::CHECK_IN;

const RUN_IT: &str = "Another channel passed this job to this one to run. When delegate is \
                      offered and the job takes more than a few calls, hand it off with delegate \
                      before you start on it, also when the words above say how to do it as if \
                      you would. Work on a page is no reason to keep it, since a sub-session uses \
                      the same signed-in browser. Do here only what needs the owner or a tool a \
                      sub-session does not have.";

const NOT_READ: &str = "The owner has not read this answer. Tell them here what it says.";

const READ: &str = "The owner has already read this answer: dotori shows it in their chat window \
                    word for word. Do not say it again there, not even in short. Say only what it \
                    does not: what you make of it with what else you know, a choice it leaves to \
                    the owner without asking, or what you do next. When there is none of that, \
                    call end_turn.";

const FROM_ANOTHER_APP: &str = "If they asked for it from another app, it is not shown there, so \
                                tell them on that thread what it says.";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Asked {
    Here,
    Elsewhere { thread: u32, channel: String },
}

#[derive(Default)]
struct Passed {
    asked: BTreeSet<Asked>,
    answered: bool,
}

/// A note for each request and answer in `conversation`, which belongs to `topic`. It depends only
/// on what came before, so it stays the same on every request.
pub(crate) fn notes(topic: Option<&str>, conversation: &[Entry]) -> Vec<Attached> {
    let mut calls: HashMap<&str, Asked> = HashMap::new();
    let mut passed: HashMap<String, Passed> = HashMap::new();
    let mut notes = Vec::new();
    for entry in conversation {
        match entry {
            Entry::Acted {
                actions, answered, ..
            } => {
                let read = &conversation[..(*answered).min(conversation.len())];
                for action in actions {
                    if let Action::UseTool(call) = action
                        && call.name == topics::SAY
                    {
                        calls.insert(call.id.as_str(), asked(read));
                    }
                }
            }
            Entry::ToolReturned {
                call,
                result: Ok(output),
            } => {
                if let Some(asked) = calls.remove(call.as_str())
                    && let Some(to) = sent_to(&output.text)
                {
                    let jobs = passed.entry(to).or_default();
                    if jobs.answered {
                        *jobs = Passed::default();
                    }
                    jobs.asked.insert(asked);
                }
            }
            Entry::Heard { message, .. } if is_request(&message.address) => {
                notes.push(Attached {
                    message: MessageRef::of(message),
                    text: String::from(RUN_IT),
                    kind: Added::Next,
                });
            }
            Entry::Heard { message, .. } if message.address.is_answer() => {
                let from = TopicPlace::parse(message.address.place.as_str())
                    .and_then(|place| place.peer().map(str::to_owned))
                    .unwrap_or_else(|| String::from(topics::DEFAULT_PLACE));
                let jobs = passed.get_mut(&from);
                let text = match topic {
                    Some(_) => String::from(NOT_READ),
                    None => said(jobs.as_deref().map(|jobs| &jobs.asked)),
                };
                if let Some(jobs) = jobs {
                    jobs.answered = true;
                }
                notes.push(Attached {
                    message: MessageRef::of(message),
                    text,
                    kind: Added::Next,
                });
            }
            _ => {}
        }
    }
    notes
}

fn asked(read: &[Entry]) -> Asked {
    let until = asked_at(read).map_or(read.len(), |at| at + 1);
    read[..until]
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Heard { thread, message } => match message.address.channel.as_str() {
                topics::TOPIC | DECISION => None,
                APP | GREETING | CHECK_IN => Some(Asked::Here),
                channel if message.sender.role == Role::Owner => Some(Asked::Elsewhere {
                    thread: thread.get(),
                    channel: channel.to_owned(),
                }),
                _ => Some(Asked::Here),
            },
            _ => None,
        })
        .unwrap_or(Asked::Here)
}

fn sent_to(result: &str) -> Option<String> {
    let result: Value = serde_json::from_str(result).ok()?;
    Some(result.get("to")?.as_str()?.to_owned())
}

fn said(asked: Option<&BTreeSet<Asked>>) -> String {
    let Some(asked) = asked else {
        return format!("{READ} {FROM_ANOTHER_APP}");
    };
    if let Some(Asked::Elsewhere { thread, channel }) = asked.first()
        && asked.len() == 1
    {
        return format!(
            "The owner asked for this on thread {thread}, in {channel}, where it is not shown. \
             Tell them on that thread what it says. dotori shows it in their chat window itself, \
             so do not say it there."
        );
    }
    let mut text = String::from(READ);
    for asked in asked {
        if let Asked::Elsewhere { thread, channel } = asked {
            text.push_str(&format!(
                " The owner also asked this channel for something on thread {thread}, in \
                 {channel}, where its answers are not shown. If this is about that, tell them on \
                 that thread what it says."
            ));
        }
    }
    text
}

#[cfg(test)]
#[path = "answers.test.rs"]
mod tests;
