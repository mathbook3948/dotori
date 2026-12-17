use std::thread;
use std::time::Duration;

use dotori_connectors::channel::app::FromWindow;
use dotori_connectors::channel::app::Hello;
use dotori_connectors::channel::app::STILL;
use dotori_connectors::channel::app::ToWindow;
use dotori_connectors::channel::app::Welcome;
use dotori_connectors::channel::app::build;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time;

use crate::door;
use crate::home::Home;
use crate::lock::Exclusive;
use crate::pc_store::PcStore;

const RETRY: Duration = Duration::from_secs(2);
const WELCOME_WAIT: Duration = Duration::from_secs(5);
const QUIT_WAIT: Duration = Duration::from_secs(30);
const QUIET: Duration = STILL.saturating_mul(3);
const NOT_RUNNING: &str = "dotori is not running";
const SILENT: &str = "dotori is not reachable: it stopped answering";
const DID_NOT_QUIT: &str = "dotori did not take the ask to quit";
/// Why the link is down when the daemon runs another build than the window, as when dotori was
/// rebuilt or updated while it ran.
pub(crate) const OTHER_BUILD: &str = "dotori runs another build";
/// Why the link is down while the daemon it started is not up yet.
pub(crate) const STARTING: &str = "dotori is starting";
/// Why the link is down when the daemon it started never came up.
pub(crate) const COULD_NOT_START: &str = "dotori could not start";
const START_RETRIES: u32 = 7;

/// What a window learns from its link to the daemon, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Update {
    /// The daemon welcomed the window, so it took the token and runs the same build, or the
    /// daemon starts the backlog over. The backlog follows, so a window drops what it showed
    /// before.
    Connected,
    Down(String),
    Event(ToWindow),
    /// dotori stopped after this window saw it running, as when the owner quits from the tray, so
    /// the window closes too. A quitting dotori says so first, so the window closes at once.
    /// Only an update starts it again, and that opens a new chat window, so there is nothing to
    /// wait for.
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Daemon {
    /// The lock has never been held in this window's sight.
    Unseen,
    /// This window started dotori and has found the lock free `free` times since.
    Started { free: u32 },
    /// The lock was held, so dotori was running or starting.
    Seen,
    /// The window connected.
    Reached,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Gone,
    Start,
    Starting,
    CouldNotStart,
    /// The lock is held, so the failure is the link's own and it shows as it is.
    Show,
}

fn step(daemon: Daemon, free: bool) -> (Step, Daemon) {
    match (free, daemon) {
        (false, _) => (Step::Show, daemon),
        (true, Daemon::Seen | Daemon::Reached) => (Step::Gone, daemon),
        (true, Daemon::Unseen) => (Step::Start, Daemon::Started { free: 0 }),
        (true, Daemon::Started { free }) if free + 1 >= START_RETRIES => {
            (Step::CouldNotStart, Daemon::Started { free: free + 1 })
        }
        (true, Daemon::Started { free }) => (Step::Starting, Daemon::Started { free: free + 1 }),
    }
}

/// A window's link to the daemon. It reconnects after a hang-up while dotori keeps running, as
/// when the window fell behind, and after hearing nothing for a while, so that only shows as
/// `Down` followed by `Connected`. When dotori
/// itself stops the window closes instead. A window does not send on `say` after `Down` until
/// the next `Connected`, since that would go out late and unseen.
#[derive(Debug)]
pub(crate) struct Link {
    pub(crate) updates: mpsc::UnboundedReceiver<Update>,
    pub(crate) say: mpsc::UnboundedSender<FromWindow>,
}

impl Link {
    /// Waits while the daemon is still starting, then gives the link back with what it heard
    /// next: `Connected`, or why it stays down. A window that takes the link then shows that at
    /// once, never the moments before. `None` once dotori is gone.
    pub(crate) async fn reached(mut self) -> Option<(Self, Update)> {
        loop {
            match self.updates.recv().await? {
                Update::Down(reason) if reason == STARTING => {}
                Update::Gone => return None,
                update => return Some((self, update)),
            }
        }
    }
}

