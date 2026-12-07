//! Where the sandbox the shell commands of dotori's model run in stands on a Linux PC, for the
//! onboarding step that sets it up. Linux turns the sandbox on once bubblewrap runs, and the step
//! sets that up with the admin's OK. macOS has it on from the start and Windows has none, so
//! neither walks the step.

use std::time::Duration;

use dotori_connectors::sandbox::Blocked;
use dotori_connectors::sandbox::Sandbox;
use dotori_connectors::tool::basic::Private;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::Task;

use crate::home::Home;
use crate::sandbox;
use crate::sandbox::Failure;

const REFRESH: Duration = Duration::from_secs(5);

/// Where the sandbox stands on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Checking,
    On,
    Off,
    Blocked(Blocked),
    Installing,
    Failed(Failure),
}

/// How the step finds out whether commands are sandboxed: yes, no and they run as they are, or
/// they are refused. It also sets the sandbox up. Tests stand in for both.
#[derive(Clone, Copy)]
pub(crate) struct Work {
    pub(crate) works: fn(&Home) -> Result<bool, Blocked>,
    pub(crate) set_up: fn() -> Result<(), Failure>,
}

impl State {
    fn waits_for_the_sandbox(self) -> bool {
        !matches!(self, Self::On | Self::Installing)
    }

    fn after(self, found: Result<bool, Blocked>) -> Self {
        match (found, self) {
            (Ok(true), _) => Self::On,
            (Err(blocked), _) => Self::Blocked(blocked),
            (Ok(false), Self::Failed(failure)) => Self::Failed(failure),
            (Ok(false), _) => Self::Off,
        }
    }
}

const REAL: Work = if cfg!(test) {
    Work {
        works: |_| Ok(true),
        set_up: || Ok(()),
    }
} else {
    Work {
        works,
        set_up: sandbox::set_up,
    }
};

pub(crate) struct SandboxSetup {
    home: Home,
    work: Work,
    pub(crate) state: State,
    /// Whether the owner needs the step, as the first check found: the sandbox off, or commands
    /// refused. `None` until that check ends.
    pub(crate) needed: Option<bool>,
    pub(crate) admin: bool,
    pub(crate) copied: bool,
    _refresh: Task<()>,
}

impl SandboxSetup {
    pub(crate) fn new(home: Home, cx: &mut Context<Self>) -> Self {
        Self::with(home, REAL, cx)
    }

    pub(crate) fn with(home: Home, work: Work, cx: &mut Context<Self>) -> Self {
        let refresh = cx.spawn(async move |setup, cx| {
            loop {
                let Ok(home) = setup.update(cx, |setup, _| {
                    setup
                        .state
                        .waits_for_the_sandbox()
                        .then(|| setup.home.clone())
                }) else {
                    return;
                };
                if let Some(home) = home {
                    let found = cx
                        .background_executor()
                        .spawn(async move { (work.works)(&home) })
                        .await;
                    let shown = setup.update(cx, |setup, cx| {
                        if setup.state.waits_for_the_sandbox() {
                            setup.state = setup.state.after(found);
                            setup.needed.get_or_insert(setup.state != State::On);
                            cx.notify();
                        }
                    });
                    if shown.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(REFRESH).await;
            }
        });
        Self {
            home,
            work,
            state: State::Checking,
            needed: None,
            admin: sandbox::needs_admin(),
            copied: false,
            _refresh: refresh,
        }
    }

    /// Sets the sandbox up, unless that is under way.
    pub(crate) fn install(&mut self, cx: &mut Context<Self>) {
        if self.state == State::Installing {
            return;
        }
        self.state = State::Installing;
        self.copied = false;
        cx.notify();
        let (work, home) = (self.work, self.home.clone());
        cx.spawn(async move |setup, cx| {
            let ended = cx
                .background_executor()
                .spawn(async move {
                    (work.set_up)()?;
                    match (work.works)(&home) {
                        Ok(true) => Ok(()),
                        _ => Err(Failure::StillOff),
                    }
                })
                .await;
            let _ = setup.update(cx, |setup, cx| {
                setup.state = match ended {
                    Ok(()) => State::On,
                    Err(failure) => State::Failed(failure),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Copies the command that sets the sandbox up by hand.
    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(sandbox::by_hand()));
        self.copied = true;
        cx.notify();
    }
}

fn works(home: &Home) -> Result<bool, Blocked> {
    let private = Private {
        folder: home.root.clone(),
        open: home.work(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Blocked::Failed)?;
    runtime
        .block_on(Sandbox::new(&private).ready())
        .map(|found| found.is_some())
}

#[cfg(test)]
#[path = "sandbox.test.rs"]
mod tests;
