//! The speech model that runs on this PC: SenseVoice Small, one model for Korean and English.
//! It is downloaded on first use, loaded when the owner starts speaking, and unloaded after a
//! while unused.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use std::time::Instant;

use dotori_pinned::Pinned;
use tract_onnx::prelude::*;

use crate::Language;
use crate::features::Features;
use crate::features::WIDTH;

const IDLE: Duration = Duration::from_secs(300);
const WHAT: &str = "the speech model";
const BLANK: usize = 0;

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
    tokens: Source,
}

const SENSE_VOICE: Model = Model {
    name: "SenseVoice Small",
    folder: "sense-voice-small-2365bae",
    repository: "csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17",
    revision: "2365baeacb507f821a0c8120fcee3d484dba7a07",
    weights: Source {
        path: "model.int8.onnx",
        pinned: Pinned {
            digest: "c71f0ce00bec95b07744e116345e33d8cbbe08cef896382cf907bf4b51a2cd51",
            size: 239_233_841,
        },
    },
    tokens: Source {
        path: "tokens.txt",
        pinned: Pinned {
            digest: "f449eb28dc567533d7fa59be34e2abca8784f771850c78a47fb731a31429a1dc",
            size: 315_894,
        },
    },
};

/// The speech model on this PC, kept in its own folder under the folder of models.
#[derive(Debug)]
pub struct Local {
    model: &'static Model,
    folder: PathBuf,
    fetching: tokio::sync::Mutex<()>,
    held: Arc<Mutex<Held>>,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name)
    }
}

#[derive(Default)]
struct Held {
    loaded: Option<Arc<Loaded>>,
    used: Option<Instant>,
    sweeping: bool,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Held")
            .field("loaded", &self.loaded.is_some())
            .finish_non_exhaustive()
    }
}

struct Loaded {
    plan: Arc<TypedRunnableModel>,
    features: Features,
    shift: Vec<f32>,
    scale: Vec<f32>,
    korean: i32,
    english: i32,
    marks: i32,
    pieces: Vec<String>,
}

impl Local {
    pub fn new(models: &Path) -> Self {
        let model = &SENSE_VOICE;
        Self {
            model,
            folder: models.join(model.folder),
            fetching: tokio::sync::Mutex::new(()),
            held: Arc::default(),
        }
    }

