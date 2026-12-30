//! Writing down what the owner says while they say it. A thread of its own takes the sound from
//! the microphone, hears it with the speech model, and tells the whole text again each time it
//! changes, since later words can correct earlier ones.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use tinyasr::Event;
use tinyasr::SAMPLE_RATE;
use tinyasr::Session;
use tinyasr::Word;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::mpsc::unbounded_channel;

use crate::Language;
use crate::microphone;
use crate::microphone::Recording;
use crate::model::Models;
use crate::resample::Resampler;

const TAKE_EVERY: Duration = Duration::from_millis(40);
const TAIL: Duration = Duration::from_millis(250);
const QUIET_LIMIT: Duration = Duration::from_secs(60);
const HEARD_AT_ONCE: usize = SAMPLE_RATE as usize;

/// What dictation tells while it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Everything said so far. It takes the place of what was told before.
    SoFar(String),
    /// Everything said, once the owner stopped. Nothing comes after it.
    Whole(String),
    /// Dictation could not go on. Nothing comes after it.
    Failed(Trouble),
}

/// What went wrong with dictation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Microphone(String),
    Recognizer(String),
}

/// Dictation that is running. Dropping it ends it, and nothing more is told.
pub trait Listening {
    /// How loud the latest sound is, from 0 to 1.
    fn level(&self) -> f32;
    /// Stops listening. The whole text follows once the last words are heard.
    fn stop(&self);
}

#[derive(Debug, Default)]
struct Shared {
    level: AtomicU32,
    stopped: AtomicBool,
    dropped: AtomicBool,
}

/// Dictation from the PC's microphone.
#[derive(Debug)]
pub struct Dictation {
    shared: Arc<Shared>,
}

impl Listening for Dictation {
    fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    fn stop(&self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.shared.dropped.store(true, Ordering::Relaxed);
    }
}

/// Starts writing down what is said to the default microphone in `language`. What is said while
/// the model is still being made ready is kept and heard then. It stops by itself after a minute
/// without a new word. The model leaves memory once dictation ends. The microphone keeps at most
/// `longest` of sound that this PC has not come to yet.
pub fn dictate(
    models: Arc<Models>,
    language: Language,
    longest: Duration,
) -> (Dictation, UnboundedReceiver<Heard>) {
    let shared = Arc::new(Shared::default());
    let (tell, told) = unbounded_channel();
    let running = Arc::clone(&shared);
    std::thread::spawn(move || {
        let returning = dotori_native::ReturningMemory::start();
        if let Err(trouble) = run(&running, models, language, longest, &tell) {
            let _ = tell.send(Heard::Failed(trouble));
        }
        drop(returning);
        dotori_native::return_unused_memory();
    });
    (Dictation { shared }, told)
}

fn run(
    shared: &Shared,
    models: Arc<Models>,
    language: Language,
    longest: Duration,
    tell: &UnboundedSender<Heard>,
) -> Result<(), Trouble> {
    let mut source = Source::new(microphone::listen(longest).map_err(Trouble::Microphone)?);
    let readied = readied(&models, language);
    let model = loop {
        if !source.collect_unless_dropped(shared)? {
            return Ok(());
        }
        match readied.recv_timeout(TAKE_EVERY) {
            Ok(model) => break model.map_err(Trouble::Recognizer)?,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(Trouble::Recognizer(String::from(
                    "the speech model stopped as it was loaded",
                )));
            }
        }
    };
    let mut hearing = Hearing::new(&model, language).map_err(Trouble::Recognizer)?;
    let mut pause = Pause::default();
    while source.collect_unless_dropped(shared)? {
        let piece = source.next_to_hear();
        if piece.is_empty() {
            if source.ended() {
                let _ = tell.send(Heard::Whole(hearing.finish()));
                break;
            }
            std::thread::sleep(TAKE_EVERY);
            continue;
        }
        let text = hearing.push(&piece);
        if pause.long_enough_after(piece.len(), text.is_some()) {
            shared.stopped.store(true, Ordering::Relaxed);
        }
        if let Some(text) = text {
            let _ = tell.send(Heard::SoFar(text));
        }
    }
    Ok(())
}

