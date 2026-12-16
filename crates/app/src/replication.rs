//! Keeps this PC's memory graph with the graph of the PC that runs the main session. That PC
//! writes the graph and tells the others when it moved. Every other PC asks it for the changes
//! after its own place, one question at a time, or takes a whole copy in parts when its graph
//! cannot follow. A PC that takes over the main session first takes what it can from the PC
//! that ran it, then writes the graph itself. What a PC owes the PC that writes the graph, the
//! owner's edits on its memory page and what it wrote in a graph it then took a whole copy in
//! place of, it passes on at once and after every answer, until that PC says it took them.

use std::collections::HashMap;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dotori_connectors::peer::hub::Heard;
use dotori_memory::Answer;
use dotori_memory::Memory;
use dotori_memory::Redo;
use dotori_memory::lsn_of;
use serde_json::Value;
use serde_json::json;
use tokio::sync::watch;
use tokio::time;

use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;

const SINCE: &str = "graph_since";
const CHANGES: &str = "graph_changes";
const BEHIND: &str = "graph_behind";
const COPY: &str = "graph_copy";
const COPY_NEXT: &str = "graph_copy_next";
const CHANGED: &str = "graph_changed";
const REDO: &str = "graph_redo";
const REDONE: &str = "graph_redone";
const REDO_COUNT: usize = 200;
const TICK: Duration = Duration::from_secs(1);
const ASK_AGAIN: Duration = Duration::from_secs(30);
const ANSWER_WAIT: Duration = Duration::from_secs(60);
const HANDOVER_WAIT: Duration = Duration::from_secs(20);
const HANDOVER_ANSWER: Duration = Duration::from_secs(10);
const HANDOVER_PAUSE: Duration = Duration::from_millis(300);
const SCRUB_WAIT: Duration = Duration::from_secs(60);
const PART: usize = if cfg!(test) { 16 << 10 } else { 4 << 20 };
const TAKING: &str = "taking";
const GIVING: &str = "giving-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answered {
    Changes { more: bool, leads: bool },
    Behind,
    Copied,
    Failed,
}

#[derive(Debug)]
struct Taking {
    id: String,
    length: u64,
    written: u64,
}

#[derive(Debug)]
struct Giving {
    id: String,
    length: u64,
    file: PathBuf,
}

#[derive(Clone, Copy, Debug)]
struct Scrub {
    lsn: u64,
    until: Instant,
}

#[derive(Debug, Default)]
struct Place {
    source: Option<String>,
    waiting: bool,
    again: bool,
    asked_at: Option<Instant>,
    last: Option<Answered>,
    taking: Option<Taking>,
    giving: HashMap<String, Giving>,
    taken: HashMap<String, u64>,
    scrub: Option<Scrub>,
}

/// This PC's side of the replicated graph.
#[derive(Debug)]
pub(crate) struct Replication {
    linked: Linked,
    memory: Arc<Memory>,
    graph: PathBuf,
    place: Mutex<Place>,
    answers: watch::Sender<u64>,
}

impl Replication {
    /// Starts following who runs the main session. `graph` is the graph file, and the copies in
    /// transit lie beside it.
    pub(crate) fn start(linked: Linked, memory: Arc<Memory>, graph: PathBuf) -> Arc<Self> {
        let holder = linked.clone();
        memory.write_only_while(move || holder.runs_main());
        let replication = Arc::new(Self {
            linked,
            memory,
            graph,
            place: Mutex::new(Place::default()),
            answers: watch::channel(0).0,
        });
        replication.clear_copies();
        tokio::spawn(Arc::clone(&replication).keep());
        replication
    }