    /// The model's name as the owner knows it.
    pub fn title(&self) -> &'static str {
        self.model.name
    }

    /// Downloads the model's files unless they are here.
    pub async fn prepare(&self) -> Result<(), String> {
        let _only = self.fetching.lock().await;
        for source in [&self.model.weights, &self.model.tokens] {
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

    /// Whether the model's files are on this PC.
    pub fn ready(&self) -> bool {
        [&self.model.weights, &self.model.tokens]
            .iter()
            .all(|source| source.pinned.present(&self.folder.join(source.path)))
    }

    /// Loads the model unless it is loaded. Loading takes several seconds, so it starts when the
    /// owner starts speaking. A file found damaged is removed, so the next prepare downloads it
    /// again.
    pub fn load(&self) -> Result<(), String> {
        self.loaded().map(|_| ())
    }

    /// What was said in `samples`, 16 kHz between -1 and 1, in `language`.
    pub fn transcribe(&self, samples: &[f32], language: Language) -> Result<String, String> {
        let loaded = self.loaded()?;
        let heard = loaded.transcribe(samples, language);
        lock(&self.held).used = Some(Instant::now());
        dotori_native::return_unused_memory();
        heard
    }

    fn loaded(&self) -> Result<Arc<Loaded>, String> {
        let mut held = lock(&self.held);
        held.used = Some(Instant::now());
        if let Some(loaded) = &held.loaded {
            return Ok(Arc::clone(loaded));
        }
        if !self.ready() {
            return Err(String::from("the speech model is not downloaded yet"));
        }
        let loaded = Arc::new(load(self.model, &self.folder)?);
        held.loaded = Some(Arc::clone(&loaded));
        if !held.sweeping {
            held.sweeping = true;
            let swept = Arc::clone(&self.held);
            std::thread::spawn(move || unload_when_idle(&swept, IDLE));
        }
        Ok(loaded)
    }
}

impl Loaded {
    fn transcribe(&self, samples: &[f32], language: Language) -> Result<String, String> {
        let stacked = self.features.stacked(samples, &self.shift, &self.scale);
        let rows = stacked.len() / WIDTH;
        if rows == 0 {
            return Ok(String::new());
        }
        let language = match language {
            Language::Korean => self.korean,
            Language::English => self.english,
        };
        let input = tract_ndarray::Array3::from_shape_vec((1, rows, WIDTH), stacked)
            .map_err(fail)?
            .into_tensor();
        let length = i32::try_from(rows).map_err(fail)?;
        let outputs = self
            .plan
            .run(tvec!(
                input.into(),
                tensor1(&[length]).into(),
                tensor1(&[language]).into(),
                tensor1(&[self.marks]).into(),
            ))
            .map_err(fail)?;
        let logits = outputs
            .first()
            .ok_or_else(|| fail("no output"))?
            .to_plain_array_view::<f32>()
            .map_err(fail)?;
        let best = logits
            .outer_iter()
            .next()
            .ok_or_else(|| fail("no rows"))?
            .outer_iter()
            .map(|row| {
                row.iter()
                    .enumerate()
                    .fold((BLANK, f32::MIN), |best, (token, &score)| {
                        if score > best.1 { (token, score) } else { best }
                    })
                    .0
            })
            .collect::<Vec<_>>();
        Ok(spelled(&best, &self.pieces))
    }
}

fn spelled(best: &[usize], tokens: &[String]) -> String {
    let mut text = String::new();
    let mut last = None;
    for &token in best {
        if last != Some(token)
            && token != BLANK
            && let Some(piece) = tokens.get(token)
            && !(piece.starts_with("<|") && piece.ends_with("|>"))
        {
            text.push_str(piece);
        }
        last = Some(token);
    }
    text.replace('\u{2581}', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn load(model: &Model, folder: &Path) -> Result<Loaded, String> {
    for source in [&model.weights, &model.tokens] {
        source.pinned.verify(&folder.join(source.path), WHAT)?;
    }
    let graph = tract_onnx::onnx()
        .model_for_path(folder.join(model.weights.path))
        .map_err(|error| format!("the speech model cannot be read: {error}"))?;
    let said = |key: &str| -> Result<String, String> {
        graph
            .properties
            .get(&format!("onnx.metadata_props.{key}"))
            .and_then(|value| {
                value
                    .to_plain_array_view::<String>()
                    .ok()?
                    .iter()
                    .next()
                    .cloned()
            })
            .ok_or_else(|| format!("the speech model does not say its {key}"))
    };
    let numbers = |key: &str| -> Result<Vec<f32>, String> {
        let numbers = said(key)?
            .split(',')
            .map(|number| number.trim().parse::<f32>().map_err(fail))
            .collect::<Result<Vec<_>, _>>()?;
        if numbers.len() == WIDTH {
            Ok(numbers)
        } else {
            Err(format!(
                "the speech model's {key} has {} values",
                numbers.len()
            ))
        }
    };
    let id = |key: &str| -> Result<i32, String> { said(key)?.parse().map_err(fail) };
    let shift = numbers("neg_mean")?;
    let scale = numbers("inv_stddev")?;
    let korean = id("lang_ko")?;
    let english = id("lang_en")?;
    let marks = id("with_itn")?;
    let tokens = read_tokens(&folder.join(model.tokens.path))?;
    let plan = graph
        .into_optimized()
        .and_then(|graph| graph.into_runnable())
        .map_err(|error| format!("the speech model cannot be prepared: {error}"))?;
    dotori_native::return_unused_memory();
    Ok(Loaded {
        plan,
        features: Features::new(),
        shift,
        scale,
        korean,
        english,
        marks,
        pieces: tokens,
    })
}

fn read_tokens(path: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut tokens = HashMap::new();
    for line in text.lines() {
        let (piece, id) = line.rsplit_once(' ').ok_or_else(|| {
            format!("the speech model's tokens have a line without an id: {line}")
        })?;
        tokens.insert(id.parse::<usize>().map_err(fail)?, piece.to_owned());
    }
    let mut ordered = vec![String::new(); tokens.len()];
    for (id, piece) in tokens {
        *ordered
            .get_mut(id)
            .ok_or_else(|| format!("the speech model's tokens skip ids below {id}"))? = piece;
    }
    Ok(ordered)
}

fn unload_when_idle(held: &Mutex<Held>, idle: Duration) {
    let mut wait = idle;
    loop {
        std::thread::sleep(wait);
        let next = swept(&mut lock(held), Instant::now(), idle);
        match next {
            Some(more) => wait = more,
            None => {
                dotori_native::return_unused_memory();
                return;
            }
        }
    }
}

fn swept(held: &mut Held, now: Instant, idle: Duration) -> Option<Duration> {
    let unused = held
        .used
        .map_or(idle, |used| now.saturating_duration_since(used));
    if unused < idle {
        return Some(idle - unused);
    }
    held.loaded = None;
    held.sweeping = false;
    None
}

fn lock(held: &Mutex<Held>) -> MutexGuard<'_, Held> {
    held.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn fail(error: impl std::fmt::Display) -> String {
    format!("the speech model failed: {error}")
}

#[cfg(test)]
#[path = "local.test.rs"]
mod tests;