struct Source {
    recording: Option<Recording>,
    resampler: Option<Resampler>,
    waiting: VecDeque<f32>,
    stopping: Option<Instant>,
}

impl Source {
    fn new(recording: Recording) -> Self {
        Self {
            recording: Some(recording),
            resampler: None,
            waiting: VecDeque::new(),
            stopping: None,
        }
    }

    fn collect_unless_dropped(&mut self, shared: &Shared) -> Result<bool, Trouble> {
        if shared.dropped.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let Some(recording) = &self.recording else {
            return Ok(true);
        };
        if let Some(error) = recording.failure() {
            return Err(Trouble::Microphone(error));
        }
        shared
            .level
            .store(recording.level().to_bits(), Ordering::Relaxed);
        if shared.stopped.load(Ordering::Relaxed) {
            self.stopping.get_or_insert_with(Instant::now);
        }
        let ended = self.stopping.is_some_and(|since| since.elapsed() >= TAIL);
        let sound = recording.take();
        if sound.rate > 0 {
            let resampler = self
                .resampler
                .get_or_insert_with(|| Resampler::new(sound.rate));
            self.waiting.extend(resampler.push(&sound.samples));
            if ended {
                self.waiting.extend(resampler.finish());
            }
        }
        if ended {
            self.recording = None;
        }
        Ok(true)
    }

    fn next_to_hear(&mut self) -> Vec<f32> {
        let end = self.waiting.len().min(HEARD_AT_ONCE);
        self.waiting.drain(..end).collect()
    }

    fn ended(&self) -> bool {
        self.recording.is_none() && self.waiting.is_empty()
    }
}

#[derive(Default)]
struct Pause {
    samples: usize,
}

impl Pause {
    fn long_enough_after(&mut self, samples: usize, new_word: bool) -> bool {
        self.samples = if new_word { 0 } else { self.samples + samples };
        self.samples >= QUIET_LIMIT.as_secs() as usize * SAMPLE_RATE as usize
    }
}

fn readied(
    models: &Arc<Models>,
    language: Language,
) -> mpsc::Receiver<Result<tinyasr::Models, String>> {
    let (ready, readied) = mpsc::channel();
    let models = Arc::clone(models);
    std::thread::spawn(move || {
        let unheard = ready.send(models.ready(language)).is_err();
        if unheard {
            dotori_native::return_unused_memory();
        }
    });
    readied
}

struct Hearing<'m> {
    session: Session<'m>,
    text: Text,
}

impl<'m> Hearing<'m> {
    fn new(model: &'m tinyasr::Models, language: Language) -> Result<Self, String> {
        let options = tinyasr::Options {
            low_cpu: true,
            ..tinyasr::Options::default()
        };
        Ok(Self {
            session: Session::new(model, language.code(), options)?,
            text: Text::default(),
        })
    }

    fn push(&mut self, samples: &[f32]) -> Option<String> {
        let before = self.text.shown();
        for event in self.session.push(samples) {
            self.text.take(event);
        }
        Some(self.text.shown()).filter(|text| *text != before)
    }

    fn finish(mut self) -> String {
        for event in self.session.finish() {
            self.text.take(event);
        }
        self.text.open.clear();
        self.text.shown()
    }
}

#[derive(Default)]
struct Text {
    settled: String,
    open: String,
}

impl Text {
    fn take(&mut self, event: Event) {
        match event {
            Event::Commit(words) => {
                write(&mut self.settled, &words);
                self.open.clear();
            }
            Event::Replace(words) => {
                self.settled.clear();
                write(&mut self.settled, &words);
            }
            Event::Partial { open, tail } => {
                self.open.clear();
                write(&mut self.open, &open);
                write(&mut self.open, &tail);
            }
            Event::Eou { .. } => {}
        }
    }

    fn shown(&self) -> String {
        let mut text = self.settled.clone();
        if !text.is_empty() && !self.open.is_empty() {
            text.push(' ');
        }
        text.push_str(&self.open);
        text.trim_end_matches("...")
            .trim_end_matches('…')
            .to_owned()
    }
}

fn write(text: &mut String, words: &[Word]) {
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
}

#[cfg(test)]
#[path = "live.test.rs"]
mod tests;
