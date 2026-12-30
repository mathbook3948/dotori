//! Embedding models that run on this PC, one for each language dotori speaks. A model is
//! downloaded on first use, loaded when a text needs a vector, and unloaded after a while unused.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use dotori_pinned::Pinned;
use rten::ModelOptions;
use rten::NodeId;
use rten::RunOptions;
use rten::ThreadPool;
use rten_tensor::NdTensor;
use rten_tensor::Tensor;
use rten_tensor::prelude::*;
use tokenizers::Tokenizer;
use tokenizers::TruncationParams;

use super::chunks;
use super::embedding::Near;
use super::embedding::Refused;
use super::embedding::Use;
use super::embedding::unit;

const IDLE: Duration = Duration::from_secs(300);
const WHAT: &str = "the embedding model";
const LONGEST_TOKENS: usize = 512;
const QUERY_THREADS: usize = 4;
const QUERY_FIRST: Duration = Duration::from_millis(20);

/// The model for the language dotori speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalModel {
    Korean,
    English,
}

#[derive(Clone, Copy)]
enum Pooling {
    Mean,
    First,
}

struct Source {
    path: &'static str,
    pinned: Pinned,
}

struct Model {
    name: &'static str,
    folder: &'static str,
    repository: &'static str,
    revision: &'static str,
    weights: Source,
    tokenizer: Source,
    query: &'static str,
    record: &'static str,
    pooling: Pooling,
    near: Near,
    said_at_home: &'static str,
}

const KOREAN: Model = Model {
    name: "local KoEn-E5-Tiny int8 292c09c",
    folder: "koen-e5-tiny-292c09c",
    repository: "exp-models/dragonkue-KoEn-E5-Tiny",
    revision: "292c09c78c71a3f00ed56ee0d1ed9f0d39182fc9",
    weights: Source {
        path: "onnx/model_qint8_arm64.onnx",
        pinned: Pinned {
            digest: "d463c9b1c29f3202d510e2836265d60f9e6e6dd518c5930ba865700646489bd4",
            size: 38_275_821,
        },
    },
    tokenizer: Source {
        path: "tokenizer.json",
        pinned: Pinned {
            digest: "a6dd38d692ac1caa6d5dbc195d92f1f978b5c74ec60e02ed15fdf04404742fe3",
            size: 2_931_715,
        },
    },
    query: "query: ",
    record: "passage: ",
    pooling: Pooling::Mean,
    near: Near {
        alone: 0.44,
        worded: 0.35,
        led: 0.49,
        cued: 0.43,
        home_less: 0.12,
    },
    said_at_home: include_str!("at_home/ko.txt"),
};

const ENGLISH: Model = Model {
    name: "local snowflake-arctic-embed-s int8 e596f50",
    folder: "arctic-embed-s-e596f50",
    repository: "Snowflake/snowflake-arctic-embed-s",
    revision: "e596f507467533e48a2e17c007f0e1dacc837b33",
    weights: Source {
        path: "onnx/model_int8.onnx",
        pinned: Pinned {
            digest: "f93ff225320628d2e88baf2a395cae791b0e3b27edf5c70bf7b312a4d3260c14",
            size: 34_015_111,
        },
    },
    tokenizer: Source {
        path: "tokenizer.json",
        pinned: Pinned {
            digest: "91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854",
            size: 711_649,
        },
    },
    query: "Represent this sentence for searching relevant passages: ",
    record: "",
    pooling: Pooling::First,
    near: Near {
        alone: 0.57,
        worded: 0.54,
        led: 0.57,
        cued: 0.60,
        home_less: 0.11,
    },
    said_at_home: include_str!("at_home/en.txt"),
};

impl LocalModel {
    fn model(self) -> &'static Model {
        match self {
            Self::Korean => &KOREAN,
            Self::English => &ENGLISH,
        }
    }

    /// The name of the model as the owner knows it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Korean => "KoEn-E5-Tiny",
            Self::English => "snowflake-arctic-embed-s",
        }
    }
}

/// A model on this PC, kept in its own folder under the folder of models.
pub(crate) struct Local {
    model: &'static Model,
    folder: PathBuf,
    fetching: tokio::sync::Mutex<()>,
    held: Arc<Mutex<Held>>,
    queries: Arc<AtomicUsize>,
}

