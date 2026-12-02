//! Memory: a graph of record nodes copied from the raw record and of facts that rest on them,
//! searched by words and by meaning. Record nodes can always be made again from the record.

#![forbid(unsafe_code)]

mod analyzer;
mod copies;
mod dictionary;
mod embedding;
mod eval;
mod extracted;
mod facts;
mod graph;
mod local;
mod raw;
mod vectors;

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::RwLock;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::Value;

use analyzer::Analyzer;
pub use copies::SharedVector;
use embedding::Embedder;
pub use embedding::Embedding;
pub use embedding::EmbeddingConfig;
use embedding::Use;
pub use embedding::from_bytes;
pub use embedding::to_bytes;
pub use eval::Case;
pub use eval::HITS;
pub use eval::Method;
pub use eval::Report;
pub use eval::Score;
pub use extracted::Extracted;
pub use extracted::Unread;
pub use facts::EntityName;
pub use facts::FactSource;
pub use facts::FoundFact;
pub use facts::FoundFacts;
pub use facts::NewFact;
use graph::Graph;
use graph::Hit;
pub use local::LocalModel;
use raw::RawRecord;

const BATCH: i64 = 200;
const FORGET_BATCH: usize = 200;
const DEFAULT_LIMIT: u64 = 10;
const MAX_LIMIT: u64 = 50;
const SHOWN: usize = 400;
const CANDIDATES: u64 = 50;
const EMBED_BATCH: i64 = 64;
const NO_WORDS: &str = "the query has no words to search for";
const QUERY_WAIT: Duration = Duration::from_secs(15);
const BATCH_PAUSE: Duration = Duration::from_secs(1);
const FILL_PAUSE: Duration = Duration::from_secs(30);
const FAILED_PAUSE: Duration = Duration::from_secs(300);

/// Where memory reads the raw record, keeps its graph, and keeps dictionaries. The record is a
/// folder with one SQLite file per year.
#[derive(Clone, Debug)]
pub struct MemoryConfig {
    pub record: PathBuf,
    pub graph: PathBuf,
    pub dictionaries: PathBuf,
    /// What makes vectors. Without it, memory search matches words only.
    pub embedding: Option<Embedding>,
    /// A file that says whether this PC makes vectors, when the owner's PCs share that job.
    /// Without it, this PC makes them.
    pub jobs: Option<PathBuf>,
    /// Opens the graph only to read it, beside the daemon that writes it. Nothing is written,
    /// and a graph not made yet is empty.
    pub read_only: bool,
}

/// Memory shared by its tools. The graph catches up with the raw record before every search.
pub struct Memory {
    config: MemoryConfig,
    embedder: RwLock<Current>,
    meaning_ready: AtomicBool,
    filling: AtomicBool,
    wake_fill: Arc<tokio::sync::Notify>,
    state: Mutex<State>,
}

struct Current {
    embedding: Option<Embedding>,
    embedder: Option<Arc<Embedder>>,
}

impl Current {
    fn of(embedding: Option<Embedding>) -> Self {
        let embedder = embedding
            .clone()
            .and_then(|embedding| match Embedder::new(embedding) {
                Ok(embedder) => Some(Arc::new(embedder)),
                Err(error) => {
                    eprintln!("dotori: memory search matches words only: {error}");
                    None
                }
            });
        Self {
            embedding,
            embedder,
        }
    }
}

#[derive(Default)]
struct State {
    graph: Option<Graph>,
    analyzer: Analyzer,
    dictionary_failed: bool,
}

