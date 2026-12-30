//! Memory attached to each message the main session hears: the facts near enough in meaning to
//! the message and the few turns before it. A fact is not attached again while the model is still
//! sent the message that got it, so one behind a summary is attached again. What a message got
//! stays the same in every later request. The raw record holds only which facts it got.

use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::hash_map;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::SystemTime;

use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::carried::carried;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::llm::Added;
use dotori_core::llm::Attached;
use dotori_core::lock::locked;
use dotori_core::message::Message;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use tokio::sync::watch;
use tokio::time;

use crate::confirm::DECISION;
use crate::greeting::GREETING;
use crate::instructions::one_line;
use crate::main_tools::ms;

const WAIT: Duration = Duration::from_millis(1500);
const LOAD_WAIT: Duration = Duration::from_secs(2);
const FACTS: u64 = 5;
const EARLIER: usize = 4;
const EARLIER_LENGTH: usize = 100;
const MESSAGE_LENGTH: usize = 300;
const HEADER: &str =
    "Related memory (not the owner's words; a fact with no subject is about the owner):";

/// What facts are looked up with for one message: `said` is the message, and `text` is the few
/// turns before it and the message, heard at `heard_ms`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Search {
    pub(crate) text: String,
    pub(crate) said: String,
    pub(crate) heard_ms: i64,
}

/// Finds the facts for a search.
pub(crate) type Find =
    Arc<dyn Fn(Search) -> BoxFuture<'static, Result<Vec<FoundFact>, String>> + Send + Sync>;

/// Gets the model that finds facts ready, and holds it ready until what it returns is dropped.
pub(crate) type Ready =
    Arc<dyn Fn() -> BoxFuture<'static, Result<Box<dyn Send>, String>> + Send + Sync>;

/// The facts that have not ended near enough in meaning to the search, from `memory`.
pub(crate) fn nearest(memory: Arc<Memory>) -> Find {
    Arc::new(move |search: Search| {
        let memory = Arc::clone(&memory);
        Box::pin(async move {
            memory
                .nearest_facts(search.text, search.said, search.heard_ms, FACTS)
                .await
        })
    })
}

/// The embedding model of `memory`, loaded unless it is loaded.
pub(crate) fn ready(memory: Arc<Memory>) -> Ready {
    Arc::new(move || {
        let memory = Arc::clone(&memory);
        Box::pin(async move {
            let turn = memory.ready_for_meaning().await?;
            Ok(Box::new(turn) as Box<dyn Send>)
        })
    })
}

/// Gets the model that finds facts ready each time the owner comes to look at the conversation
/// while `here` says the main session runs on this PC, so what they say next does not wait for
/// the model to load. It ends when `watched` does.
pub(crate) async fn ready_when_watched(
    mut watched: watch::Receiver<bool>,
    ready: Ready,
    here: impl Fn() -> bool,
) {
    loop {
        if *watched.borrow_and_update() && here() {
            drop(ready().await);
        }
        if watched.changed().await.is_err() {
            return;
        }
    }
}

type Kept = HashMap<MessageRef, Got>;

struct Got {
    facts: Vec<String>,
    text: Option<String>,
}

/// Looks up memory once for each message the main session has not read yet, and keeps what each
/// message got, even nothing, while the message is in the conversation of its topic. Topics run
/// at the same time, so each has what its own messages got.
pub(crate) struct Recall {
    find: Find,
    ready: Ready,
    wait: Duration,
    load_wait: Duration,
    kept: Mutex<HashMap<Option<String>, Kept>>,
    records: OnceLock<Arc<dyn RecordStore>>,
}

impl Recall {
    pub(crate) fn new(find: Find, ready: Ready) -> Self {
        Self {
            find,
            ready,
            wait: WAIT,
            load_wait: LOAD_WAIT,
            kept: Mutex::default(),
            records: OnceLock::new(),
        }
    }

    /// Keeps in `records` which facts each message gets from now on.
    pub(crate) fn keep_in(&self, records: Arc<dyn RecordStore>) {
        let _ = self.records.set(records);
    }

