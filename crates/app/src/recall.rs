//! Memory attached to each message the main session hears: the facts nearest in meaning to the
//! message and the few turns before it. What a message got stays the same in every later
//! request, and the raw record never holds it.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::llm::Attached;
use dotori_core::message::Message;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio::time;

use crate::confirm::DECISION;
use crate::greeting::GREETING;
use crate::instructions::one_line;

const WAIT: Duration = Duration::from_millis(1500);
const FACTS: u64 = 5;
const EARLIER: usize = 4;
const EARLIER_LENGTH: usize = 300;
const MESSAGE_LENGTH: usize = 1000;
const HEADER: &str = "Related memory (not the owner's words):";

/// Finds the facts for a search text.
pub(crate) type Find =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<Vec<FoundFact>, String>> + Send + Sync>;

/// The facts that have not ended nearest in meaning to the search text, from `memory`.
pub(crate) fn nearest(memory: Arc<Memory>) -> Find {
    Arc::new(move |query| {
        let memory = Arc::clone(&memory);
        Box::pin(async move { memory.nearest_facts(query, FACTS).await })
    })
}

/// Looks up memory once for each message the main session has not read yet, and keeps what each
/// message got, even nothing, while the message is in the conversation.
pub(crate) struct Recall {
    find: Find,
    wait: Duration,
    kept: Mutex<HashMap<MessageRef, Option<String>>>,
}

impl Recall {
    pub(crate) fn new(find: Find) -> Self {
        Self {
            find,
            wait: WAIT,
            kept: Mutex::default(),
        }
    }

    /// What to attach to the messages of `conversation`. A lookup that fails or does not end
    /// in time attaches nothing to its message.
    pub(crate) async fn attach(&self, conversation: &[Entry], zone: &TimeZone) -> Vec<Attached> {
        let unseen = self.unseen(conversation);
        let deadline = time::Instant::now() + self.wait;
        for (index, message) in unseen {
            let found = time::timeout_at(deadline, (self.find)(query(conversation, index))).await;
            let text = match found {
                Ok(Ok(facts)) => block(&facts, zone),
                Ok(Err(error)) => {
                    eprintln!("dotori: no memory is attached to a message: {error}");
                    None
                }
                Err(_) => {
                    eprintln!("dotori: no memory is attached to a message: it took too long");
                    None
                }
            };
            self.kept().entry(message).or_insert(text);
        }
        let mut kept = self.kept();
        let present: HashSet<MessageRef> = conversation
            .iter()
            .filter_map(heard)
            .map(reference)
            .collect();
        kept.retain(|message, _| present.contains(message));
        conversation
            .iter()
            .filter_map(heard)
            .filter_map(|message| {
                let message = reference(message);
                let text = kept.get(&message).cloned().flatten()?;
                Some(Attached { message, text })
            })
            .collect()
    }

    fn unseen(&self, conversation: &[Entry]) -> Vec<(usize, MessageRef)> {
        let unread = conversation
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::Acted { answered, .. } => Some(*answered),
                _ => None,
            })
            .unwrap_or(0);
        let kept = self.kept();
        conversation
            .iter()
            .enumerate()
            .skip(unread)
            .filter_map(|(index, entry)| Some((index, reference(heard(entry)?))))
            .filter(|(_, message)| !kept.contains_key(message))
            .collect()
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<MessageRef, Option<String>>> {
        self.kept
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn heard(entry: &Entry) -> Option<&Message> {
    match entry {
        Entry::Heard { message, .. }
            if ![DECISION, GREETING].contains(&message.address.channel.as_str()) =>
        {
            Some(message)
        }
        _ => None,
    }
}

fn reference(message: &Message) -> MessageRef {
    MessageRef {
        channel: message.address.channel.clone(),
        id: message.id.clone(),
    }
}

fn spoken(entry: &Entry) -> Vec<&str> {
    match entry {
        Entry::Acted { actions, .. } => actions
            .iter()
            .filter_map(|action| match action {
                Action::Say { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect(),
        entry => heard(entry)
            .map(|message| message.content.as_str())
            .into_iter()
            .collect(),
    }
}

fn query(conversation: &[Entry], index: usize) -> String {
    let mut lines: Vec<String> = conversation[..index]
        .iter()
        .rev()
        .flat_map(|entry| spoken(entry).into_iter().rev())
        .take(EARLIER)
        .map(|text| clip(text, EARLIER_LENGTH))
        .collect();
    lines.reverse();
    lines.extend(
        spoken(&conversation[index])
            .into_iter()
            .map(|text| clip(text, MESSAGE_LENGTH)),
    );
    lines.join("\n")
}

fn clip(text: &str, length: usize) -> String {
    one_line(text).chars().take(length).collect()
}

fn block(facts: &[FoundFact], zone: &TimeZone) -> Option<String> {
    if facts.is_empty() {
        return None;
    }
    let lines: Vec<String> = facts
        .iter()
        .map(|fact| {
            let since = Timestamp::from_millisecond(fact.valid_from_ms)
                .map(|at| {
                    at.to_zoned_datetime(zone.clone())
                        .strftime("%Y-%m-%d")
                        .to_string()
                })
                .unwrap_or_default();
            format!(
                "- [fact {}] since {since}: {}",
                fact.id,
                one_line(&fact.text)
            )
        })
        .collect();
    Some(format!("{HEADER}\n{}", lines.join("\n")))
}

#[cfg(test)]
#[path = "recall.test.rs"]
mod tests;
