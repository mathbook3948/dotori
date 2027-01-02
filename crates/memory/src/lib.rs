//! Memory: a graph of record nodes copied from the raw record and of facts that rest on them,
//! searched by words and by meaning. Record nodes can always be made again from the record.

#![forbid(unsafe_code)]

mod absorb;
mod alias;
mod analyzer;
mod area;
mod belong;
mod chunks;
mod cues;
mod dictionary;
mod embedding;
mod eval;
mod extracted;
mod facts;
mod graph;
mod group;
mod local;
mod map;
mod naming;
mod passages;
mod raw;
mod redo;
mod relink;
mod replication;
mod restyle;
mod talk;
mod vectors;

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::RwLock;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub use absorb::Parting;
pub use absorb::Tidying;
pub use alias::EntityCard;
pub use alias::EntityTidying;
use analyzer::Analyzer;
pub use area::Area;
pub use belong::Belonging;
pub use belong::Called;
pub use belong::GROUP;
pub use belong::Held;
pub use belong::Member;
pub use belong::NoBelonging;
pub use belong::Thing;
pub use cues::CUES;
pub use cues::Foreseen;
use embedding::Embedder;
pub use embedding::Embedding;
pub use embedding::EmbeddingConfig;
use embedding::Refused;
use embedding::Use;
pub use eval::Case;
pub use eval::HITS;
pub use eval::Method;
pub use eval::Report;
pub use eval::Score;
pub use extracted::Extracted;
pub use extracted::RecordLine;
pub use facts::EntityName;
pub use facts::Evidence;
pub use facts::FactDetail;
pub use facts::FactSource;
pub use facts::FoundFact;
pub use facts::FoundFacts;
pub use facts::MemoryOverview;
pub use facts::NewFact;
pub use facts::QueryTurn;
pub use facts::Replaced;
use graph::Gone;
use graph::Graph;
use graph::Hit;
pub use group::GroupCard;
pub use local::LocalModel;
pub use map::MapEntity;
pub use map::MapFact;
pub use map::MapGroup;
pub use map::MapLink;
pub use map::MemoryMap;
pub use map::Naming;
pub use naming::Known;
pub use naming::Named;
use raw::RawRecord;
pub use redo::Redo;
pub use relink::Linked;
pub use replication::Answer;
pub use replication::Mark;
pub use replication::lsn_of;
pub use restyle::OldFact;
pub use restyle::Reworded;
pub use talk::Line;

const BATCH: i64 = 200;
const FORGET_BATCH: usize = 200;
const DEFAULT_LIMIT: u64 = 10;
const MAX_LIMIT: u64 = 50;
const SHOWN: usize = 400;
const CANDIDATES: u64 = 50;
const EMBED_BATCH: i64 = 64;
const CUE_BATCH: i64 = 8;
const NO_WORDS: &str = "the query has no words to search for";
const NOT_WRITER: &str =
    "this PC does not write the memory graph now; the PC that runs the main session does";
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
    /// Starts as a copy of the graph another PC writes, which writes nothing here until
    /// [`Memory::lead`] makes this PC the writer.
    pub follows: bool,
    /// Opens the graph only to read it, beside the daemon that writes it. Nothing is written,
    /// and a graph not made yet is empty.
    pub read_only: bool,
}

/// Memory shared by its tools. The graph catches up with the raw record before every search.
pub struct Memory {
    config: MemoryConfig,
    embedder: RwLock<Current>,
    meaning_ready: AtomicBool,
    leading: tokio::sync::watch::Sender<bool>,
    holds_the_right: RwLock<Option<HoldsTheRight>>,
    filling: AtomicBool,
    wake_fill: Arc<tokio::sync::Notify>,
    on_erased: OnceLock<OnErased>,
    owes: tokio::sync::Notify,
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

struct State {
    graph: Option<Graph>,
    analyzer: Analyzer,
    dictionary_failed: bool,
    part: Part,
}

type OnErased = Box<dyn Fn(&[String]) + Send + Sync>;

type HoldsTheRight = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Part {
    Writes(String),
    Follows,
}

impl std::fmt::Debug for Memory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Memory")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl Memory {
    /// Unless it only reads, a background job copies new records into the graph, and with an
    /// embedding gives them vectors, after a model on this PC is downloaded. Words are split by
    /// a simpler rule until the Korean dictionary is in its folder, which
    /// [`Memory::fetch_dictionary`] downloads.
    pub fn new(config: MemoryConfig) -> Arc<Self> {
        let embedding = config.embedding.clone();
        let memory = Self::make(config, embedding);
        if tokio::runtime::Handle::try_current().is_ok() {
            if let Some(embedder) = memory.embedder() {
                prepare_later(embedder);
            }
            if !memory.config.read_only {
                memory.fill_later();
            }
        }
        memory
    }

