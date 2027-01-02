//! Memory attached to each message the main session hears: the facts near enough in meaning to
//! the message and the few turns before it. A fact is not attached again while the model is still
//! sent the message that got it, so one behind a summary is attached again. What a message got
//! stays the same in every later request. A lookup that ends after its wait still counts: the next
//! request attaches what it found. The raw record holds only which facts a message got.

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
use dotori_core::message::CHECK_IN;
use dotori_core::message::Message;
use dotori_core::record::Record;
use dotori_core::record::RecordStore;
use dotori_memory::FoundFact;
use dotori_memory::Line;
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
const TALK: usize = 24;
const HEADER: &str =
    "Related memory (not the owner's words; a fact with no subject is about the owner):";

/// What facts are looked up with for one message: `said` is the message, and `text` is the few
/// turns before it and the message, heard at `heard_ms`. `talk` is the last lines up to the
/// message, with what was attached to each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Search {
    pub(crate) text: String,
    pub(crate) said: String,
    pub(crate) heard_ms: i64,
    pub(crate) talk: Vec<Line>,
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
                .nearest_facts(
                    search.text,
                    search.said,
                    search.heard_ms,
                    search.talk,
                    FACTS,
                )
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

type Found = Result<Vec<FoundFact>, String>;

enum Got {
    Looking(watch::Receiver<Option<Found>>),
    Facts {
        facts: Vec<String>,
        lines: Vec<String>,
    },
}

/// What becomes of facts found only after the model was sent their message without them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Late {
    /// The next request attaches them to the message.
    Attached,
    /// They are left out, for a model that would start over when a message it was sent changes.
    LeftOut,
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
    erased: Mutex<HashSet<String>>,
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
            erased: Mutex::default(),
            records: OnceLock::new(),
        }
    }

    /// Keeps in `records` which facts each message gets from now on.
    pub(crate) fn keep_in(&self, records: Arc<dyn RecordStore>) {
        let _ = self.records.set(records);
    }

    /// Takes the facts `ids`, which the owner erased, off every message that got them, and off what
    /// a lookup under way finds.
    pub(crate) fn let_go(&self, ids: &[String]) {
        let mut topics = self.kept();
        locked(&self.erased).extend(ids.iter().cloned());
        for got in topics.values_mut().flat_map(HashMap::values_mut) {
            if let Got::Facts { facts, lines } = got {
                let (kept, said) = std::mem::take(facts)
                    .into_iter()
                    .zip(std::mem::take(lines))
                    .filter(|(id, _)| !ids.contains(id))
                    .unzip();
                (*facts, *lines) = (kept, said);
            }
        }
    }

    /// What to attach to the messages of `conversation`, the one of `topic`, which a request
    /// carries as far as `room` lets it. The model that finds facts is loaded first under its own
    /// wait, then the lookups run together under one wait. A lookup that fails attaches nothing to
    /// its message. One that does not end in time goes on, and `late` says what becomes of it.
    pub(crate) async fn attach(
        &self,
        topic: Option<&str>,
        conversation: &[Entry],
        room: Room,
        zone: &TimeZone,
        late: Late,
    ) -> Vec<Attached> {
        let topic = topic.map(str::to_owned);
        let start = carried(conversation, room).start;
        let heard: Vec<(usize, MessageRef)> = conversation
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| Some((index, MessageRef::of(heard(entry)?))))
            .collect();
        let sent: HashSet<&MessageRef> = heard
            .iter()
            .filter(|(index, _)| *index >= start)
            .map(|(_, message)| message)
            .collect();
        self.forget(&topic, &heard);
        let unread = &heard[heard.partition_point(|(index, _)| *index < read(conversation))..];
        self.look_up(&topic, conversation, unread).await;
        self.wait(&topic, unread).await;
        let mut recalled = Vec::new();
        let mut attached = Vec::new();
        let mut topics = self.kept();
        let Some(kept) = topics.get_mut(&topic) else {
            return Vec::new();
        };
        let erased = locked(&self.erased);
        for (index, message) in &heard {
            if let Some(found) = kept.get(message).and_then(ended) {
                let told = late == Late::LeftOut && *index < read(conversation);
                let found = found
                    .inspect_err(|error| {
                        eprintln!("dotori: no memory is attached to a message: {error}")
                    })
                    .ok()
                    .filter(|_| !told);
                let shown: HashSet<&str> = kept
                    .iter()
                    .filter(|(message, _)| sent.contains(message))
                    .flat_map(|(_, got)| got.facts().iter().map(String::as_str))
                    .collect();
                let looked_up = found.is_some();
                let new: Vec<FoundFact> = found
                    .into_iter()
                    .flatten()
                    .filter(|fact| !shown.contains(fact.id.as_str()) && !erased.contains(&fact.id))
                    .collect();
                let facts: Vec<String> = new.iter().map(|fact| fact.id.clone()).collect();
                if looked_up {
                    recalled.push(Record {
                        at: SystemTime::now(),
                        topic: topic.clone(),
                        entry: Entry::Recalled {
                            message: message.clone(),
                            facts: facts.clone(),
                        },
                    });
                }
                let lines = new.iter().map(|fact| line(fact, zone)).collect();
                kept.insert(message.clone(), Got::Facts { facts, lines });
            }
            if let Some(Got::Facts { lines, .. }) = kept.get(message)
                && !lines.is_empty()
            {
                attached.push(Attached {
                    message: message.clone(),
                    text: format!("{HEADER}\n{}", lines.join("\n")),
                    kind: Added::Memory,
                });
            }
        }
        drop(erased);
        drop(topics);
        self.keep(recalled);
        attached
    }

    fn forget(&self, topic: &Option<String>, heard: &[(usize, MessageRef)]) {
        let present: HashSet<&MessageRef> = heard.iter().map(|(_, message)| message).collect();
        if let hash_map::Entry::Occupied(mut kept) = self.kept().entry(topic.clone()) {
            kept.get_mut()
                .retain(|message, _| present.contains(message));
            if kept.get().is_empty() {
                kept.remove();
            }
        }
    }

    async fn look_up(
        &self,
        topic: &Option<String>,
        conversation: &[Entry],
        unread: &[(usize, MessageRef)],
    ) {
        let unseen: Vec<&(usize, MessageRef)> = {
            let topics = self.kept();
            let kept = topics.get(topic);
            unread
                .iter()
                .filter(|(_, message)| kept.is_none_or(|kept| !kept.contains_key(message)))
                .collect()
        };
        if unseen.is_empty() {
            return;
        }
        let ready = Arc::new(Mutex::new(self.ready().await));
        let mut topics = self.kept();
        let kept = topics.entry(topic.clone()).or_default();
        for (index, message) in unseen {
            let find = (self.find)(query(conversation, *index, kept));
            let ready = Arc::clone(&ready);
            let (tell, looking) = watch::channel(None);
            tokio::spawn(async move {
                let found = find.await;
                drop(ready);
                let _ = tell.send(Some(found));
            });
            kept.insert(message.clone(), Got::Looking(looking));
        }
    }

    async fn wait(&self, topic: &Option<String>, unread: &[(usize, MessageRef)]) {
        let lookups: Vec<watch::Receiver<Option<Found>>> = {
            let topics = self.kept();
            let kept = topics.get(topic);
            unread
                .iter()
                .filter_map(|(_, message)| match kept?.get(message)? {
                    Got::Looking(looking) => Some(looking.clone()),
                    Got::Facts { .. } => None,
                })
                .collect()
        };
        let deadline = time::Instant::now() + self.wait;
        for mut looking in lookups {
            if time::timeout_at(deadline, looking.wait_for(Option::is_some))
                .await
                .is_err()
            {
                eprintln!("dotori: no memory is attached to a message yet: it takes too long");
            }
        }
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

    fn kept(&self) -> std::sync::MutexGuard<'_, HashMap<Option<String>, Kept>> {
        locked(&self.kept)
    }
}

