//! What the chat window dictates with: the PC's microphone, and the recognizer the settings name,
//! read off the window's thread each time the owner has spoken.

use std::sync::Arc;
use std::time::Duration;

use dotori_voice::Api;
use dotori_voice::Listening;
use dotori_voice::Local;
use dotori_voice::Recognizer;
use dotori_voice::Sound;
use tokio::sync::oneshot;

use crate::home::Home;
use crate::language;
use crate::language::Language;
use crate::settings::DICTATION_KEY;
use crate::settings::Settings;
use crate::vault::Vault;

/// What the recognizer made of what the owner said, or why it could not.
pub(crate) type Heard = Result<String, String>;

type Listened = Result<Box<dyn Listening>, String>;

/// Listens to the microphone and hears what was said. Tests give the window their own.
#[derive(Clone)]
pub(crate) struct Ears {
    listen: Arc<dyn Fn(Duration) -> Listened>,
    hear: Arc<dyn Fn(Sound) -> oneshot::Receiver<Heard>>,
    ready: Arc<dyn Fn()>,
}

impl std::fmt::Debug for Ears {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Ears")
    }
}

impl Ears {
    /// The PC's microphone and the recognizer the settings in `home` name.
    pub(crate) fn of(home: Home) -> Self {
        let local = Arc::new(Local::new(&home.models()));
        let home = Arc::new(home);
        let chosen = {
            let home = Arc::clone(&home);
            Arc::new(move || recognizer(&home, &local))
        };
        let for_ready = Arc::clone(&chosen);
        Self {
            listen: Arc::new(|longest| {
                dotori_voice::listen(longest)
                    .map(|recording| Box::new(recording) as Box<dyn Listening>)
            }),
            hear: Arc::new(move |sound: Sound| {
                let chosen = Arc::clone(&chosen);
                off_the_window(move || {
                    let recognizer = chosen()?;
                    on_runtime(recognizer.transcribe(&sound.at_16_khz(), spoken()))?
                })
            }),
            ready: Arc::new(move || {
                let chosen = Arc::clone(&for_ready);
                drop(off_the_window(move || {
                    let recognizer = chosen()?;
                    on_runtime(recognizer.get_ready())?.map(|()| String::new())
                }));
            }),
        }
    }

    /// Ears made of `listen` and `hear`, for tests.
    #[cfg(test)]
    pub(crate) fn made(
        listen: impl Fn() -> Result<Box<dyn Listening>, String> + 'static,
        hear: impl Fn(Sound) -> Heard + 'static,
    ) -> Self {
        Self {
            listen: Arc::new(move |_| listen()),
            hear: Arc::new(move |sound| {
                let (sender, receiver) = oneshot::channel();
                let _ = sender.send(hear(sound));
                receiver
            }),
            ready: Arc::new(|| {}),
        }
    }

    /// Starts listening, keeping at most `longest` of sound, and gets the recognizer ready
    /// meanwhile.
    pub(crate) fn listen(&self, longest: Duration) -> Result<Box<dyn Listening>, String> {
        let listening = (self.listen)(longest)?;
        (self.ready)();
        Ok(listening)
    }

    /// What was said in `sound`, once the recognizer has heard it.
    pub(crate) fn hear(&self, sound: Sound) -> oneshot::Receiver<Heard> {
        (self.hear)(sound)
    }
}

fn recognizer(home: &Home, local: &Arc<Local>) -> Result<Recognizer, String> {
    let settings = Settings::load(&home.settings())?;
    Ok(
        match settings.dictation.and_then(|dictation| dictation.api) {
            Some(api) => Recognizer::Api(Api {
                base_url: api.base_url,
                model: api.model,
                key: Vault::new(home).get(DICTATION_KEY)?,
            }),
            None => Recognizer::Local(Arc::clone(local)),
        },
    )
}

fn spoken() -> dotori_voice::Language {
    match language::current() {
        Language::Korean => dotori_voice::Language::Korean,
        Language::English => dotori_voice::Language::English,
    }
}

fn off_the_window(work: impl FnOnce() -> Heard + Send + 'static) -> oneshot::Receiver<Heard> {
    let (sender, receiver) = oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver
}

fn on_runtime<T>(work: impl Future<Output = T>) -> Result<T, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map(|runtime| runtime.block_on(work))
        .map_err(|error| error.to_string())
}
