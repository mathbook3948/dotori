//! Embedding models that run on this PC, one for each language dotori speaks. A model is
//! downloaded on first use, loaded when a text needs a vector, and unloaded after a while unused.

use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use sha2::Digest;
use sha2::Sha256;
use tokenizers::Tokenizer;
use tokenizers::TruncationParams;
use tract_onnx::prelude::*;

use super::chunks;
use super::embedding::Refused;
use super::embedding::Use;
use super::embedding::unit;

const IDLE: Duration = Duration::from_secs(300);
const WAIT: Duration = Duration::from_secs(1800);
const LONGEST_TOKENS: usize = 512;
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
    digest: &'static str,
    size: u64,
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
}

const KOREAN: Model = Model {
    name: "local KoEn-E5-Tiny int8 292c09c",
    folder: "koen-e5-tiny-292c09c",
    repository: "exp-models/dragonkue-KoEn-E5-Tiny",
    revision: "292c09c78c71a3f00ed56ee0d1ed9f0d39182fc9",
    weights: Source {
        path: "onnx/model_qint8_arm64.onnx",
        digest: "d463c9b1c29f3202d510e2836265d60f9e6e6dd518c5930ba865700646489bd4",
        size: 38_275_821,
    },
    tokenizer: Source {
        path: "tokenizer.json",
        digest: "a6dd38d692ac1caa6d5dbc195d92f1f978b5c74ec60e02ed15fdf04404742fe3",
        size: 2_931_715,
    },
    query: "query: ",
    record: "passage: ",
    pooling: Pooling::Mean,
};

const ENGLISH: Model = Model {
    name: "local snowflake-arctic-embed-s int8 e596f50",
    folder: "arctic-embed-s-e596f50",
    repository: "Snowflake/snowflake-arctic-embed-s",
    revision: "e596f507467533e48a2e17c007f0e1dacc837b33",
    weights: Source {
        path: "onnx/model_int8.onnx",
        digest: "f93ff225320628d2e88baf2a395cae791b0e3b27edf5c70bf7b312a4d3260c14",
        size: 34_015_111,
    },
    tokenizer: Source {
        path: "tokenizer.json",
        digest: "91f1def9b9391fdabe028cd3f3fcc4efd34e5d1f08c3bf2de513ebb5911a1854",
        size: 711_649,
    },
    query: "Represent this sentence for searching relevant passages: ",
    record: "",
    pooling: Pooling::First,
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
    loaded: Option<Loaded>,
    used: Option<Instant>,
    sweeping: bool,
}

struct Loaded {
    tokenizer: Tokenizer,
    plan: Arc<TypedRunnableModel>,
    inputs: Vec<Input>,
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

    /// Downloads the model's files unless they are here, and checks the digests of what it
    /// downloads. A file found damaged when the model loads is removed, so the next call
    /// downloads it again.
    pub(crate) async fn prepare(&self) -> Result<(), String> {
        let _only = self.fetching.lock().await;
        for source in [&self.model.weights, &self.model.tokenizer] {
            let path = self.folder.join(source.path);
            if size(&path) == Some(source.size) {
                continue;
            }
            let url = format!(
                "https://huggingface.co/{}/resolve/{}/{}",
                self.model.repository, self.model.revision, source.path
            );
            download(&url, source, &path).await?;
        }
        Ok(())
    }

    fn ready(&self) -> bool {
        [&self.model.weights, &self.model.tokenizer]
            .iter()
            .all(|source| size(&self.folder.join(source.path)) == Some(source.size))
    }

    /// One unit-length vector per text, in the same order. Each text is run alone, so memory
    /// stays the same however many there are.
    pub(crate) async fn embed(
        &self,
        texts: &[String],
        wanted: Use,
    ) -> Result<Vec<Vec<f32>>, Refused> {
        let prefix = match wanted {
            Use::Query => self.model.query,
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
                let mut held = lock(held);
                made.push(loaded(&mut held, model, &folder)?.vector(text, model.pooling)?);
                held.used = Some(Instant::now());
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
                let pieces = loaded(&mut lock(held), model, &folder)?.pieces(text, model.record);
                let mut vectors = Vec::with_capacity(pieces.len());
                for piece in &pieces {
                    let_queries_first(&queries);
                    let mut held = lock(held);
                    vectors.push(loaded(&mut held, model, &folder)?.vector(piece, model.pooling)?);
                    held.used = Some(Instant::now());
                }
                made.push(vectors);
            }
            Ok(made)
        })
        .await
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
            let mut held = lock(held);
            loaded(&mut held, model, &folder)?;
            held.used = Some(Instant::now());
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

