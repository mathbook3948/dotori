//! The commands run_shell started on this PC. A command belongs to dotori and not to the call
//! that started it, so a call gives up waiting for a long one while the command goes on, and
//! whoever runs the main session by then asks for its end by the command's id. All of them end
//! with dotori.

use std::future;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::Weak;
use std::time::Duration;

use dotori_core::lock::locked;
use dotori_core::tool::Told;
use tokio::process::Child;
use tokio::sync::Notify;
use tokio::sync::watch;
use tokio::time;
use tokio::time::Instant;

use crate::process::Tree;

use super::shell::Given;
use super::shell::Stream;
use super::shell::outputs;

const ENDED_KEPT: usize = 64;
const LINE_SHOWN: usize = 200;
const STOPS_IN: Duration = Duration::from_secs(10);
const ENDED_WITH_DOTORI: &str = "dotori on that PC stopped while this command ran, and a command \
    stops with it, so it most likely did not get to its end.";
const CHECK_FIRST: &str = "Check what it did before you run it again.";

type Came = Result<String, String>;

/// The commands of this PC that still run, and the last ones that ended.
#[derive(Clone, Debug, Default)]
pub struct Commands(Arc<Mutex<Vec<Started>>>);

#[derive(Clone, Debug)]
struct Started {
    id: String,
    line: String,
    at: Instant,
    given: Arc<Given>,
    stdout: Stream,
    stderr: Stream,
    stop: Arc<Notify>,
    tree: Weak<Mutex<Tree>>,
    came: watch::Receiver<Option<Came>>,
}

impl Started {
    fn runs(&self) -> bool {
        self.came.borrow().is_none() && self.came.has_changed().is_ok()
    }

    fn so_far(&self) -> String {
        outputs(
            &self.stdout.so_far(&self.given),
            &self.stderr.so_far(&self.given),
        )
    }

    async fn end(mut self) -> Option<Came> {
        let came = self.came.wait_for(Option::is_some).await.ok()?;
        came.clone()
    }
}

/// A command the call that started it still waits for. Dropped before [`Waited::end_within`] is
/// done, it ends the command, so a call that was given up leaves nothing behind.
pub(super) struct Waited {
    commands: Commands,
    started: Option<Started>,
}

/// What a call that waited for a command has to tell.
pub(super) enum End {
    Came(Result<String, Told>),
    /// The command goes on under this id, and wrote this so far.
    GoesOn {
        id: String,
        so_far: String,
    },
}

impl Waited {
    pub(super) async fn end_within(mut self, patience: Option<Duration>) -> End {
        let Some(started) = self.started.clone() else {
            return End::Came(Err(ended_with_dotori()));
        };
        let end = started.clone().end();
        let came = match patience {
            Some(patience) => time::timeout(patience, end).await,
            None => Ok(end.await),
        };
        match came {
            Ok(Some(came)) => End::Came(came.map_err(Told::from)),
            Ok(None) => End::Came(Err(ended_with_dotori())),
            Err(_) => {
                self.started = None;
                End::GoesOn {
                    so_far: started.so_far(),
                    id: started.id,
                }
            }
        }
    }
}

impl Drop for Waited {
    fn drop(&mut self) {
        if let Some(started) = self.started.take() {
            if let Some(tree) = started.tree.upgrade() {
                end(&tree);
            }
            locked(&self.commands.0).retain(|kept| kept.id != started.id);
        }
    }
}

fn end(tree: &Mutex<Tree>) {
    drop(Tree(locked(tree).0.take()));
}

fn ended_with_dotori() -> Told {
    Told::happened(ENDED_WITH_DOTORI).next(CHECK_FIRST)
}