#[derive(Default)]
struct Held {
    loaded: Option<Arc<Loaded>>,
    whole: Option<[(SystemTime, u64); 2]>,
    used: Option<Instant>,
    sweeping: bool,
}

struct Loaded {
    tokenizer: Tokenizer,
    graph: rten::Model,
    inputs: Vec<(NodeId, Input)>,
    output: NodeId,
    one: Arc<ThreadPool>,
    several: Arc<ThreadPool>,
}

#[derive(Clone, Copy)]
enum Input {
    Ids,
    Mask,
    Types,
}

impl Input {
    fn named(name: &str) -> Option<Self> {
        match name {
            "input_ids" => Some(Self::Ids),
            "attention_mask" => Some(Self::Mask),
            "token_type_ids" => Some(Self::Types),
            _ => None,
        }
    }
}

/// A query on its way. While one is, making vectors for records waits between texts.
#[derive(Debug)]
pub(crate) struct Asking(Arc<AtomicUsize>);

impl Asking {
    fn new(queries: &Arc<AtomicUsize>) -> Self {
        queries.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(queries))
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Local {
    pub(crate) fn new(model: LocalModel, models: &Path) -> Self {
        let model = model.model();
        Self {
            model,
            folder: models.join(model.folder),
            fetching: tokio::sync::Mutex::new(()),
            held: Arc::default(),
            queries: Arc::default(),
        }
    }

    pub(crate) fn name(&self) -> String {
        self.model.name.to_owned()
    }

    pub(crate) fn near(&self) -> Near {
        self.model.near
    }

    pub(crate) fn said_at_home(&self) -> Vec<String> {
        self.model.said_at_home.lines().map(str::to_owned).collect()
    }

    /// Downloads the model's files unless they are here, and checks the digests of what it
    /// downloads. A file found damaged when the model loads is removed, so the next call
    /// downloads it again.
    pub(crate) async fn prepare(&self) -> Result<(), String> {
        let _only = self.fetching.lock().await;
        for source in [&self.model.weights, &self.model.tokenizer] {
            let url = format!(
                "https://huggingface.co/{}/resolve/{}/{}",
                self.model.repository, self.model.revision, source.path
            );
            source
                .pinned
                .fetch(&url, &self.folder.join(source.path), WHAT)
                .await?;
        }
        Ok(())
    }

    fn ready(&self) -> bool {
        [&self.model.weights, &self.model.tokenizer]
            .iter()
            .all(|source| source.pinned.present(&self.folder.join(source.path)))
    }

    /// One unit-length vector per text, in the same order. The texts are run one after
    /// another, so memory stays the same however many there are. Another call runs beside this one.
    pub(crate) async fn embed(
        &self,
        texts: &[String],
        wanted: Use,
    ) -> Result<Vec<Vec<f32>>, Refused> {
        let prefix = match wanted {
            Use::Query | Use::Cue => self.model.query,
            Use::Record => self.model.record,
        };
        let texts: Vec<String> = texts.iter().map(|text| format!("{prefix}{text}")).collect();
        let queries = Arc::clone(&self.queries);
        let asking = matches!(wanted, Use::Query).then(|| Asking::new(&queries));
        let model = self.model;
        let folder = self.folder.clone();
        self.on_model(move |held| {
            let mut made = Vec::with_capacity(texts.len());
            for text in &texts {
                if asking.is_none() {
                    let_queries_first(&queries);
                }
                let loaded = loaded(held, model, &folder)?;
                let threads = if asking.is_some() {
                    &loaded.several
                } else {
                    &loaded.one
                };
                made.push(loaded.vector(text, model.pooling, threads)?);
            }
            Ok(made)
        })
        .await
    }

    /// The vectors of each record text, one for each piece of it, in the same order. A query
    /// goes first between any two pieces.
    pub(crate) async fn embed_records(
        &self,
        texts: &[String],
    ) -> Result<Vec<Vec<Vec<f32>>>, Refused> {
        let texts = texts.to_vec();
        let queries = Arc::clone(&self.queries);
        let model = self.model;
        let folder = self.folder.clone();
        self.on_model(move |held| {
            let mut made = Vec::with_capacity(texts.len());
            for text in &texts {
                let pieces = loaded(held, model, &folder)?.pieces(text, model.record);
                let mut vectors = Vec::with_capacity(pieces.len());
                for piece in &pieces {
                    let_queries_first(&queries);
                    let loaded = loaded(held, model, &folder)?;
                    vectors.push(loaded.vector(piece, model.pooling, &loaded.one)?);
                }
                made.push(vectors);
            }
            Ok(made)
        })
        .await
    }

    pub(crate) fn piece(&self, text: &str, at: usize) -> Option<String> {
        let loaded = lock(&self.held).loaded.clone()?;
        loaded
            .pieces(text, self.model.record)
            .get(at)?
            .strip_prefix(self.model.record)
            .map(str::to_owned)
    }

    async fn on_model<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Mutex<Held>) -> Result<T, Refused> + Send + 'static,
    ) -> Result<T, Refused> {
        if !self.ready() {
            return Err(Refused::from("the embedding model is not downloaded yet"));
        }
        let held = Arc::clone(&self.held);
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let made = work(&held);
            dotori_native::return_unused_memory();
            unload_later(&held, &runtime);
            made
        })
        .await
        .map_err(|error| Refused::from(error.to_string()))?
    }

    /// Loads the model unless it is loaded, for a query to come. Records wait while the returned
    /// query is held, so the query finds the model loaded and free.
    pub(crate) async fn ready_for_query(&self) -> Result<Asking, Refused> {
        let asking = Asking::new(&self.queries);
        let model = self.model;
        let folder = self.folder.clone();
        self.on_model(move |held| {
            loaded(held, model, &folder)?;
            Ok(())
        })
        .await?;
        Ok(asking)
    }
}