impl std::fmt::Debug for Memory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Memory")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl Memory {
    /// Starts fetching the Korean dictionary in the background. Until it arrives, words are
    /// split by a simpler rule. Unless it only reads, a background job copies new records into
    /// the graph, and with an embedding gives them vectors, after a model on this PC is
    /// downloaded.
    pub fn new(config: MemoryConfig) -> Arc<Self> {
        let embedding = config.embedding.clone();
        let memory = Self::make(config, embedding);
        let folder = memory.config.dictionaries.clone();
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::spawn(async move {
                if let Err(error) = dictionary::fetch(&folder).await {
                    eprintln!("dotori: memory search uses a simpler word split: {error}");
                }
            });
            if let Some(embedder) = memory.embedder() {
                prepare_later(embedder);
            }
            if !memory.config.read_only {
                memory.fill_later();
            }
        }
        memory
    }

    fn make(config: MemoryConfig, embedding: Option<Embedding>) -> Arc<Self> {
        Arc::new(Self {
            config,
            embedder: RwLock::new(Current::of(embedding)),
            meaning_ready: AtomicBool::new(false),
            filling: AtomicBool::new(false),
            wake_fill: Arc::new(tokio::sync::Notify::new()),
            state: Mutex::new(State::default()),
        })
    }

    /// Uses `embedding` from now on, while running. The same one changes nothing. A new one waits
    /// for its vectors before search by meaning uses it, and the background job drops the other
    /// model's vectors and makes them again.
    pub fn use_embedding(self: &Arc<Self>, embedding: Option<Embedding>) {
        let embedder = {
            let mut current = self
                .embedder
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if current.embedding == embedding {
                return;
            }
            *current = Current::of(embedding);
            self.meaning_ready.store(false, Ordering::SeqCst);
            current.embedder.clone()
        };
        if tokio::runtime::Handle::try_current().is_ok()
            && let Some(embedder) = embedder
        {
            prepare_later(embedder);
            self.wake_fill.notify_one();
        }
    }

    fn embedder(&self) -> Option<Arc<Embedder>> {
        self.embedder
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .embedder
            .clone()
    }

    fn ready_for(&self, model: &str) {
        let current = self
            .embedder
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current
            .embedder
            .as_ref()
            .is_some_and(|embedder| embedder.name() == model)
        {
            self.meaning_ready.store(true, Ordering::SeqCst);
        }
    }

    fn fill_later(self: &Arc<Self>) {
        if !self.filling.swap(true, Ordering::SeqCst) {
            tokio::spawn(fill(Arc::downgrade(self)));
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn caught_up<'a>(
        &self,
        state: &'a mut State,
    ) -> Result<Option<(&'a Graph, &'a Analyzer)>, String> {
        if state.graph.is_none() {
            state.graph = if self.config.read_only {
                Graph::open_read_only(&self.config.graph)?
            } else {
                Some(Graph::open(&self.config.graph)?)
            };
        }
        if matches!(state.analyzer, Analyzer::Plain)
            && !state.dictionary_failed
            && dictionary::ready(&self.config.dictionaries)
        {
            match Analyzer::korean(&dictionary::path(&self.config.dictionaries)) {
                Ok(korean) => state.analyzer = korean,
                Err(error) => {
                    state.dictionary_failed = true;
                    eprintln!("dotori: memory search keeps a simpler word split: {error}");
                }
            }
        }
        let State {
            graph, analyzer, ..
        } = state;
        let Some(graph) = graph.as_ref() else {
            return Ok(None);
        };
        if !self.config.read_only {
            catch_up(graph, &self.config.record, analyzer)
                .map_err(|error| format!("memory could not catch up with the record: {error}"))?;
        }
        Ok(Some((graph, analyzer)))
    }

    async fn fill_once(self: &Arc<Self>) -> Result<bool, String> {
        let embedder = self.embedder();
        let model = embedder.as_ref().map(|embedder| embedder.name());
        let memory = Arc::clone(self);
        let wanted = model.clone();
        let (records, facts, last) = tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some((graph, _)) = memory.caught_up(&mut state)? else {
                return Ok((Vec::new(), Vec::new(), None));
            };
            let Some(model) = wanted else {
                return Ok((Vec::new(), Vec::new(), None));
            };
            graph.use_model(&model)?;
            if graph.merge_copies(&model)? || graph.any_vector(&model)? {
                memory.ready_for(&model);
            }
            let facts = graph.facts_waiting_for_vectors(&model, EMBED_BATCH)?;
            if !makes_vectors(memory.config.jobs.as_deref()) {
                return Ok((Vec::new(), facts, None));
            }
            let (records, last) = graph.waiting_for_vectors(&model, EMBED_BATCH)?;
            Ok::<_, String>((records, facts, last))
        })
        .await
        .map_err(|error| error.to_string())??;
        let (Some(embedder), Some(model)) = (embedder, model) else {
            return Ok(false);
        };
        if last.is_none() && facts.is_empty() {
            return Ok(false);
        }
        embedder.prepare().await?;
        let made_records = made(&embedder, records).await?;
        let made_facts = made(&embedder, facts.clone()).await?;
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let state = memory.lock();
            if !memory.embedder().is_some_and(|now| now.name() == model) {
                return Ok(());
            }
            let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
            if let Some(last) = last {
                graph.store_vectors(&model, &made_records, last)?;
            }
            let tried: Vec<String> = facts.into_iter().map(|(id, _)| id).collect();
            graph.store_fact_vectors(&model, &made_facts, &tried)?;
            if !made_records.is_empty() || !made_facts.is_empty() {
                memory.ready_for(&model);
            }
            Ok::<(), String>(())
        })
        .await
        .map_err(|error| error.to_string())??;
        Ok(true)
    }

    /// Erases from the graph every record the raw record has forgotten since the last time,
    /// with the facts that rest on them alone, without waiting for the next search.
    pub fn drop_forgotten(&self) -> Result<(), String> {
        if self.config.read_only {
            return Ok(());
        }
        let mut state = self.lock();
        let graph = self.writable(&mut state)?;
        drop_forgotten(graph, &self.config.record)
    }

    fn writable<'a>(&self, state: &'a mut State) -> Result<&'a Graph, String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        if state.graph.is_none() {
            state.graph = Some(Graph::open(&self.config.graph)?);
        }
        state
            .graph
            .as_ref()
            .ok_or_else(|| String::from("the memory graph is not open"))
    }

    /// Finds the `limit` facts and the `limit` records that best match `query`, by its words and,
    /// once the vectors of the embedding are ready, by its meaning, as one line each, facts
    /// first.
    pub async fn search(self: &Arc<Self>, query: String, limit: u64) -> Result<String, String> {
        let meaning = self.meaning_of(&query).await;
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || memory.found(&query, limit, meaning))
            .await
            .map_err(|error| error.to_string())?
    }

    async fn meaning_of(&self, query: &str) -> Option<Meaning> {
        let embedder = self.embedder()?;
        if !self.meaning_ready.load(Ordering::SeqCst) {
            return None;
        }
        Some(Meaning {
            model: embedder.name(),
            wanted: wanted(&embedder, query).await,
        })
    }

    fn ranked(
        &self,
        state: &mut State,
        query: &str,
        limit: u64,
        meaning: Option<Meaning>,
    ) -> Result<Option<Ranked>, String> {
        let Some((graph, analyzer)) = self.caught_up(state)? else {
            return Ok(None);
        };
        if graph.no_records()? {
            return Ok(None);
        }
        let terms = analyzer.terms(query);
        let (by_meaning, note) = meaning.map_or((None, None), |meaning| {
            meaning.nearest(|model, wanted| graph.records_by_meaning(model, wanted, CANDIDATES))
        });
        if terms.is_empty() && by_meaning.is_none() {
            return Err(String::from(NO_WORDS));
        }
        let by_words = if terms.is_empty() {
            Vec::new()
        } else {
            let wanted = if by_meaning.is_some() {
                CANDIDATES
            } else {
                limit
            };
            graph.records_by_words(&graph::any_of(&terms), wanted)?
        };
        Ok(Some(Ranked {
            by_words,
            by_meaning,
            note,
        }))
    }

    fn found(&self, query: &str, limit: u64, meaning: Option<Meaning>) -> Result<String, String> {
        let mut state = self.lock();
        let Some(Ranked {
            by_words,
            by_meaning,
            note,
        }) = self.ranked(&mut state, query, limit, meaning.clone())?
        else {
            return Ok(String::from("Nothing is recorded yet."));
        };
        let facts = self.ranked_facts(&mut state, query, limit, meaning)?;
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        let count = usize::try_from(limit).unwrap_or(MAX_LIMIT as usize);
        let ids = match by_meaning {
            Some(by_meaning) => vectors::fuse(&[by_words, by_meaning], count),
            None => by_words,
        };
        let note = note.or(facts.note);
        if ids.is_empty() && facts.facts.is_empty() {
            let mut nothing = String::from("Nothing in memory matches.");
            if let Some(note) = note {
                nothing = format!("{nothing}\n{note}");
            }
            return Ok(nothing);
        }
        let mut shown: Vec<String> = facts.facts.iter().map(FoundFact::line).collect();
        shown.extend(graph.hits(&ids)?.iter().map(Hit::line));
        shown.extend(note);
        Ok(shown.join("\n"))
    }
}

