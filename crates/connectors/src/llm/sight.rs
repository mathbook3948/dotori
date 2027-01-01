//! Whether a model takes pictures. No provider says so in a way every server shares, so a picture
//! is shown until the provider turns the request down over it. The request then goes again with a
//! note in the place of each picture that says it was not seen, and those pictures stay out of
//! every later request.

use std::collections::HashSet;
use std::sync::Mutex;

use dotori_core::llm::Failure;
use dotori_core::llm::ModelError;
use dotori_core::lock::locked;

use crate::llm::files::Files;
use crate::llm::files::Place;

const PICTURE_WORDS: [&str; 4] = ["image", "picture", "vision", "multimodal"];

#[derive(Debug, Default)]
pub(crate) struct Sight {
    refused: Mutex<HashSet<Place>>,
}

impl Sight {
    /// `files` for one request, without the pictures turned down before.
    pub(crate) fn showing(&self, files: &Files) -> Showing<'_> {
        Showing {
            sight: self,
            files: files.unseen(|place| locked(&self.refused).contains(place)),
            hidden: Vec::new(),
        }
    }
}

/// The files of one request, which may go again without its pictures.
#[derive(Debug)]
pub(crate) struct Showing<'a> {
    sight: &'a Sight,
    pub(crate) files: Files,
    hidden: Vec<Place>,
}

impl Showing<'_> {
    /// Whether the request is to go again, now without pictures, because `answer` turned it down
    /// over one.
    pub(crate) fn again(&mut self, answer: &Result<String, ModelError>) -> bool {
        match answer {
            Ok(_) => {
                locked(&self.sight.refused).extend(self.hidden.drain(..));
                false
            }
            Err(error) => {
                let shown = self.files.shown();
                if shown.is_empty() || !over_a_picture(error) {
                    return false;
                }
                eprintln!("dotori: the model took no picture: {}", error.detail);
                self.files = self.files.unseen(|_| true);
                self.hidden = shown;
                true
            }
        }
    }
}

fn over_a_picture(error: &ModelError) -> bool {
    let detail = error.detail.to_lowercase();
    !matches!(error.failure, Failure::Key | Failure::Unreachable)
        && PICTURE_WORDS.iter().any(|word| detail.contains(word))
}

#[cfg(test)]
#[path = "sight.test.rs"]
mod tests;