fn unload_later(held: &Arc<Mutex<Held>>, runtime: &tokio::runtime::Handle) {
    let mut state = lock(held);
    if !state.sweeping && state.loaded.is_some() {
        state.sweeping = true;
        runtime.spawn(unload_when_idle(Arc::clone(held)));
    }
}

fn let_queries_first(queries: &AtomicUsize) {
    while queries.load(Ordering::SeqCst) > 0 {
        std::thread::sleep(QUERY_FIRST);
    }
}

fn loaded(held: &Mutex<Held>, model: &Model, folder: &Path) -> Result<Arc<Loaded>, Refused> {
    let mut held = lock(held);
    let loaded = match &held.loaded {
        Some(loaded) => Arc::clone(loaded),
        None => {
            let written = written(model, folder)?;
            if held.whole != Some(written) {
                for source in [&model.weights, &model.tokenizer] {
                    source.pinned.verify(&folder.join(source.path), WHAT)?;
                }
                held.whole = Some(written);
            }
            Arc::new(load(model, folder)?)
        }
    };
    held.loaded = Some(Arc::clone(&loaded));
    held.used = Some(Instant::now());
    Ok(loaded)
}

fn written(model: &Model, folder: &Path) -> Result<[(SystemTime, u64); 2], String> {
    let written = |source: &Source| {
        std::fs::metadata(folder.join(source.path))
            .and_then(|file| Ok((file.modified()?, file.len())))
            .map_err(|error| format!("the embedding model cannot be read: {error}"))
    };
    Ok([written(&model.weights)?, written(&model.tokenizer)?])
}

impl Loaded {
    fn pieces(&self, text: &str, prefix: &str) -> Vec<String> {
        let count = |text: &str| {
            self.tokenizer
                .encode(text, false)
                .map_or(0, |encoding| encoding.get_ids().len())
        };
        let budget = chunks::SIZE.saturating_sub(count(prefix) + 2);
        chunks::pieces(text, budget, chunks::OVERLAP, &count)
            .into_iter()
            .map(|piece| format!("{prefix}{piece}"))
            .collect()
    }

