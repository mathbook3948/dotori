//! The speech models that run on this PC: TinyASR, one model for each language. A model is
//! downloaded and unpacked on first use, loaded when the owner starts speaking, and gone from
//! memory once they stop.

use std::path::Path;
use std::path::PathBuf;

use dotori_pinned::Pinned;
use flate2::read::GzDecoder;

use crate::Language;

const WHAT: &str = "the speech model";
const FOLDER: &str = "tinyasr-0b8ad96";
const SOURCE: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models";
const THREADS: usize = 2;
const CORES_TO_SPARE: usize = 4;

struct File {
    name: &'static str,
    unpacked: Pinned,
    packed: Pinned,
}

const KOREAN: File = File {
    name: "ko.tzf",
    unpacked: Pinned {
        digest: "e35c44fd5da9f41daed7a7a2f18ef5cf3c00946a828de698258a28dce367dc4b",
        size: 42_241_406,
    },
    packed: Pinned {
        digest: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0",
        size: 37_771_646,
    },
};
const ENGLISH: File = File {
    name: "en-ru-uk.tzf",
    unpacked: Pinned {
        digest: "78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69",
        size: 38_257_705,
    },
    packed: Pinned {
        digest: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
        size: 33_400_935,
    },
};
const SPEECH: File = File {
    name: "silero_vad.onnx",
    unpacked: Pinned {
        digest: "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31",
        size: 2_204_103,
    },
    packed: Pinned {
        digest: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
        size: 1_936_861,
    },
};

/// The speech models on this PC, kept in their own folder under the folder of models.
#[derive(Debug)]
pub struct Models {
    folder: PathBuf,
    readying: tokio::sync::Mutex<()>,
}

impl Models {
    pub fn new(models: &Path) -> Self {
        Self {
            folder: models.join(FOLDER),
            readying: tokio::sync::Mutex::new(()),
        }
    }

    /// The model for `language`, downloaded unless it is on this PC, and loaded. A file found
    /// damaged is removed, so the next call downloads it again.
    pub(crate) fn ready(&self, language: Language) -> Result<tinyasr::Models, String> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())?
            .block_on(async {
                let _only = self.readying.lock().await;
                for file in [recognizer(language), &SPEECH] {
                    file.fetch(&self.folder).await?;
                }
                self.load(language)
            })
    }

    fn load(&self, language: Language) -> Result<tinyasr::Models, String> {
        let [recognizer, speech] = [recognizer(language), &SPEECH].map(|file| {
            let path = self.folder.join(file.name);
            file.unpacked.verify(&path, WHAT).map(|()| path)
        });
        let mut models = tinyasr::Models::load_file(recognizer?, speech?)
            .map_err(|error| format!("{WHAT} cannot be read: {error}"))?;
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        models.set_threads(if cores >= CORES_TO_SPARE { THREADS } else { 1 });
        Ok(models)
    }
}

impl File {
    async fn fetch(&self, folder: &Path) -> Result<(), String> {
        let packed = folder.join(format!("{}.gz", self.name));
        if self.unpacked.present(&folder.join(self.name)) {
            let _ = std::fs::remove_file(&packed);
            return Ok(());
        }
        let url = format!("{SOURCE}/{}.gz", self.name);
        self.packed.fetch(&url, &packed, WHAT).await?;
        let unpacked = self.unpack(&packed, folder);
        let _ = std::fs::remove_file(&packed);
        unpacked
    }

    fn unpack(&self, packed: &Path, folder: &Path) -> Result<(), String> {
        let failed = |error: std::io::Error| format!("{WHAT} cannot be unpacked: {error}");
        let draft = folder.join(format!("{}.unpacking", self.name));
        let packed = std::fs::File::open(packed).map_err(failed)?;
        let mut file = std::fs::File::create(&draft).map_err(failed)?;
        std::io::copy(&mut GzDecoder::new(packed), &mut file)
            .and_then(|_| file.sync_all())
            .map_err(failed)?;
        drop(file);
        self.unpacked.verify(&draft, WHAT)?;
        std::fs::rename(&draft, folder.join(self.name)).map_err(failed)
    }
}

fn recognizer(language: Language) -> &'static File {
    match language {
        Language::Korean => &KOREAN,
        Language::English => &ENGLISH,
    }
}

#[cfg(test)]
#[path = "model.test.rs"]
mod tests;