/// Starts the link on a thread of its own, so any UI loop can read `updates`.
pub(crate) fn open(home: Home) -> Link {
    let (updates_tx, updates) = mpsc::unbounded_channel();
    let (say, said) = mpsc::unbounded_channel();
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        match runtime {
            Ok(runtime) => runtime.block_on(keep(home, build(), updates_tx, said)),
            Err(error) => {
                let _ = updates_tx.send(Update::Down(error.to_string()));
            }
        }
    });
    Link { updates, say }
}

async fn keep(
    home: Home,
    build: &str,
    updates: mpsc::UnboundedSender<Update>,
    mut said: mpsc::UnboundedReceiver<FromWindow>,
) {
    let mut daemon = Daemon::Unseen;
    let mut logged = String::new();
    loop {
        let reason = match session(&home, build, &updates, &mut said, &mut daemon).await {
            Ok(Ended::WindowClosed) => return,
            Ok(Ended::Quitting) => {
                let _ = updates.send(Update::Gone);
                return;
            }
            Ok(Ended::HungUp) => String::from("dotori closed the connection"),
            Err(error) => error,
        };
        let (next, after) = step(daemon, reason == NOT_RUNNING);
        daemon = after;
        let reason = match next {
            Step::Gone => {
                let _ = updates.send(Update::Gone);
                return;
            }
            Step::Start => {
                crate::tray::start();
                String::from(STARTING)
            }
            Step::Starting => String::from(STARTING),
            Step::CouldNotStart => String::from(COULD_NOT_START),
            Step::Show => reason,
        };
        if reason != logged {
            eprintln!("dotori: link: {reason}");
            logged.clone_from(&reason);
        }
        if updates.send(Update::Down(reason)).is_err() {
            return;
        }
        time::sleep(RETRY).await;
    }
}

#[derive(Debug)]
enum Ended {
    WindowClosed,
    HungUp,
    Quitting,
}

async fn session(
    home: &Home,
    build: &str,
    updates: &mpsc::UnboundedSender<Update>,
    said: &mut mpsc::UnboundedReceiver<FromWindow>,
    daemon: &mut Daemon,
) -> Result<Ended, String> {
    if !Exclusive::held(&home.lock())? {
        return Err(String::from(NOT_RUNNING));
    }
    if *daemon != Daemon::Reached {
        *daemon = Daemon::Seen;
    }
    let door = PcStore::new(home)
        .door(door::DAEMON)?
        .ok_or_else(|| String::from(STARTING))?;
    let stream = TcpStream::connect(("127.0.0.1", door.port))
        .await
        .map_err(|error| format!("dotori is not reachable: {error}"))?;
    let (read, mut write) = stream.into_split();
    let hello = Hello {
        token: door.token,
        build: Some(String::from(build)),
        quit: false,
    };
    let hello = serde_json::to_string(&hello).map_err(|error| error.to_string())?;
    line(&mut write, &hello).await?;
    let mut events = BufReader::new(read).lines();
    let first = match time::timeout(WELCOME_WAIT, events.next_line()).await {
        Err(_) => return Err(String::from(SILENT)),
        Ok(Ok(Some(text))) => text,
        Ok(Ok(None)) => return Ok(Ended::HungUp),
        Ok(Err(error)) => return Err(format!("dotori is not reachable: {error}")),
    };
    if let Ok(ToWindow::Quitting) = serde_json::from_str(&first) {
        return Ok(Ended::Quitting);
    }
    match serde_json::from_str::<Welcome>(&first) {
        Ok(welcome) if welcome.build == build => {}
        _ => return Err(String::from(OTHER_BUILD)),
    }
    *daemon = Daemon::Reached;
    if updates.send(Update::Connected).is_err() {
        return Ok(Ended::WindowClosed);
    }
    let quiet = time::sleep(QUIET);
    tokio::pin!(quiet);
    loop {
        tokio::select! {
            event = events.next_line() => match event {
                Ok(Some(text)) => {
                    match forward(updates, &text) {
                        Heard::Passed => {}
                        Heard::WindowClosed => return Ok(Ended::WindowClosed),
                        Heard::Quitting => return Ok(Ended::Quitting),
                    }
                    quiet.as_mut().reset(time::Instant::now() + QUIET);
                }
                Ok(None) => return Ok(Ended::HungUp),
                Err(error) => return Err(format!("dotori is not reachable: {error}")),
            },
            () = &mut quiet => return Err(String::from(SILENT)),
            message = said.recv() => match message {
                Some(message) => {
                    let said = serde_json::to_string(&message).map_err(|error| error.to_string())?;
                    line(&mut write, &said).await?;
                }
                None => return Ok(Ended::WindowClosed),
            },
        }
    }
}