    fn vector(
        &self,
        text: &str,
        pooling: Pooling,
        threads: &Arc<ThreadPool>,
    ) -> Result<Vec<f32>, Refused> {
        let encoding = self.tokenizer.encode(text, true).map_err(|error| Refused {
            detail: format!("the text cannot be split into tokens: {error}"),
            by_text: true,
        })?;
        let ids = encoding
            .get_ids()
            .iter()
            .map(|id| i32::try_from(*id))
            .collect::<Result<Vec<_>, _>>()
            .map_err(by_text)?;
        let count = ids.len();
        if count == 0 {
            return Err(Refused {
                detail: String::from("the text has no tokens"),
                by_text: true,
            });
        }
        let inputs = self
            .inputs
            .iter()
            .map(|(node, input)| {
                let values = match input {
                    Input::Ids => ids.clone(),
                    Input::Mask => vec![1; count],
                    Input::Types => vec![0; count],
                };
                (*node, NdTensor::from_data([1, count], values).into())
            })
            .collect();
        let options = RunOptions::default().with_thread_pool(Some(Arc::clone(threads)));
        let [hidden] = self
            .graph
            .run_n(inputs, [self.output], Some(options))
            .map_err(by_text)?;
        pool(&hidden.try_into().map_err(by_text)?, pooling)
    }
}

fn pool(hidden: &Tensor<f32>, pooling: Pooling) -> Result<Vec<f32>, Refused> {
    let &[1, tokens, width] = hidden.shape() else {
        return Err(by_text("the model gave an output of another shape"));
    };
    let vector = match pooling {
        Pooling::First => (0..width).map(|at| hidden[[0, 0, at]]).collect(),
        Pooling::Mean => (0..width)
            .map(|at| (0..tokens).map(|token| hidden[[0, token, at]]).sum::<f32>() / tokens as f32)
            .collect(),
    };
    unit(vector).map_err(by_text)
}

fn by_text(error: impl std::fmt::Display) -> Refused {
    Refused {
        detail: format!("the embedding model failed: {error}"),
        by_text: true,
    }
}

fn load(model: &Model, folder: &Path) -> Result<Loaded, String> {
    let graph = ModelOptions::with_all_ops()
        .enable_optimization(false)
        .load_file(folder.join(model.weights.path))
        .map_err(|error| format!("the embedding model cannot be read: {error}"))?;
    let inputs = graph
        .input_ids()
        .iter()
        .map(|node| {
            let name = graph
                .node_info(*node)
                .and_then(|info| info.name())
                .unwrap_or_default();
            Input::named(name)
                .map(|input| (*node, input))
                .ok_or_else(|| {
                    format!("the embedding model takes an input it does not know: {name}")
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let output = *graph
        .output_ids()
        .first()
        .ok_or("the embedding model gives no output")?;
    dotori_native::return_unused_memory();
    let mut tokenizer = Tokenizer::from_file(folder.join(model.tokenizer.path))
        .map_err(|error| format!("the tokenizer cannot be read: {error}"))?;
    tokenizer
        .with_truncation(Some(TruncationParams {
            max_length: LONGEST_TOKENS,
            ..TruncationParams::default()
        }))
        .map_err(|error| error.to_string())?
        .with_padding(None);
    dotori_native::return_unused_memory();
    Ok(Loaded {
        tokenizer,
        graph,
        inputs,
        output,
        one: Arc::new(ThreadPool::with_num_threads(1)),
        several: Arc::new(ThreadPool::with_num_threads(query_threads())),
    })
}

fn query_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| cores.get().min(QUERY_THREADS))
}

async fn unload_when_idle(held: Arc<Mutex<Held>>) {
    let mut wait = IDLE;
    loop {
        tokio::time::sleep(wait).await;
        let held = Arc::clone(&held);
        let left = tokio::task::spawn_blocking(move || {
            let mut held = lock(&held);
            let idle = held.used.map_or(IDLE, |used| used.elapsed());
            if idle < IDLE {
                return Some(IDLE - idle);
            }
            held.loaded = None;
            held.sweeping = false;
            drop(held);
            dotori_native::return_unused_memory();
            None
        })
        .await
        .unwrap_or(Some(IDLE));
        match left {
            Some(left) => wait = left,
            None => return,
        }
    }
}

fn lock(held: &Mutex<Held>) -> MutexGuard<'_, Held> {
    held.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
#[path = "local.test.rs"]
mod tests;