    fn known(&self) -> Vec<String> {
        let mut known = self.linked.hub.approved();
        known.extend(self.linked.hub.removed());
        known
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Place> {
        self.place.lock().expect("unpoisoned")
    }

    fn copy_file(&self, name: &str) -> PathBuf {
        let mut file = self.graph.clone().into_os_string();
        file.push(format!(".{name}"));
        PathBuf::from(file)
    }

    fn clear_copies(&self) {
        let (Some(folder), Some(name)) = (self.graph.parent(), self.graph.file_name()) else {
            return;
        };
        let prefix = format!("{}.", name.to_string_lossy());
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let found = entry.file_name().to_string_lossy().into_owned();
            if let Some(rest) = found.strip_prefix(&prefix)
                && (rest == TAKING || rest.starts_with(GIVING))
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    async fn keep(self: Arc<Self>) {
        let Some(mut holder) = self.linked.keeper.watch(MAIN_JOB) else {
            return;
        };
        let mut every = time::interval(TICK);
        let mut previous: Option<String> = None;
        let mut told: Option<Vec<u8>> = None;
        let mut erased: Option<i64> = None;
        if !self.memory.leads() {
            self.step_down().await;
        }
        loop {
            tokio::select! {
                changed = holder.changed() => {
                    if changed.is_err() {
                        return;
                    }
                }
                _ = every.tick() => {}
                () = self.memory.owing() => {
                    let source = self.lock().source.clone();
                    if let Some(source) = source {
                        self.pass_redo(&source).await;
                    }
                    continue;
                }
            }
            let main = holder.borrow_and_update().clone();
            match main {
                Some(main) if main == self.linked.own => {
                    if !self.memory.leads() {
                        self.take_over(previous.take()).await;
                        told = None;
                        erased = None;
                        continue;
                    }
                    self.tell_moves(&mut told, &mut erased).await;
                    self.scrub_when_due().await;
                }
                Some(main) => {
                    previous = Some(main.clone());
                    self.follow(main).await;
                }
                None => {
                    if self.memory.leads() {
                        self.step_down().await;
                    }
                }
            }
        }
    }

    async fn step_down(&self) {
        let memory = Arc::clone(&self.memory);
        let peers = self.known();
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || memory.follow(&peers)).await {
            eprintln!("dotori: the memory graph did not step down: {error}");
        }
        self.lock().scrub = None;
    }

    async fn follow(self: &Arc<Self>, main: String) {
        if self.memory.leads() {
            self.step_down().await;
        }
        let moved = {
            let mut place = self.lock();
            if place.source.as_deref() == Some(main.as_str()) {
                false
            } else {
                place.source = Some(main);
                place.waiting = false;
                place.taking = None;
                true
            }
        };
        self.ask(moved).await;
    }

    async fn take_over(self: &Arc<Self>, previous: Option<String>) {
        let linked: Vec<String> = self
            .linked
            .hub
            .linked()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        if let Some(previous) = previous.filter(|previous| linked.contains(previous)) {
            {
                let mut place = self.lock();
                place.source = Some(previous);
                place.waiting = false;
                place.taking = None;
            }
            self.take_what_it_can().await;
        }
        self.lock().source = None;
        if !self.linked.runs_main() {
            return;
        }
        let memory = Arc::clone(&self.memory);
        let own = self.linked.own.clone();
        match tokio::task::spawn_blocking(move || memory.lead(&own)).await {
            Ok(Ok(())) => self.linked.hub.broadcast(&json!({ "kind": CHANGED })),
            Ok(Err(error)) => eprintln!("dotori: this PC does not write memory yet: {error}"),
            Err(error) => eprintln!("dotori: {error}"),
        }
    }

    async fn take_what_it_can(self: &Arc<Self>) {
        let until = Instant::now() + HANDOVER_WAIT;
        let mut answers = self.answers.subscribe();
        let mut seen = *answers.borrow_and_update();
        self.ask(true).await;
        loop {
            if !self.linked.runs_main() {
                return;
            }
            let heard = time::timeout(HANDOVER_ANSWER, async {
                answers
                    .wait_for(|count| *count > seen)
                    .await
                    .map(|count| *count)
            })
            .await;
            let Ok(Ok(count)) = heard else {
                return;
            };
            seen = count;
            let last = self.lock().last;
            match last {
                Some(Answered::Changes { more: true, .. } | Answered::Copied) => {}
                Some(Answered::Changes { leads: true, .. }) if Instant::now() < until => {
                    time::sleep(HANDOVER_PAUSE).await;
                    self.ask(true).await;
                }
                _ => return,
            }
        }
    }

    async fn ask(self: &Arc<Self>, now: bool) {
        let source = {
            let mut place = self.lock();
            let Some(source) = place.source.clone() else {
                return;
            };
            let due = match place.asked_at.map(|at| at.elapsed()) {
                None => true,
                Some(since) if place.waiting => since >= ANSWER_WAIT,
                Some(since) => now || since >= ASK_AGAIN,
            };
            if !due {
                place.again |= now;
                return;
            }
            place.again = false;
            place.waiting = true;
            place.asked_at = Some(Instant::now());
            place.taking = None;
            source
        };
        let memory = Arc::clone(&self.memory);
        let place = tokio::task::spawn_blocking(move || memory.place()).await;
        let (position, history) = match place {
            Ok(Ok(place)) => place,
            Ok(Err(error)) => {
                eprintln!("dotori: the memory graph cannot say where it is: {error}");
                self.lock().waiting = false;
                return;
            }
            Err(_) => return,
        };
        self.linked.hub.send(
            &source,
            json!({
                "kind": SINCE,
                "position": STANDARD.encode(position),
                "history": STANDARD.encode(history),
            }),
        );
    }

    async fn tell_moves(&self, told: &mut Option<Vec<u8>>, erased: &mut Option<i64>) {
        let memory = Arc::clone(&self.memory);
        let Ok(Ok(mark)) = tokio::task::spawn_blocking(move || memory.mark()).await else {
            return;
        };
        if erased.is_some_and(|before| before != mark.erased) {
            self.lock().scrub = Some(Scrub {
                lsn: mark.lsn,
                until: Instant::now() + SCRUB_WAIT,
            });
        }
        *erased = Some(mark.erased);
        if told.as_ref() != Some(&mark.position) {
            self.linked.hub.broadcast(&json!({ "kind": CHANGED }));
            *told = Some(mark.position);
        }
    }

    async fn scrub_when_due(&self) {
        let linked: Vec<String> = self
            .linked
            .hub
            .linked()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let forget: Vec<String> = {
            let mut place = self.lock();
            let Some(scrub) = place.scrub else {
                return;
            };
            let behind = |key: &String| place.taken.get(key).is_none_or(|lsn| *lsn < scrub.lsn);
            if linked.iter().any(behind) && Instant::now() < scrub.until {
                return;
            }
            let forget: Vec<String> = self
                .linked
                .hub
                .approved()
                .into_iter()
                .filter(|key| !linked.contains(key) || behind(key))
                .chain(self.linked.hub.removed())
                .collect();
            place.scrub = None;
            for key in &forget {
                place.taken.remove(key);
            }
            forget
        };
        let memory = Arc::clone(&self.memory);
        let scrubbed = tokio::task::spawn_blocking(move || {
            memory.forget_peers(&forget);
            memory.compact()
        })
        .await;
        if let Ok(Err(error)) = scrubbed {
            eprintln!("dotori: the memory graph keeps an erased log a while longer: {error}");
        }
    }

    /// Takes a message about the graph from another PC. Says whether it was one. The work with
    /// the graph happens apart, so other messages do not wait for it.
    pub(crate) fn hear(self: &Arc<Self>, heard: &Heard) -> bool {
        let kind = heard.message.get("kind").and_then(Value::as_str);
        let from_source = self.lock().source.as_deref() == Some(heard.public_key.as_str());
        let replication = Arc::clone(self);
        let heard = heard.clone();
        match kind {
            Some("linked") => {
                if self.memory.leads() {
                    self.linked
                        .hub
                        .send(&heard.public_key, json!({ "kind": CHANGED }));
                } else if from_source {
                    {
                        let mut place = self.lock();
                        place.waiting = false;
                        place.taking = None;
                    }
                    tokio::spawn(async move { replication.ask(true).await });
                }
                false
            }
            Some(SINCE) => {
                tokio::spawn(async move { replication.answer(heard).await });
                true
            }
            Some(COPY_NEXT) => {
                tokio::spawn(async move { replication.give_part(heard).await });
                true
            }
            Some(CHANGES | BEHIND | COPY) => {
                if from_source {
                    tokio::spawn(async move { replication.take(heard).await });
                }
                true
            }
            Some(CHANGED) => {
                if from_source {
                    tokio::spawn(async move { replication.ask(true).await });
                }
                true
            }
            Some(REDO) => {
                tokio::spawn(async move { replication.take_redo(heard).await });
                true
            }
            Some(REDONE) => {
                if from_source {
                    tokio::spawn(async move { replication.redone(heard).await });
                }
                true
            }
            _ => false,
        }
    }

    async fn answer(self: Arc<Self>, heard: Heard) {
        let bytes = |name: &str| {
            heard
                .message
                .get(name)
                .and_then(Value::as_str)
                .and_then(|text| STANDARD.decode(text).ok())
        };
        let (Some(position), Some(history)) = (bytes("position"), bytes("history")) else {
            return;
        };
        let leads = self.memory.leads();
        let memory = Arc::clone(&self.memory);
        let peer = heard.public_key.clone();
        let asked = position.clone();
        let answer =
            tokio::task::spawn_blocking(move || memory.answer(&peer, &asked, &history)).await;
        let answer = match answer {
            Ok(Ok(answer)) => answer,
            Ok(Err(error)) => {
                eprintln!(
                    "dotori: the memory graph has no answer for {}: {error}",
                    heard.device
                );
                return;
            }
            Err(_) => return,
        };
        match answer {
            Answer::Changes(changes) => {
                if leads && let Some(lsn) = lsn_of(&position) {
                    self.lock().taken.insert(heard.public_key.clone(), lsn);
                }
                self.linked.hub.send(
                    &heard.public_key,
                    json!({ "kind": CHANGES, "changes": STANDARD.encode(changes), "leads": leads }),
                );
            }
            Answer::Behind => {
                self.linked
                    .hub
                    .send(&heard.public_key, json!({ "kind": BEHIND }));
            }
            Answer::Copy => self.give(&heard.public_key).await,
        }
    }

    async fn give(&self, peer: &str) {
        let id = format!("{:016x}", getrandom::u64().unwrap_or_default());
        let file = self.copy_file(&format!("{GIVING}{}-{id}", peer.get(..16).unwrap_or(peer)));
        let memory = Arc::clone(&self.memory);
        let (key, into) = (peer.to_owned(), file.clone());
        let made = tokio::task::spawn_blocking(move || memory.copy_into(&key, &into)).await;
        let length = match made {
            Ok(Ok(length)) => length,
            Ok(Err(error)) => {
                eprintln!("dotori: no copy of the memory graph for another PC: {error}");
                let _ = std::fs::remove_file(&file);
                return;
            }
            Err(_) => {
                let _ = std::fs::remove_file(&file);
                return;
            }
        };
        let replaced = self.lock().giving.insert(
            peer.to_owned(),
            Giving {
                id: id.clone(),
                length,
                file,
            },
        );
        if let Some(replaced) = replaced {
            let _ = std::fs::remove_file(replaced.file);
        }
        self.send_part(peer, &id, 0).await;
    }

    async fn give_part(self: Arc<Self>, heard: Heard) {
        let id = heard.message.get("copy").and_then(Value::as_str);
        let offset = heard.message.get("offset").and_then(Value::as_u64);
        let (Some(id), Some(offset)) = (id, offset) else {
            return;
        };
        self.send_part(&heard.public_key, id, offset).await;
    }

    async fn send_part(&self, peer: &str, id: &str, offset: u64) {
        let (length, file) = match self.lock().giving.get(peer) {
            Some(giving) if giving.id == id => (giving.length, giving.file.clone()),
            _ => return,
        };
        let reading = file.clone();
        let read = tokio::task::spawn_blocking(move || read_part(&reading, offset)).await;
        let part = match read {
            Ok(Ok(part)) => part,
            Ok(Err(error)) => {
                eprintln!("dotori: the copy of the memory graph does not read: {error}");
                return;
            }
            Err(_) => return,
        };
        let last = offset + part.len() as u64 >= length;
        self.linked.hub.send(
            peer,
            json!({
                "kind": COPY,
                "copy": id,
                "length": length,
                "offset": offset,
                "part": STANDARD.encode(&part),
            }),
        );
        if last {
            let mut place = self.lock();
            if place.giving.get(peer).is_some_and(|giving| giving.id == id) {
                place.giving.remove(peer);
            }
            drop(place);
            let _ = std::fs::remove_file(&file);
        }
    }

    async fn take(self: Arc<Self>, heard: Heard) {
        let answered = match heard.message.get("kind").and_then(Value::as_str) {
            Some(CHANGES) => self.take_changes(&heard).await,
            Some(BEHIND) => Answered::Behind,
            Some(COPY) => match self.take_part(&heard).await {
                Some(answered) => answered,
                None => return,
            },
            _ => return,
        };
        let (waiting, ask_now) = {
            let mut place = self.lock();
            place.waiting = answered == Answered::Copied && place.taking.is_some();
            place.last = Some(answered);
            let ask_now = !place.waiting
                && (place.again
                    || answered == Answered::Copied
                    || matches!(answered, Answered::Changes { more: true, .. }));
            (place.waiting, ask_now)
        };
        self.answers.send_modify(|count| *count += 1);
        if !waiting {
            self.pass_redo(&heard.public_key).await;
        }
        if ask_now {
            self.ask(true).await;
        }
    }

    async fn pass_redo(&self, source: &str) {
        let memory = Arc::clone(&self.memory);
        match tokio::task::spawn_blocking(move || memory.redo_owed(REDO_COUNT)).await {
            Ok(Ok(owed)) if !owed.is_empty() => {
                self.linked
                    .hub
                    .send(source, json!({ "kind": REDO, "writes": owed }));
            }
            Ok(Err(error)) => {
                eprintln!("dotori: what the memory graph lost here waits: {error}");
            }
            _ => {}
        }
    }

    async fn take_redo(self: Arc<Self>, heard: Heard) {
        let Some(writes) = heard
            .message
            .get("writes")
            .cloned()
            .and_then(|writes| serde_json::from_value::<Vec<Redo>>(writes).ok())
        else {
            return;
        };
        let memory = Arc::clone(&self.memory);
        match tokio::task::spawn_blocking(move || memory.take_redo(writes)).await {
            Ok(Ok(ids)) => {
                self.linked
                    .hub
                    .send(&heard.public_key, json!({ "kind": REDONE, "ids": ids }));
            }
            Ok(Err(error)) => eprintln!(
                "dotori: what the memory graph of {} lost was not kept: {error}",
                heard.device
            ),
            Err(_) => {}
        }
    }

    async fn redone(self: Arc<Self>, heard: Heard) {
        let Some(ids) = heard
            .message
            .get("ids")
            .cloned()
            .and_then(|ids| serde_json::from_value::<Vec<String>>(ids).ok())
        else {
            return;
        };
        let memory = Arc::clone(&self.memory);
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || memory.drop_redo(&ids)).await {
            eprintln!("dotori: the memory graph still owes what another PC took: {error}");
        }
    }