impl Got {
    fn facts(&self) -> &[String] {
        match self {
            Got::Looking(_) => &[],
            Got::Facts { facts, .. } => facts,
        }
    }
}

fn ended(got: &Got) -> Option<Found> {
    let Got::Looking(looking) = got else {
        return None;
    };
    let stopped = looking.has_changed().is_err();
    let found = looking.borrow().clone();
    found.or_else(|| stopped.then(|| Err(String::from("the lookup stopped"))))
}

fn read(conversation: &[Entry]) -> usize {
    conversation
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Acted { answered, .. } => Some(*answered),
            _ => None,
        })
        .unwrap_or(0)
}

fn heard(entry: &Entry) -> Option<&Message> {
    match entry {
        Entry::Heard { message, .. }
            if ![DECISION, GREETING, CHECK_IN].contains(&message.address.channel.as_str()) =>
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

fn query(conversation: &[Entry], index: usize, kept: &Kept) -> Search {
    let earlier = conversation[..index]
        .iter()
        .rev()
        .flat_map(|entry| spoken(entry).into_iter().rev());
    let said: Vec<String> = spoken(&conversation[index])
        .into_iter()
        .map(|text| clip(text, MESSAGE_LENGTH))
        .collect();
    let said = said.join("\n");
    Search {
        text: led(earlier, &said),
        said,
        heard_ms: heard(&conversation[index])
            .and_then(|message| message.at)
            .map_or(i64::MAX, ms),
        talk: talk(&conversation[..=index], kept),
    }
}

fn talk(conversation: &[Entry], kept: &Kept) -> Vec<Line> {
    let mut lines: Vec<Line> = conversation
        .iter()
        .rev()
        .flat_map(|entry| {
            let facts = heard(entry)
                .and_then(|message| kept.get(&MessageRef::of(message)))
                .map_or(&[][..], Got::facts);
            spoken(entry).into_iter().rev().map(|text| Line {
                said: clip(text, MESSAGE_LENGTH),
                facts: facts.to_vec(),
            })
        })
        .take(TALK)
        .collect();
    lines.reverse();
    lines
}

/// `said` after the few lines before it, taken from `earlier`, which starts at the last one. A
/// short message often leaves out what it is about, and those lines name it.
pub(crate) fn led<'a>(earlier: impl Iterator<Item = &'a str>, said: &str) -> String {
    let mut lines: Vec<String> = earlier
        .take(EARLIER)
        .map(|text| clip(text, EARLIER_LENGTH))
        .collect();
    lines.reverse();
    lines.push(String::from(said));
    lines.join("\n")
}

fn clip(text: &str, length: usize) -> String {
    one_line(text).chars().take(length).collect()
}

fn line(fact: &FoundFact, zone: &TimeZone) -> String {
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
}

#[cfg(test)]
#[path = "recall.test.rs"]
mod tests;