fn lasted(since: Instant) -> String {
    let seconds = since.elapsed().as_secs();
    match (seconds / 3600, seconds / 60 % 60) {
        (0, 0) => format!("{seconds} s"),
        (0, minutes) => format!("{minutes} min {} s", seconds % 60),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

impl Commands {
    /// Looks after `child`, which runs `line`, until it ends, or ends it with everything it
    /// started after `limit`.
    pub(super) fn start(
        &self,
        line: &str,
        mut child: Child,
        given: Given,
        limit: Option<Duration>,
    ) -> Waited {
        let given = Arc::new(given);
        let stdout = Stream::of(child.stdout.take());
        let stderr = Stream::of(child.stderr.take());
        let stop = Arc::new(Notify::new());
        let tree = Arc::new(Mutex::new(Tree(child.id())));
        let (tell, came) = watch::channel(None);
        let hidden = given.hide(line, false);
        let mut shown: String = hidden.chars().take(LINE_SHOWN).collect();
        if shown.len() < hidden.len() {
            shown.push('…');
        }
        let started = Started {
            id: uuid::Uuid::now_v7().simple().to_string()[20..].to_owned(),
            line: shown,
            at: Instant::now(),
            given: Arc::clone(&given),
            stdout: stdout.clone(),
            stderr: stderr.clone(),
            stop: Arc::clone(&stop),
            tree: Arc::downgrade(&tree),
            came,
        };
        tokio::spawn(async move {
            let over = async {
                match limit {
                    Some(limit) => time::sleep(limit).await,
                    None => future::pending().await,
                }
            };
            let ended: Result<Result<ExitStatus, String>, String> = tokio::select! {
                status = child.wait() => Ok(status.map_err(|error| error.to_string())),
                () = over => Err(format!(
                    "the command did not finish in {} seconds and was stopped",
                    limit.unwrap_or_default().as_secs()
                )),
                () = stop.notified() => Err(String::from("the command was stopped on request")),
            };
            match ended {
                Ok(_) => locked(&tree).0 = None,
                Err(_) => end(&tree),
            }
            let wrote = outputs(&stdout.drained(&given).await, &stderr.drained(&given).await);
            let came = match ended {
                Ok(Ok(status)) => {
                    let code = status.code().map_or_else(
                        || String::from("none (stopped by a signal)"),
                        |code| code.to_string(),
                    );
                    Ok(format!("exit code: {code}\n{wrote}"))
                }
                Ok(Err(error)) => Err(error),
                Err(why) => Err(format!("{why}. Its output so far:\n{wrote}")),
            };
            let _ = tell.send(Some(came));
        });
        let mut all = locked(&self.0);
        all.push(started.clone());
        let mut ended = all.iter().filter(|kept| !kept.runs()).count();
        all.retain(|kept| {
            let goes = ended > ENDED_KEPT && !kept.runs();
            ended -= usize::from(goes);
            !goes
        });
        drop(all);
        Waited {
            commands: self.clone(),
            started: Some(started),
        }
    }

    fn find(&self, id: &str) -> Option<Started> {
        locked(&self.0)
            .iter()
            .find(|started| started.id == id)
            .cloned()
    }

    /// Waits until the command `id` ended and says how. A command this dotori does not know
    /// ended with an earlier one.
    pub async fn end_of(&self, id: &str) -> Result<String, Told> {
        let Some(started) = self.find(id) else {
            return Err(ended_with_dotori());
        };
        let which = format!("This was command {id}: {}", started.line);
        match started.end().await {
            Some(Ok(text)) => Ok(format!("{text}\n{which}")),
            Some(Err(why)) => Err(Told::from(format!("{why}\n{which}"))),
            None => Err(ended_with_dotori()),
        }
    }

    /// How the command `id` goes, or which commands run when none is named.
    pub(super) fn read(&self, id: Option<&str>) -> Result<String, Told> {
        let Some(id) = id else {
            let running: Vec<String> = locked(&self.0)
                .iter()
                .filter(|started| started.runs())
                .map(|started| {
                    let (id, line) = (&started.id, &started.line);
                    format!("{id}, running for {}: {line}", lasted(started.at))
                })
                .collect();
            return Ok(if running.is_empty() {
                String::from("no command runs there now")
            } else {
                running.join("\n")
            });
        };
        let started = self.find(id).ok_or_else(|| unknown(id))?;
        if let Some(came) = started.came.borrow().clone() {
            return came.map_err(Told::from);
        }
        Ok(format!(
            "running for {}\n{}",
            lasted(started.at),
            started.so_far()
        ))
    }

    /// Ends the command `id` with everything it started.
    pub(super) async fn stop(&self, id: &str) -> Result<String, Told> {
        let started = self.find(id).ok_or_else(|| unknown(id))?;
        if !started.runs() {
            return Ok(String::from("the command had already ended"));
        }
        started.stop.notify_one();
        match time::timeout(STOPS_IN, started.end()).await {
            Ok(_) => Ok(String::from(
                "the command is stopped, and what it wrote until then comes as its end",
            )),
            Err(_) => Err(Told::from("the command has not ended yet")),
        }
    }
}

fn unknown(id: &str) -> Told {
    Told::happened(format!("no command {id} is known on that PC now"))
        .next("Call read_command without `id` to see the commands that run on a PC.")
}