    /// Starts downloading the Korean dictionary into its folder in the background, unless it is
    /// there. The next search or write after it arrives splits words by it.
    pub fn fetch_dictionary(&self) {
        let folder = self.config.dictionaries.clone();
        tokio::spawn(async move {
            if let Err(error) = dictionary::fetch(&folder).await {
                eprintln!("dotori: memory search uses a simpler word split: {error}");
            }
        });
    }

    /// Checks that the file at `path` is a memory graph this dotori reads.
    pub fn check(path: &std::path::Path) -> Result<(), String> {
        Graph::open_read_only(path)?
            .map(drop)
            .ok_or_else(|| String::from("there is no memory graph"))
    }

    /// Opens memory only to read it, with no background work. A graph that was never made is
    /// empty. Search matches words only until an embedding is given with
    /// [`Memory::use_embedding`].
    pub fn read_only(mut config: MemoryConfig) -> Arc<Self> {
        config.read_only = true;
        config.embedding = None;
        Self::make(config, None)
    }

    fn make(config: MemoryConfig, embedding: Option<Embedding>) -> Arc<Self> {
        let part = if config.follows {
            Part::Follows
        } else {
            Part::Writes(String::new())
        };
        Arc::new(Self {
            leading: tokio::sync::watch::Sender::new(!config.follows && !config.read_only),
            holds_the_right: RwLock::new(None),
            config,
            embedder: RwLock::new(Current::of(embedding)),
            meaning_ready: AtomicBool::new(false),
            filling: AtomicBool::new(false),
            wake_fill: Arc::new(tokio::sync::Notify::new()),
            on_erased: OnceLock::new(),
            owes: tokio::sync::Notify::new(),
            state: Mutex::new(State {
                graph: None,
                analyzer: Analyzer::default(),
                dictionary_failed: false,
                part,
            }),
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

    fn caught_up<'a>(&self, state: &'a mut State) -> Result<Option<&'a Graph>, String> {
        self.open(state)?;
        let writes = self.writes(&state.part);
        if writes {
            self.load_words(state);
        }
        let erased = match (&state.graph, &state.part) {
            (Some(graph), Part::Writes(writer)) if writes => {
                catch_up(graph, &self.config.record, &state.analyzer, writer).map_err(|error| {
                    format!("memory could not catch up with the record: {error}")
                })?
            }
            _ => Gone::default(),
        };
        self.tell_erased(erased.facts);
        if erased.any {
            self.compacted(state)?;
        }
        Ok(state.graph.as_ref())
    }

    fn worded<'a>(
        &self,
        state: &'a mut State,
    ) -> Result<Option<(&'a Graph, &'a Analyzer)>, String> {
        self.load_words(state);
        self.caught_up(state)?;
        Ok(state.graph.as_ref().map(|graph| (graph, &state.analyzer)))
    }