fn loaded<'a>(held: &'a mut Held, model: &Model, folder: &Path) -> Result<&'a Loaded, Refused> {
    Ok(match &mut held.loaded {
        Some(loaded) => loaded,
        slot @ None => slot.insert(load(model, folder)?),
    })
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

    fn vector(&self, text: &str, pooling: Pooling) -> Result<Vec<f32>, Refused> {
        let encoding = self.tokenizer.encode(text, true).map_err(|error| Refused {
            detail: format!("the text cannot be split into tokens: {error}"),
            by_text: true,
        })?;
        let ids: Vec<i64> = encoding.get_ids().iter().map(|id| i64::from(*id)).collect();
        let count = ids.len();
        if count == 0 {
            return Err(Refused {
                detail: String::from("the text has no tokens"),
                by_text: true,
            });
        }
        let shape = [1, count];
        let mut inputs = TVec::<TValue>::new();
        for input in &self.inputs {
            let tensor = match input {
                Input::Ids => Tensor::from_shape(&shape, &ids),
                Input::Mask => Tensor::from_shape(&shape, &vec![1_i64; count]),
                Input::Types => Tensor::from_shape(&shape, &vec![0_i64; count]),
            };
            inputs.push(tensor.map_err(by_text)?.into());
        }
        let outputs = self.plan.run(inputs).map_err(by_text)?;
        let hidden = outputs
            .first()
            .ok_or_else(|| by_text("the model gave no output"))?;
        pool(hidden, pooling)
    }
}

fn pool(hidden: &Tensor, pooling: Pooling) -> Result<Vec<f32>, Refused> {
    let hidden = hidden.to_plain_array_view::<f32>().map_err(by_text)?;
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
    for source in [&model.weights, &model.tokenizer] {
        let path = folder.join(source.path);
        let digest = file_digest(&path)?;
        if let Err(error) = checked(source, source.size, &digest) {
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
    }
    let graph = tract_onnx::onnx()
        .model_for_path(folder.join(model.weights.path))
        .map_err(|error| format!("the embedding model cannot be read: {error}"))?;
    let inputs = graph
        .input_outlets()
        .map_err(fail)?
        .iter()
        .map(|outlet| {
            let name = &graph.node(outlet.node).name;
            Input::named(name).ok_or_else(|| {
                format!("the embedding model takes an input it does not know: {name}")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let plan = graph
        .into_optimized()
        .and_then(|graph| graph.into_runnable())
        .map_err(|error| format!("the embedding model cannot be prepared: {error}"))?;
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
        plan,
        inputs,
    })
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

fn file_digest(path: &Path) -> Result<Vec<u8>, String> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1 << 16];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_vec())
}

fn size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|metadata| metadata.len())
}

fn fail(error: impl std::fmt::Display) -> String {
    format!("the embedding model failed: {error}")
}

async fn download(url: &str, source: &Source, path: &Path) -> Result<(), String> {
    let folder = path.parent().ok_or("a model file has no folder")?;
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let draft = path.with_extension(format!("part.{}", std::process::id()));
    drop_abandoned_drafts(path);
    let fetched = fetch(url, source, &draft).await;
    let placed =
        fetched.and_then(|()| std::fs::rename(&draft, path).map_err(|error| error.to_string()));
    if placed.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    placed
}

fn drop_abandoned_drafts(path: &Path) {
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else {
        return;
    };
    let prefix = format!("{}.part.", stem.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let abandoned = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > WAIT);
        if abandoned && entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

async fn fetch(url: &str, source: &Source, draft: &Path) -> Result<(), String> {
    let client = dotori_http::credential_free(reqwest::redirect::Policy::limited(10))
        .timeout(WAIT)
        .build()
        .map_err(|error| error.to_string())?;
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| {
            format!(
                "cannot download the embedding model: {}",
                error.without_url()
            )
        })?;
    let mut file = std::fs::File::create(draft).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut length = 0_u64;
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        format!(
            "cannot download the embedding model: {}",
            error.without_url()
        )
    })? {
        length += chunk.len() as u64;
        if length > source.size {
            return Err(String::from("the embedding model download is too large"));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(|error| error.to_string())?;
    }
    file.sync_all().map_err(|error| error.to_string())?;
    checked(source, length, &hasher.finalize())
}

fn checked(source: &Source, length: u64, digest: &[u8]) -> Result<(), String> {
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    if length != source.size || digest != source.digest {
        return Err(format!(
            "the embedding model download is damaged ({length} bytes, sha-256 {digest})"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "local.test.rs"]
mod tests;