async fn wanted(embedder: &Embedder, query: &str) -> Result<Vec<f32>, String> {
    match tokio::time::timeout(
        QUERY_WAIT,
        embedder.embed(
            &[query.chars().take(vectors::LONGEST).collect()],
            Use::Query,
        ),
    )
    .await
    {
        Ok(Ok(mut vectors)) => vectors.pop().ok_or_else(|| String::from("no vector")),
        Ok(Err(refused)) => Err(refused.detail),
        Err(_) => Err(String::from("the embedding took too long")),
    }
}

async fn made(
    embedder: &Embedder,
    texts: Vec<(String, String)>,
) -> Result<Vec<(String, Vec<f32>)>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let wording: Vec<String> = texts.iter().map(|(_, text)| text.clone()).collect();
    match embedder.embed(&wording, Use::Record).await {
        Ok(vectors) => Ok(texts.into_iter().map(|(id, _)| id).zip(vectors).collect()),
        Err(refused) if refused.by_text => {
            let mut made = Vec::new();
            for (id, text) in texts {
                match embedder
                    .embed(std::slice::from_ref(&text), Use::Record)
                    .await
                {
                    Ok(mut vectors) => made.extend(vectors.pop().map(|vector| (id, vector))),
                    Err(refused) if refused.by_text => {
                        eprintln!("dotori: {id} gets no vector: {}", refused.detail);
                    }
                    Err(refused) => return Err(refused.detail),
                }
            }
            Ok(made)
        }
        Err(refused) => Err(refused.detail),
    }
}

