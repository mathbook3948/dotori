//! How far the owner got through first run, kept in this PC's store so it outlives a restart.
//! The daemon waits until first run is done or this PC joined another, and the onboarding window
//! opens again at the step the owner had not finished.

use dotori_link::wire::Generation;

use crate::pc_store::PcStore;

/// A screen of the onboarding window, in the order the owner walks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Welcome,
    Key,
    Look,
    Elsewhere,
    /// Setting up the sandbox for the commands the model runs, which the window walks only on a
    /// PC that needs it.
    Sandbox,
}

impl Step {
    pub(crate) const ALL: [Step; 5] = [
        Step::Welcome,
        Step::Key,
        Step::Look,
        Step::Elsewhere,
        Step::Sandbox,
    ];

    pub(crate) fn position(self) -> usize {
        Self::ALL
            .iter()
            .position(|step| *step == self)
            .expect("every step is in the table")
    }

    pub(crate) fn next(self) -> Option<Step> {
        Self::ALL.get(self.position() + 1).copied()
    }

    pub(crate) fn previous(self) -> Option<Step> {
        self.position()
            .checked_sub(1)
            .map(|position| Self::ALL[position])
    }

    fn code(self) -> &'static str {
        match self {
            Step::Welcome => "welcome",
            Step::Key => "key",
            Step::Look => "look",
            Step::Elsewhere => "elsewhere",
            Step::Sandbox => "sandbox",
        }
    }
}

/// How far first run is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FirstRun {
    /// Nothing is written, as on an install from before first run was kept.
    Unbegun,
    /// The owner reached this step and has not finished it.
    At(Step),
    /// This PC joined one the owner already uses and has not yet taken a model from it.
    Joined,
    Done,
}

/// The word kept once first run is done.
pub(crate) const DONE: &str = "done";
/// The word kept once this PC joined another.
pub(crate) const JOINED: &str = "joined";

/// What `store` keeps. A state that cannot be read or makes no sense starts over at the greeting.
pub(crate) fn read(store: &PcStore) -> FirstRun {
    match store.first_run() {
        Ok(Some(text)) => {
            if text == DONE {
                return FirstRun::Done;
            }
            if text == JOINED {
                return FirstRun::Joined;
            }
            FirstRun::At(
                Step::ALL
                    .into_iter()
                    .find(|step| step.code() == text)
                    .unwrap_or(Step::Welcome),
            )
        }
        Ok(None) => FirstRun::Unbegun,
        Err(_) => FirstRun::At(Step::Welcome),
    }
}

/// Whether the owner is still walking through first run, so a window opened for them is the
/// onboarding rather than the chat.
pub(crate) fn walking(store: &PcStore) -> bool {
    matches!(read(store), FirstRun::At(_))
}

/// Begins first run at the greeting, unless something else, such as `dotori join`, kept how far it
/// is since it was read.
pub(crate) fn begin(store: &PcStore) -> Result<(), String> {
    store.begin_first_run(Step::Welcome.code())
}

/// Keeps `state` in `store`. Nothing marks an unbegun first run, so it keeps nothing for one. A
/// step never takes the place of a first run that ended, here or by `dotori join`.
pub(crate) fn write(store: &PcStore, state: FirstRun) -> Result<(), String> {
    let text = match state {
        FirstRun::Unbegun => return Ok(()),
        FirstRun::At(step) => return store.set_first_run_unless(step.code(), [JOINED, DONE]),
        FirstRun::Joined => JOINED,
        FirstRun::Done => DONE,
    };
    store.set_first_run(text)
}

/// Keeps that this PC, which set its data aside at `now_ms`, starts over with data of
/// `generation` as a PC that just joined the others does.
pub(crate) fn start_over(
    store: &PcStore,
    generation: &Generation,
    now_ms: i64,
) -> Result<(), String> {
    store.begin_refill(generation, JOINED, now_ms)
}

/// Keeps that `dotori join` made this PC a server that joined another PC.
#[cfg(target_os = "linux")]
pub(crate) fn write_server(store: &PcStore) -> Result<(), String> {
    store.keep_as_server(JOINED)
}

#[cfg(test)]
#[path = "first_run.test.rs"]
mod tests;
