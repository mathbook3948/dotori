//! The speech models that run on this PC: TinyASR, one model for each language. A model is
//! downloaded on first use, loaded when the owner starts speaking, and unloaded after a while
//! unused.

use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;
use std::time::Instant;

use dotori_pinned::Pinned;
use flate2::read::GzDecoder;

use crate::Language;

const IDLE: Duration = Duration::from_secs(300);
const WHAT: &str = "the speech model";
const FOLDER: &str = "tinyasr-0b8ad96";
const SOURCE: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models";
const THREADS: usize = 2;
const CORES_TO_SPARE: usize = 4;

struct File {
    name: &'static str,
    pinned: Pinned,
}

const KOREAN: File = File {
    name: "ko.tzf.gz",
    pinned: Pinned {
        digest: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0",
        size: 37_771_646,
    },
};
const ENGLISH: File = File {
    name: "en-ru-uk.tzf.gz",
    pinned: Pinned {
        digest: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
        size: 33_400_935,
    },
};
const SPEECH: File = File {
    name: "silero_vad.onnx.gz",
    pinned: Pinned {
        digest: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
        size: 1_936_861,
    },
};

/// The speech models on this PC, kept in their own folder under the folder of models.
#[derive(Debug)]
pub struct Models {
    folder: PathBuf,
    readying: tokio::sync::Mutex<()>,
    held: Arc<Mutex<Held>>,
}

#[derive(Default)]
struct Held {
    loaded: Option<(Language, Arc<tinyasr::Models>)>,
    used: Option<Instant>,
    sweeping: bool,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Held")
            .field(
                "loaded",
                &self.loaded.as_ref().map(|(language, _)| language),
            )
            .finish_non_exhaustive()
    }
}

impl Models {
    pub fn new(models: &Path) -> Self {
        Self {
            folder: models.join(FOLDER),
            readying: tokio::sync::Mutex::new(()),
            held: Arc::default(),
        }
    }

    /// The model for `language`, downloaded and loaded unless it is. A file found damaged is
    /// removed, so the next call downloads it again.
    pub(crate) fn ready(&self, language: Language) -> Result<Arc<tinyasr::Models>, String> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?
            .block_on(async {
                let _only = self.readying.lock().await;
                self.fetch(language).await?;
                self.loaded(language)
            })
    }

    /// Keeps the loaded model for a while from now on.
    pub(crate) fn used(&self) {
        lock(&self.held).used = Some(Instant::now());
        dotori_native::return_unused_memory();
    }

    async fn fetch(&self, language: Language) -> Result<(), String> {
        for file in [recognizer(language), &SPEECH] {
            let url = format!("{SOURCE}/{}", file.name);
            file.pinned
                .fetch(&url, &self.folder.join(file.name), WHAT)
                .await?;
        }
        Ok(())
    }

    fn loaded(&self, language: Language) -> Result<Arc<tinyasr::Models>, String> {
        {
            let mut held = lock(&self.held);
            held.used = Some(Instant::now());
            if let Some((loaded, models)) = &held.loaded
                && *loaded == language
            {
                return Ok(Arc::clone(models));
            }
            held.loaded = None;
        }
        let models = Arc::new(self.load(language)?);
        let mut held = lock(&self.held);
        held.used = Some(Instant::now());
        held.loaded = Some((language, Arc::clone(&models)));
        if !held.sweeping {
            held.sweeping = true;
            let swept = Arc::clone(&self.held);
            std::thread::spawn(move || unload_when_idle(&swept, IDLE));
        }
        Ok(models)
    }

    fn load(&self, language: Language) -> Result<tinyasr::Models, String> {
        let mut models = tinyasr::Models::load(tinyasr::Files {
            asr: &self.read(recognizer(language))?,
            vad: &self.read(&SPEECH)?,
        })
        .map_err(|error| format!("{WHAT} cannot be read: {error}"))?;
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        models.set_threads(if cores >= CORES_TO_SPARE { THREADS } else { 1 });
        dotori_native::return_unused_memory();
        Ok(models)
    }

    fn read(&self, file: &File) -> Result<Vec<u8>, String> {
        let path = self.folder.join(file.name);
        file.pinned.verify(&path, WHAT)?;
        let packed = std::fs::File::open(path).map_err(|error| error.to_string())?;
        let mut unpacked = Vec::new();
        GzDecoder::new(packed)
            .read_to_end(&mut unpacked)
            .map_err(|error| format!("{WHAT} cannot be unpacked: {error}"))?;
        Ok(unpacked)
    }
}

fn recognizer(language: Language) -> &'static File {
    match language {
        Language::Korean => &KOREAN,
        Language::English => &ENGLISH,
    }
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

#[cfg(test)]
#[path = "model.test.rs"]
mod tests;
