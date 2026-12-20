//! Dictation: listening to the PC's microphone and turning what the owner said into text, with
//! the speech model on this PC or through a transcription API.

mod api;
mod features;
mod local;
mod microphone;

pub use api::Api;
pub use features::RATE;
pub use local::Local;
pub use microphone::Listening;
pub use microphone::Recording;
pub use microphone::Sound;
pub use microphone::listen;

use std::sync::Arc;

/// The language the owner speaks, which is the language dotori speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Korean,
    English,
}

impl Language {
    /// The ISO 639-1 code.
    pub fn code(self) -> &'static str {
        match self {
            Self::Korean => "ko",
            Self::English => "en",
        }
    }
}

/// What turns speech into text.
#[derive(Clone, Debug)]
pub enum Recognizer {
    Local(Arc<Local>),
    Api(Api),
}

impl Recognizer {
    /// Gets the recognizer ready while the owner speaks: the model on this PC is downloaded and
    /// loaded. An API needs nothing.
    pub async fn get_ready(&self) -> Result<(), String> {
        match self {
            Self::Local(local) => {
                local.prepare().await?;
                local.load()
            }
            Self::Api(_) => Ok(()),
        }
    }

    /// What was said in `samples`, 16 kHz mono between -1 and 1, in `language`.
    pub async fn transcribe(&self, samples: &[f32], language: Language) -> Result<String, String> {
        match self {
            Self::Local(local) => {
                local.prepare().await?;
                local.transcribe(samples, language)
            }
            Self::Api(api) => api.transcribe(samples, language).await,
        }
    }
}

/// How many words `text` has, counted by the spaces between them.
pub fn word_count(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