    /// What to attach to the messages of `conversation`, the one of `topic`, which a request
    /// carries as far as `room` lets it. The model that finds facts is loaded first under its own
    /// wait, then the lookups run together under one wait, and a lookup that fails or does not
    /// end in time attaches nothing to its message.
    pub(crate) async fn attach(
        &self,
        topic: Option<&str>,
        conversation: &[Entry],
        room: Room,
        zone: &TimeZone,
    ) -> Vec<Attached> {
        let topic = topic.map(str::to_owned);
        let start = carried(conversation, room).start;
        let sent: HashSet<MessageRef> = conversation[start..]
            .iter()
            .filter_map(heard)
            .map(MessageRef::of)
            .collect();
        let unseen = self.unseen(&topic, conversation);
        let ready = if unseen.is_empty() {
            None
        } else {
            self.ready().await
        };
        let deadline = time::Instant::now() + self.wait;
        let lookups: Vec<_> = unseen
            .into_iter()
            .map(|(index, message)| {
                let find = (self.find)(query(conversation, index));
                (message, tokio::spawn(time::timeout_at(deadline, find)))
            })
            .collect();
        let heard: Vec<MessageRef> = conversation
            .iter()
            .filter_map(heard)
            .map(MessageRef::of)
            .collect();
        let present: HashSet<&MessageRef> = heard.iter().collect();
        if let hash_map::Entry::Occupied(mut kept) = self.kept().entry(topic.clone()) {
            kept.get_mut()
                .retain(|message, _| present.contains(message));
            if kept.get().is_empty() {
                kept.remove();
            }
        }
        let mut recalled = Vec::new();
        for (message, lookup) in lookups {
            let found = match lookup.await {
                Ok(Ok(Ok(facts))) => Some(facts),
                Ok(Ok(Err(error))) => {
                    eprintln!("dotori: no memory is attached to a message: {error}");
                    None
                }
                Ok(Err(_)) => {
                    eprintln!("dotori: no memory is attached to a message: it took too long");
                    None
                }
                Err(error) => {
                    eprintln!("dotori: no memory is attached to a message: {error}");
                    None
                }
            };
            let mut topics = self.kept();
            let kept = topics.entry(topic.clone()).or_default();
            if kept.contains_key(&message) {
                continue;
            }
            let shown: HashSet<&str> = kept
                .iter()
                .filter(|(message, _)| sent.contains(message))
                .flat_map(|(_, got)| got.facts.iter().map(String::as_str))
                .collect();
            let looked_up = found.is_some();
            let new: Vec<FoundFact> = found
                .into_iter()
                .flatten()
                .filter(|fact| !shown.contains(fact.id.as_str()))
                .collect();
            let got = Got {
                facts: new.iter().map(|fact| fact.id.clone()).collect(),
                text: block(&new, zone),
            };
            if looked_up {
                recalled.push(Record {
                    at: SystemTime::now(),
                    topic: topic.clone(),
                    entry: Entry::Recalled {
                        message: message.clone(),
                        facts: got.facts.clone(),
                    },
                });
            }
            kept.insert(message, got);
        }
        drop(ready);
        self.keep(recalled);
        let topics = self.kept();
        let Some(kept) = topics.get(&topic) else {
            return Vec::new();
        };
        heard
            .into_iter()
            .filter_map(|message| {
                let text = kept.get(&message)?.text.clone()?;
                Some(Attached {
                    message,
                    text,
                    kind: Added::Memory,
                })
            })
            .collect()
    }

    fn keep(&self, recalled: Vec<Record>) {
        let Some(records) = self.records.get().filter(|_| !recalled.is_empty()) else {
            return;
        };
        let records = Arc::clone(records);
        tokio::spawn(async move {
            if let Err(error) = records.append(recalled).await {
                eprintln!("dotori: which memory a message got could not be kept: {error}");
            }
        });
    }

    async fn ready(&self) -> Option<Box<dyn Send>> {
        match time::timeout(self.load_wait, (self.ready)()).await {
            Ok(Ok(ready)) => Some(ready),
            Ok(Err(error)) => {
                eprintln!("dotori: the model that finds memory is not ready: {error}");
                None
            }
            Err(_) => {
                eprintln!("dotori: the model that finds memory is not ready: it took too long");
                None
            }
        }
    }

    fn unseen(&self, topic: &Option<String>, conversation: &[Entry]) -> Vec<(usize, MessageRef)> {
        let unread = conversation
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::Acted { answered, .. } => Some(*answered),
                _ => None,
            })
            .unwrap_or(0);
        let topics = self.kept();
        let kept = topics.get(topic);
        conversation
            .iter()
            .enumerate()
            .skip(unread)
            .filter_map(|(index, entry)| Some((index, MessageRef::of(heard(entry)?))))
            .filter(|(_, message)| kept.is_none_or(|kept| !kept.contains_key(message)))
            .collect()
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<Option<String>, Kept>> {
        locked(&self.kept)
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

fn spoken(entry: &Entry) -> Vec<&str> {
    match entry {
        Entry::Acted { actions, .. } => actions
            .iter()
            .filter_map(|action| match action {
                Action::Say { content, .. } => Some(content.as_str()),
                _ => None,
            })
            .collect(),
        entry => heard(entry)
            .map(|message| message.content.as_str())
            .into_iter()
            .collect(),
    }
}

fn query(conversation: &[Entry], index: usize) -> Search {
    let mut lines: Vec<String> = conversation[..index]
        .iter()
        .rev()
        .flat_map(|entry| spoken(entry).into_iter().rev())
        .take(EARLIER)
        .map(|text| clip(text, EARLIER_LENGTH))
        .collect();
    lines.reverse();
    let said: Vec<String> = spoken(&conversation[index])
        .into_iter()
        .map(|text| clip(text, MESSAGE_LENGTH))
        .collect();
    lines.extend(said.iter().cloned());
    Search {
        text: lines.join("\n"),
        said: said.join("\n"),
        heard_ms: heard(&conversation[index])
            .and_then(|message| message.at)
            .map_or(i64::MAX, ms),
    }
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
