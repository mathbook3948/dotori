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
use crate::llm::http::overloaded;

const PICTURE_WORDS: [&str; 4] = ["image", "picture", "vision", "multimodal"];

#[derive(Debug)]
pub(crate) struct Sight {
    names: Vec<String>,
    refused: Mutex<HashSet<Place>>,
}

impl Sight {
    /// Of the model named `model`, whose name says nothing about why a request failed.
    pub(crate) fn of(model: &str) -> Self {
        let whole = model.to_lowercase();
        let bare = whole.rsplit('/').next().unwrap_or_default();
        let bare = bare.split(':').next().unwrap_or_default().to_owned();
        Self {
            names: [whole, bare]
                .into_iter()
                .filter(|name| !name.is_empty())
                .collect(),
            refused: Mutex::default(),
        }
    }

    fn over_a_picture(&self, error: &ModelError) -> bool {
        let detail = self
            .names
            .iter()
            .fold(error.detail.to_lowercase(), |detail, name| {
                detail.replace(name.as_str(), "")
            });
        !matches!(error.failure, Failure::Key | Failure::Unreachable)
            && !overloaded(error)
            && PICTURE_WORDS.iter().any(|word| detail.contains(word))
    }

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
                if shown.is_empty() || !self.sight.over_a_picture(error) {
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

#[cfg(test)]
#[path = "sight.test.rs"]
mod tests;
