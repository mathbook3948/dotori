//! Dictation: listening to the PC's microphone and writing down what the owner says while they
//! say it, with a speech model on this PC.

mod live;
mod microphone;
mod model;
mod resample;

pub use live::Dictation;
pub use live::Heard;
pub use live::Listening;
pub use live::Trouble;
pub use live::dictate;
pub use model::Models;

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