fn prepare_later(embedder: Arc<Embedder>) {
    tokio::spawn(async move {
        if let Err(error) = embedder.prepare().await {
            eprintln!("dotori: memory search waits for its embedding model: {error}");
        }
    });
}

async fn fill(memory: Weak<Memory>) {
    let mut reported = None;
    loop {
        let Some(strong) = memory.upgrade() else {
            return;
        };
        let pause = match strong.fill_once().await {
            Ok(true) => BATCH_PAUSE,
            Ok(false) => FILL_PAUSE,
            Err(error) => {
                if reported.as_ref() != Some(&error) {
                    eprintln!("dotori: memory waits to catch up: {error}");
                    reported = Some(error);
                }
                FAILED_PAUSE
            }
        };
        let wake_fill = Arc::clone(&strong.wake_fill);
        drop(strong);
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = wake_fill.notified() => {}
        }
    }
}

#[derive(Clone)]
struct Meaning {
    model: String,
    wanted: Result<Vec<f32>, String>,
}

impl Meaning {
    fn nearest(
        self,
        find: impl FnOnce(&str, &[f32]) -> Result<Vec<String>, String>,
    ) -> (Option<Vec<String>>, Option<String>) {
        match self.wanted.and_then(|wanted| find(&self.model, &wanted)) {
            Ok(found) => (Some(found), None),
            Err(error) => (
                None,
                Some(format!(
                    "(Only words were matched: search by meaning failed. {error})"
                )),
            ),
        }
    }
}

struct Ranked {
    by_words: Vec<String>,
    by_meaning: Option<Vec<String>>,
    note: Option<String>,
}

impl Hit {
    fn line(&self) -> String {
        let who = match (&self.sender, &self.role) {
            (Some(sender), Some(role)) => format!("{sender} ({role})"),
            _ if self.kind == "acted" => String::from("dotori"),
            _ => self.kind.clone(),
        };
        let place = match (&self.channel, &self.place) {
            (Some(channel), Some(place)) => format!(" in {channel} {place}"),
            (Some(channel), None) => format!(" in {channel}"),
            _ => String::new(),
        };
        let text = self.text.as_deref().unwrap_or_default().replace('\n', " ");
        let mut cut: String = text.chars().take(SHOWN).collect();
        if cut.len() < text.len() {
            cut.push('…');
        }
        format!(
            "[record {}] {}{place}, {who}: {cut}",
            self.record,
            when(self.at_ms)
        )
    }
}

fn makes_vectors(jobs: Option<&Path>) -> bool {
    let Some(jobs) = jobs else {
        return true;
    };
    match std::fs::read_to_string(jobs) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|jobs| jobs.get("vectors").and_then(Value::as_bool))
            .unwrap_or(true),
        Err(_) => true,
    }
}

fn catch_up(graph: &Graph, folder: &Path, analyzer: &Analyzer) -> Result<(), String> {
    drop_forgotten(graph, folder)?;
    graph.use_analyzer(analyzer)?;
    copy_records(graph, folder, analyzer)?;
    while graph.reword_some(analyzer)? {}
    Ok(())
}

fn copy_records(graph: &Graph, folder: &Path, analyzer: &Analyzer) -> Result<(), String> {
    let read = |error: rusqlite::Error| format!("the raw record: {error}");
    for (name, year) in raw::years(folder).map_err(read)? {
        loop {
            let arrived = graph::cursor(&graph.meta()?.arrived, &name);
            let rows = raw::arrived_after(&year, arrived, BATCH).map_err(read)?;
            let Some(last) = rows.last().map(|(seq, _)| *seq) else {
                break;
            };
            let records: Vec<RawRecord> = rows.into_iter().map(|(_, record)| record).collect();
            graph.add_records(&name, last, &records, analyzer)?;
        }
    }
    Ok(())
}

fn drop_forgotten(graph: &Graph, folder: &Path) -> Result<(), String> {
    let read = |error: rusqlite::Error| format!("the raw record: {error}");
    let mut erased = false;
    for (name, year) in raw::years(folder).map_err(read)? {
        let seen = graph::cursor(&graph.meta()?.forgotten, &name);
        let rows = raw::forgotten_after(&year, seen).map_err(read)?;
        for chunk in rows.chunks(FORGET_BATCH) {
            let Some((last, _)) = chunk.last() else {
                continue;
            };
            let ids: Vec<String> = chunk.iter().map(|(_, id)| id.clone()).collect();
            erased |= graph.forget(&name, *last, &ids)?;
        }
    }
    if erased {
        graph.compact()?;
    }
    Ok(())
}

fn when(at_ms: i64) -> String {
    let seconds = at_ms.div_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        of_day / 3600,
        of_day % 3600 / 60
    )
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