    async fn take_changes(&self, heard: &Heard) -> Answered {
        let leads = heard
            .message
            .get("leads")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let Some(changes) = heard
            .message
            .get("changes")
            .and_then(Value::as_str)
            .and_then(|text| STANDARD.decode(text).ok())
        else {
            return Answered::Failed;
        };
        let memory = Arc::clone(&self.memory);
        match tokio::task::spawn_blocking(move || memory.apply(&changes)).await {
            Ok(Ok(more)) => Answered::Changes { more, leads },
            Ok(Err(error)) => {
                eprintln!(
                    "dotori: changes to the memory graph from {} were not applied: {error}",
                    heard.device
                );
                Answered::Failed
            }
            Err(_) => Answered::Failed,
        }
    }

    async fn take_part(&self, heard: &Heard) -> Option<Answered> {
        let message = &heard.message;
        let id = message.get("copy").and_then(Value::as_str)?.to_owned();
        let length = message.get("length").and_then(Value::as_u64)?;
        let offset = message.get("offset").and_then(Value::as_u64)?;
        let part = message
            .get("part")
            .and_then(Value::as_str)
            .and_then(|text| STANDARD.decode(text).ok())?;
        {
            let mut place = self.lock();
            match place.taking.as_ref() {
                _ if offset == 0 => {
                    place.taking = Some(Taking {
                        id: id.clone(),
                        length,
                        written: 0,
                    });
                }
                Some(taking)
                    if taking.id == id && taking.written == offset && taking.length == length => {}
                _ => return None,
            }
        }
        let file = self.copy_file(TAKING);
        let into = file.clone();
        let size = part.len() as u64;
        let wrote = tokio::task::spawn_blocking(move || write_part(&into, offset, &part)).await;
        if !matches!(wrote, Ok(Ok(()))) {
            self.lock().taking = None;
            return Some(Answered::Failed);
        }
        let written = offset + size;
        if written < length {
            if let Some(taking) = self.lock().taking.as_mut() {
                taking.written = written;
            }
            self.linked.hub.send(
                &heard.public_key,
                json!({ "kind": COPY_NEXT, "copy": id, "offset": written }),
            );
            self.lock().asked_at = Some(Instant::now());
            return Some(Answered::Copied);
        }
        self.lock().taking = None;
        let memory = Arc::clone(&self.memory);
        let installing = file.clone();
        let installed = tokio::task::spawn_blocking(move || memory.install(&installing)).await;
        let _ = std::fs::remove_file(&file);
        match installed {
            Ok(Ok(())) => Some(Answered::Copied),
            Ok(Err(error)) => {
                eprintln!("dotori: the copy of the memory graph did not go in: {error}");
                Some(Answered::Failed)
            }
            Err(_) => Some(Answered::Failed),
        }
    }
}

fn read_part(file: &Path, offset: u64) -> Result<Vec<u8>, String> {
    let fail = |error: std::io::Error| format!("{}: {error}", file.display());
    let mut opened = std::fs::File::open(file).map_err(fail)?;
    opened.seek(SeekFrom::Start(offset)).map_err(fail)?;
    let mut part = Vec::with_capacity(PART);
    opened
        .take(PART as u64)
        .read_to_end(&mut part)
        .map_err(fail)?;
    Ok(part)
}

fn write_part(file: &Path, offset: u64, part: &[u8]) -> Result<(), String> {
    let fail = |error: std::io::Error| format!("{}: {error}", file.display());
    let mut opened = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(offset == 0)
        .open(file)
        .map_err(fail)?;
    opened.seek(SeekFrom::Start(offset)).map_err(fail)?;
    opened.write_all(part).map_err(fail)?;
    opened.sync_all().map_err(fail)
}

#[cfg(test)]
#[path = "replication.test.rs"]
mod tests;