/// Asks the running dotori to quit over a connection of its own, as an update does once the new
/// version waits to go in, and waits until dotori says it quits. Fails when dotori is not
/// running, runs another build, or does not take the ask in time.
pub(crate) async fn ask_to_quit(home: &Home) -> Result<(), String> {
    if !Exclusive::held(&home.lock())? {
        return Err(String::from(NOT_RUNNING));
    }
    let door = PcStore::new(home)
        .door(door::DAEMON)?
        .ok_or_else(|| String::from(STARTING))?;
    let stream = TcpStream::connect(("127.0.0.1", door.port))
        .await
        .map_err(|error| format!("dotori is not reachable: {error}"))?;
    let (read, mut write) = stream.into_split();
    let hello = Hello {
        token: door.token,
        build: Some(String::from(build())),
        quit: true,
    };
    line(
        &mut write,
        &serde_json::to_string(&hello).map_err(|error| error.to_string())?,
    )
    .await?;
    let mut answers = BufReader::new(read).lines();
    let first = time::timeout(WELCOME_WAIT, answers.next_line())
        .await
        .map_err(|_| String::from(SILENT))?
        .map_err(|error| format!("dotori is not reachable: {error}"))?
        .unwrap_or_default();
    match serde_json::from_str::<Welcome>(&first) {
        Ok(welcome) if welcome.build == build() => {}
        _ => return Err(String::from(OTHER_BUILD)),
    }
    let answer = time::timeout(QUIT_WAIT, answers.next_line())
        .await
        .map_err(|_| String::from(DID_NOT_QUIT))?
        .map_err(|error| format!("dotori is not reachable: {error}"))?
        .unwrap_or_default();
    match serde_json::from_str::<ToWindow>(&answer) {
        Ok(ToWindow::Quitting) => Ok(()),
        _ => Err(String::from(DID_NOT_QUIT)),
    }
}

enum Heard {
    Passed,
    WindowClosed,
    Quitting,
}

fn forward(updates: &mpsc::UnboundedSender<Update>, text: &str) -> Heard {
    let sent = match serde_json::from_str::<ToWindow>(text) {
        Ok(ToWindow::Quitting) => return Heard::Quitting,
        Ok(ToWindow::Again) => updates.send(Update::Connected),
        Ok(event) => updates.send(Update::Event(event)),
        Err(error) => {
            eprintln!("dotori: link: passed over a line from dotori it cannot read: {error}");
            Ok(())
        }
    };
    match sent {
        Ok(()) => Heard::Passed,
        Err(_) => Heard::WindowClosed,
    }
}

async fn line(write: &mut tokio::net::tcp::OwnedWriteHalf, text: &str) -> Result<(), String> {
    let sent = async {
        write.write_all(text.as_bytes()).await?;
        write.write_all(b"\n").await
    };
    sent.await
        .map_err(|error| format!("dotori is not reachable: {error}"))
}

#[cfg(test)]
#[path = "link.test.rs"]
mod tests;