    fn worded_for_facts<'a>(
        &self,
        state: &'a mut State,
    ) -> Result<Option<(&'a Graph, &'a Analyzer)>, String> {
        self.load_words(state);
        self.open(state)?;
        let erased = match (&state.graph, &state.part) {
            (Some(graph), Part::Writes(writer)) if self.writes(&state.part) => {
                let erased = drop_forgotten(graph, &self.config.record, writer)?;
                graph.use_analyzer(&state.analyzer)?;
                erased
            }
            _ => Gone::default(),
        };
        self.tell_erased(erased.facts);
        if erased.any {
            self.compacted(state)?;
        }
        Ok(state.graph.as_ref().map(|graph| (graph, &state.analyzer)))
    }

    fn load_words(&self, state: &mut State) {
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
    }

    fn compacted(&self, state: &mut State) -> Result<(), String> {
        if let Some(graph) = state.graph.as_ref() {
            graph.compact()?;
        }
        state.graph = None;
        self.open(state)
    }

    fn open(&self, state: &mut State) -> Result<(), String> {
        if state.graph.is_some() {
            return Ok(());
        }
        if self.config.read_only {
            state.graph = Graph::open_read_only(&self.config.graph)?;
            return Ok(());
        }
        let writes = self.writes(&state.part);
        let graph = Graph::open(&self.config.graph, !writes)?;
        let takes_its_part = writes || state.part == Part::Follows;
        if takes_its_part && let Err(error) = graph.take(&state.part) {
            state.part = Part::Follows;
            self.leading.send_replace(false);
            return Err(error);
        }
        state.graph = Some(graph);
        Ok(())
    }

    fn writes(&self, part: &Part) -> bool {
        !self.config.read_only && matches!(part, Part::Writes(_)) && self.has_the_right()
    }

    fn has_the_right(&self) -> bool {
        self.holds_the_right
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_none_or(|holds| holds())
    }

    fn writer<'a>(&self, state: &'a mut State) -> Result<(&'a Graph, &'a Analyzer), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        if !self.writes(&state.part) {
            return Err(String::from(NOT_WRITER));
        }
        self.worded(state)?
            .ok_or_else(|| String::from("the memory graph is not open"))
    }

    async fn fill_once(self: &Arc<Self>) -> Result<bool, String> {
        let embedder = self.embedder();
        let model = embedder.as_ref().map(|embedder| embedder.name());
        let tells_near = embedder.as_ref().is_some_and(|it| it.near().is_some());
        let memory = Arc::clone(self);
        let wanted = model.clone();
        let (records, facts, cued, last) = tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let follows = !memory.writes(&state.part);
            if let Err(error) = memory.redo(&mut state) {
                eprintln!("dotori: memory waits to write what another graph lost: {error}");
            }
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok((Vec::new(), Vec::new(), Vec::new(), None));
            };
            let Some(model) = wanted else {
                return Ok((Vec::new(), Vec::new(), Vec::new(), None));
            };
            if follows {
                if graph.any_vector(&model)? {
                    memory.ready_for(&model);
                }
                return Ok((Vec::new(), Vec::new(), Vec::new(), None));
            }
            graph.use_model(&model)?;
            graph.use_chunking()?;
            if graph.any_vector(&model)? {
                memory.ready_for(&model);
            }
            let facts = graph.facts_waiting_for_vectors(&model, EMBED_BATCH)?;
            let (records, last) = graph.waiting_for_vectors(&model, EMBED_BATCH)?;
            let cued = if tells_near {
                graph.cues_waiting_for_vectors(&model, CUE_BATCH)?
            } else {
                Vec::new()
            };
            Ok::<_, String>((records, facts, cued, last))
        })
        .await
        .map_err(|error| error.to_string())??;
        let (Some(embedder), Some(model)) = (embedder, model) else {
            return Ok(false);
        };
        if last.is_none() && facts.is_empty() && cued.is_empty() {
            return Ok(false);
        }
        embedder.prepare().await?;
        let embedding: &Embedder = &embedder;
        let made_records = made(records, |texts| async move {
            embedding.embed_records(&texts).await
        })
        .await?;
        let made_facts = made(facts.clone(), |texts| async move {
            embedding.embed(&texts, Use::Record).await
        })
        .await?;
        let mut made_cues = Vec::new();
        for cued in cued {
            let mut vectors = embedding
                .embed(std::slice::from_ref(&cued.text), Use::Record)
                .await?;
            vectors.extend(embedding.embed(&cued.cues, Use::Cue).await?);
            let at_home = if cued.home {
                embedding.embed(&embedding.said_at_home(), Use::Cue).await?
            } else {
                Vec::new()
            };
            made_cues.push((cued, vectors, at_home));
        }
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let state = memory.lock();
            if !memory.embedder().is_some_and(|now| now.name() == model)
                || !memory.writes(&state.part)
            {
                return Ok(());
            }
            let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
            if let Some(last) = last {
                graph.store_vectors(&model, &made_records, last)?;
            }
            let tried: Vec<String> = facts.into_iter().map(|(id, _)| id).collect();
            graph.store_fact_vectors(&model, &made_facts, &tried)?;
            for (cued, vectors, at_home) in &made_cues {
                graph.store_cue_vectors(&model, cued, vectors, at_home)?;
            }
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
    /// On a PC that only follows another's graph, or that lost the right to write it, it does
    /// nothing, since the erasures arrive with the writer's graph.
    pub fn drop_forgotten(&self) -> Result<(), String> {
        if self.config.read_only {
            return Ok(());
        }
        let mut state = self.lock();
        let Part::Writes(writer) = state.part.clone() else {
            return Ok(());
        };
        if !self.writes(&state.part) {
            return Ok(());
        }
        let graph = self.writable(&mut state)?;
        let erased = drop_forgotten(graph, &self.config.record, &writer)?;
        self.tell_erased(erased.facts);
        if erased.any {
            self.compacted(&mut state)?;
        }
        Ok(())
    }

    /// Calls `told` with the numbers of the facts that were erased, each time some are, the ones
    /// another PC asked this one to erase included. Memory waits for it, so it must not call
    /// memory and must be quick. Only the first caller is told.
    pub fn on_erased(&self, told: impl Fn(&[String]) + Send + Sync + 'static) {
        let _ = self.on_erased.set(Box::new(told));
    }

    fn tell_erased(&self, facts: Vec<String>) {
        if let Some(told) = self.on_erased.get().filter(|_| !facts.is_empty()) {
            told(&facts);
        }
    }

    fn writable<'a>(&self, state: &'a mut State) -> Result<&'a Graph, String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        if !self.writes(&state.part) {
            return Err(String::from(NOT_WRITER));
        }
        self.open(state)?;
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
        let Some((graph, analyzer)) = self.worded(state)? else {
            return Ok(None);
        };
        if graph.no_records()? {
            return Ok(None);
        }
        let terms = analyzer.terms(query);
        let (by_meaning, note) = meaning.map_or((None, None), |meaning| {
            meaning.nearest(|model, wanted| graph.nearest_records(model, wanted, CANDIDATES))
        });
        let (by_meaning, pieces) = by_meaning.map_or((None, HashMap::new()), |found| {
            let ids = found.iter().map(|(id, _)| id.clone()).collect();
            (Some(ids), found.into_iter().collect())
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
            graph.by_words("record_words", &graph::any_of(&terms), wanted)?
        };
        Ok(Some(Ranked {
            by_words,
            by_meaning,
            pieces,
            note,
        }))
    }

    fn found(&self, query: &str, limit: u64, meaning: Option<Meaning>) -> Result<String, String> {
        let mut state = self.lock();
        let Some(Ranked {
            by_words,
            by_meaning,
            pieces,
            note,
        }) = self.ranked(&mut state, query, limit, meaning.clone())?
        else {
            return Ok(String::from("Nothing is recorded yet."));
        };
        let facts = self.ranked_facts(&mut state, query, limit, meaning, facts::Among::All)?;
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
        let terms = state.analyzer.terms(query);
        let embedder = self.embedder();
        shown.extend(graph.hits(&ids)?.iter().map(|hit| {
            let text = hit.text.as_deref().unwrap_or_default();
            let near = pieces.get(&hit.record).and_then(|piece| {
                let embedder = embedder.as_ref()?;
                near_piece(embedder, hit.sender.as_deref(), text, *piece)
            });
            hit.line(&passages::shown(
                text,
                &terms,
                &state.analyzer,
                near.as_deref(),
            ))
        }));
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

const PLAIN_TEXT: &str = "hello";

async fn made<T, Made: Future<Output = Result<Vec<T>, Refused>>>(
    texts: Vec<(String, String)>,
    embed: impl Fn(Vec<String>) -> Made,
) -> Result<Vec<(String, T)>, String> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let wording: Vec<String> = texts.iter().map(|(_, text)| text.clone()).collect();
    match embed(wording).await {
        Ok(vectors) => Ok(texts.into_iter().map(|(id, _)| id).zip(vectors).collect()),
        Err(refused) if refused.by_text => {
            let mut made = Vec::new();
            for (id, text) in texts {
                match embed(vec![text]).await {
                    Ok(mut vectors) => made.extend(vectors.pop().map(|vector| (id, vector))),
                    Err(refused) if refused.by_text => {
                        eprintln!("dotori: {id} gets no vector: {}", refused.detail);
                    }
                    Err(refused) => return Err(refused.detail),
                }
            }
            if made.is_empty()
                && let Err(refused) = embed(vec![String::from(PLAIN_TEXT)]).await
            {
                return Err(refused.detail);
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
    fn nearest<T>(
        self,
        find: impl FnOnce(&str, &[f32]) -> Result<Vec<T>, String>,
    ) -> (Option<Vec<T>>, Option<String>) {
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
    pieces: HashMap<String, usize>,
    note: Option<String>,
}

impl Hit {
    fn line(&self, shown: &str) -> String {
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
        format!(
            "[record {}] {}{place}, {who}: {shown}",
            self.record,
            when(self.at_ms)
        )
    }
}

fn near_piece(
    embedder: &Embedder,
    sender: Option<&str>,
    text: &str,
    piece: usize,
) -> Option<String> {
    if text.chars().count() <= SHOWN {
        return None;
    }
    let near = embedder.piece(&graph::spoken(sender, text), piece)?;
    let named = graph::spoken(sender, "");
    Some(near.strip_prefix(&named).unwrap_or(&near).to_owned())
}

fn catch_up(
    graph: &Graph,
    folder: &Path,
    analyzer: &Analyzer,
    writer: &str,
) -> Result<Gone, String> {
    let erased = drop_forgotten(graph, folder, writer)?;
    graph.use_analyzer(analyzer)?;
    copy_records(graph, folder, analyzer, writer)?;
    while graph.reword_some(analyzer)? {}
    Ok(erased)
}

fn copy_records(
    graph: &Graph,
    folder: &Path,
    analyzer: &Analyzer,
    writer: &str,
) -> Result<(), String> {
    let read = |error: rusqlite::Error| format!("the raw record: {error}");
    for (year, file) in raw::years(folder).map_err(read)? {
        let name = graph::place(writer, &year);
        loop {
            let arrived = graph::cursor(&graph.meta()?.arrived, &name);
            let rows = raw::arrived_after(&file, arrived, BATCH).map_err(read)?;
            let Some(last) = rows.last().map(|(seq, _)| *seq) else {
                break;
            };
            let records: Vec<RawRecord> = rows.into_iter().map(|(_, record)| record).collect();
            graph.add_records(&name, last, &records, analyzer)?;
        }
    }
    Ok(())
}

fn drop_forgotten(graph: &Graph, folder: &Path, writer: &str) -> Result<Gone, String> {
    let read = |error: rusqlite::Error| format!("the raw record: {error}");
    let mut erased = Gone::default();
    for (year, file) in raw::years(folder).map_err(read)? {
        let name = graph::place(writer, &year);
        let seen = graph::cursor(&graph.meta()?.forgotten, &name);
        let rows = raw::forgotten_after(&file, seen).map_err(read)?;
        for chunk in rows.chunks(FORGET_BATCH) {
            let Some((last, _)) = chunk.last() else {
                continue;
            };
            let ids: Vec<String> = chunk.iter().map(|(_, id)| id.clone()).collect();
            let gone = graph.forget(&name, *last, &ids)?;
            erased.any |= gone.any;
            erased.facts.extend(gone.facts);
        }
    }
    Ok(erased)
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

#[cfg(test)]
#[path = "attach.test.rs"]
mod attach;
