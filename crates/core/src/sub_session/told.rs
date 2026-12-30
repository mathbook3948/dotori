//! Words the main session says to a job while it runs, and what whoever started the job keeps of
//! it to say them and to continue it later.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;

use tokio::sync::mpsc;
use tokio::sync::oneshot;

/// How words reached a running job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// Its agent has them and reads them once the tool it runs now ends.
    Now,
    /// They are handed to its agent once the owner answered what it asks leave for.
    AfterAnswer,
}

/// Why words did not reach a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untold {
    /// It ended before it took them.
    Ended,
    /// Its agent takes no words while it works.
    Cannot,
    /// Its agent turned them down.
    Refused,
}

/// Words for a running job, waiting for it to take them.
#[derive(Debug)]
pub struct Telling {
    pub words: String,
    answer: Option<oneshot::Sender<Result<Told, Untold>>>,
}

impl Telling {
    /// Says how it went, once. What is said after that is dropped.
    pub fn answer(&mut self, went: Result<Told, Untold>) {
        if let Some(answer) = self.answer.take() {
            let _ = answer.send(went);
        }
    }

    /// Whether the one who said the words stopped waiting before hearing how it went, and so
    /// takes them as not said.
    pub fn given_up(&self) -> bool {
        self.answer.as_ref().is_some_and(oneshot::Sender::is_closed)
    }
}

/// What the one who started a job keeps to reach it while it runs.
#[derive(Debug)]
pub struct JobLine {
    tellings: mpsc::UnboundedSender<Telling>,
    session: KeptSession,
}

impl JobLine {
    /// A line to a job, and the end of it the job's runner holds.
    pub fn new() -> (Self, JobInbox) {
        let (tellings, told) = mpsc::unbounded_channel();
        let session = KeptSession::default();
        let inbox = JobInbox {
            tellings: told,
            session: session.clone(),
        };
        (Self { tellings, session }, inbox)
    }

    /// Says `words` to the job. How it went comes back on the receiver, which closes without a
    /// word when the job ends first. Fails once the job's agent is gone.
    pub fn tell(&self, words: String) -> Result<oneshot::Receiver<Result<Told, Untold>>, Untold> {
        let (answer, went) = oneshot::channel();
        let telling = Telling {
            words,
            answer: Some(answer),
        };
        self.tellings.send(telling).map_err(|_| Untold::Ended)?;
        Ok(went)
    }

    /// The coding agent's own session id, which outlives the line.
    pub fn session_kept(&self) -> KeptSession {
        self.session.clone()
    }
}

/// The coding agent's own session id, once it has one.
#[derive(Clone, Debug, Default)]
pub struct KeptSession(Arc<Mutex<Option<String>>>);

impl KeptSession {
    pub fn get(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The runner's end of a [`JobLine`].
#[derive(Debug)]
pub struct JobInbox {
    tellings: mpsc::UnboundedReceiver<Telling>,
    session: KeptSession,
}

impl JobInbox {
    /// The next words for the job, or `None` once nobody can say any.
    pub async fn next(&mut self) -> Option<Telling> {
        self.tellings.recv().await
    }

    /// Keeps the session id a run that is cut short can be continued with.
    pub fn keep_session(&self, id: &str) {
        let mut session = self
            .session
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *session = Some(id.to_owned());
    }
}
