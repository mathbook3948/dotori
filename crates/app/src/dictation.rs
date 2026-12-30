//! What the chat window dictates with: the PC's microphone and the speech model on this PC, in
//! the language dotori speaks.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_voice::Heard;
use dotori_voice::Listening;
use dotori_voice::Models;
use gpui::App;
use gpui::Global;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::home::Home;
use crate::language;
use crate::language::Language;

#[derive(Default)]
struct Shared(HashMap<PathBuf, Arc<Models>>);

impl Global for Shared {}

type Started = (Box<dyn Listening>, UnboundedReceiver<Heard>);

/// Listens to the microphone and writes down what is said. Tests give the window their own.
#[derive(Clone)]
pub(crate) struct Ears(Arc<dyn Fn(Duration) -> Started>);

impl std::fmt::Debug for Ears {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Ears")
    }
}

impl Ears {
    /// The PC's microphone and the speech models kept in `home`.
    pub(crate) fn of(home: &Home, cx: &mut App) -> Self {
        let folder = home.models();
        let models = cx
            .default_global::<Shared>()
            .0
            .entry(folder)
            .or_insert_with_key(|folder| Arc::new(Models::new(folder)));
        let models = Arc::clone(models);
        Self::made(move |longest| {
            let (dictation, heard) = dotori_voice::dictate(Arc::clone(&models), spoken(), longest);
            (Box::new(dictation), heard)
        })
    }

    /// Ears that start listening with `listen`.
    pub(crate) fn made(listen: impl Fn(Duration) -> Started + 'static) -> Self {
        Self(Arc::new(listen))
    }

    /// Starts listening, keeping at most `longest` of sound if this PC cannot keep up.
    pub(crate) fn listen(&self, longest: Duration) -> Started {
        (self.0)(longest)
    }
}

fn spoken() -> dotori_voice::Language {
    match language::current() {
        Language::Korean => dotori_voice::Language::Korean,
        Language::English => dotori_voice::Language::English,
    }
}
