//! A dotori daemon started for a test, and a window talking to it over its door.

use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use dotori_link::door::Door;
use dotori_link::door::Name;
use dotori_link::window::FromWindow;
use dotori_link::window::Hello;
use dotori_link::window::ToWindow;
use dotori_secret::Secret;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::io::Lines;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::process::Child;
use tokio::process::Command;
use tokio::time;

use crate::support::home::OFFLINE;
use crate::support::model;
use crate::support::pcs::peer_port;

pub const WAIT: Duration = Duration::from_secs(120);

pub struct Running {
    pub daemon: Child,
    pub home: PathBuf,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.daemon.start_kill();
        if std::thread::panicking()
            && let Ok(log) = std::fs::read_to_string(self.home.join("daemon.log"))
        {
            eprintln!("daemon.log:\n{log}");
        }
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.home).is_ok() || !self.home.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The port and token the daemon keeps in this PC's store while it runs.
/// The daemon's door as the daemon of `home` last wrote it, if any.
pub fn daemon_door(store: &Path) -> Option<Door> {
    if !store.exists() {
        return None;
    }
    rusqlite::Connection::open(store)
        .and_then(|store| {
            store.query_row(
                "SELECT port, token FROM doors WHERE name = 'daemon'",
                [],
                |row| {
                    Ok(Door {
                        name: Name::Daemon,
                        port: row.get(0)?,
                        secret: Secret::new(row.get(1)?),
                    })
                },
            )
        })
        .ok()
}

pub struct Window {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
}

impl Window {
    pub async fn open(home: &Path) -> Self {
        Self::greet(home, false).await
    }

    /// A connection that only asks dotori to quit, as an update does.
    pub async fn ask_to_quit(home: &Path) -> Self {
        Self::greet(home, true).await
    }

    async fn greet(home: &Path, quit: bool) -> Self {
        let store = home.join("pc.sqlite3");
        let stream = time::timeout(WAIT, async {
            loop {
                if let Some(door) = daemon_door(&store)
                    && let Ok(stream) = door.dial().await
                {
                    return stream;
                }
                time::sleep(Duration::from_millis(200)).await;
            }
        })
        .await
        .expect("the daemon opens its door in time");
        let (read, write) = stream.into_split();
        let mut window = Self {
            lines: BufReader::new(read).lines(),
            write,
        };
        window.send(&Hello { build: None, quit }).await;
        window
    }

    pub async fn send(&mut self, message: &impl serde::Serialize) {
        let mut line = serde_json::to_string(message).expect("json");
        line.push('\n');
        self.write
            .write_all(line.as_bytes())
            .await
            .expect("sent to the daemon");
    }

    /// The files of the next answer that gives the owner back a file.
    pub async fn file_back(&mut self) -> Vec<String> {
        self.until("the file comes back", |event| match event {
            ToWindow::Reply { text, files, .. } if text == super::model::FILE_BACK => {
                Some(files.clone())
            }
            _ => None,
        })
        .await
    }

    pub async fn say(&mut self, text: &str) {
        self.say_with(text, Vec::new()).await;
    }

    pub async fn say_with(&mut self, text: &str, files: Vec<String>) {
        self.send(&FromWindow::Say {
            quote: None,
            files,
            carried: Vec::new(),
            text: text.to_owned(),
            id: None,
            topic: None,
        })
        .await;
    }

    pub async fn until<T>(
        &mut self,
        what: &str,
        mut pick: impl FnMut(&ToWindow) -> Option<T>,
    ) -> T {
        time::timeout(WAIT, async {
            loop {
                let line = self
                    .lines
                    .next_line()
                    .await
                    .expect("read from the daemon")
                    .expect("the daemon keeps the window open");
                if let Ok(event) = serde_json::from_str::<ToWindow>(&line)
                    && let Some(found) = pick(&event)
                {
                    return found;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{what} in time"))
    }

    pub async fn greeted(&mut self) {
        let (mut live, mut greeted) = (false, false);
        self.until("the backlog to end and the first greeting", |event| {
            match event {
                ToWindow::Live { .. } => live = true,
                ToWindow::Reply { text, .. } if text == model::GREETED => {
                    greeted = true;
                }
                ToWindow::Traffic { channel, .. } if channel == "greeting" => {
                    panic!("a window was shown the greeting's traffic")
                }
                _ => {}
            }
            (live && greeted).then_some(())
        })
        .await;
    }

    pub async fn reply(&mut self, expected: &str) {
        self.until(&format!("the reply {expected:?}"), |event| match event {
            ToWindow::Reply { text, .. } if text == expected => Some(()),
            _ => None,
        })
        .await;
    }

    pub async fn asked_to_run(&mut self, command: &str) -> u64 {
        let written = serde_json::json!(command).to_string();
        self.until("a request to run the command", |event| match event {
            ToWindow::Ask {
                id, tool, input, ..
            } if tool.ends_with("run_shell") && input.contains(&written) => Some(*id),
            _ => None,
        })
        .await
    }

    pub async fn asked_to_type(&mut self) -> u64 {
        self.until("a card that asks for a value", |event| match event {
            ToWindow::Form { id, .. } => Some(*id),
            _ => None,
        })
        .await
    }

    /// The card that asks to keep a note, or `None` when the assistant has no tool for it yet.
    #[cfg(unix)]
    pub async fn asked_to_note(&mut self) -> Option<u64> {
        self.until("a card that asks to keep a note", |event| match event {
            ToWindow::Ask { id, tool, .. } if tool.ends_with(model::NOTE_TOOL) => Some(Some(*id)),
            ToWindow::Reply { text, .. } if text == model::NO_NOTES => Some(None),
            _ => None,
        })
        .await
    }

    pub async fn asked_to_set_up(&mut self, routine: &str) -> u64 {
        self.until("a card that shows the routine", |event| match event {
            ToWindow::Ask {
                id, tool, input, ..
            } if tool == "add_routine" && input.contains(routine) => Some(*id),
            _ => None,
        })
        .await
    }

    pub async fn decide(&mut self, id: u64, ok: bool) {
        self.send(&FromWindow::Decide {
            id,
            ok,
            app_wide: false,
        })
        .await;
        self.until("the decision shown", |event| match event {
            ToWindow::Decided {
                id: decided,
                ok: shown,
            } if *decided == id && *shown == ok => Some(()),
            _ => None,
        })
        .await;
    }
}

pub fn daemon(home: &Path) -> Child {
    daemon_renewing(home, "500")
}

/// Starts a daemon whose main session stays where it is unless a PC is silent for 8 s, so a busy
/// machine that holds a PC up for a moment does not move it.
#[cfg(unix)]
pub fn steady_daemon(home: &Path) -> Child {
    daemon_renewing(home, "2000")
}

/// Starts a daemon whose calls leave a command running after half a second.
pub fn impatient_daemon(home: &Path) -> Child {
    daemon_that_waits(home, "500")
}

/// Starts a daemon whose calls leave a command running after `ms` milliseconds.
pub fn daemon_that_waits(home: &Path, ms: &str) -> Child {
    let mut daemon = program(home);
    daemon.env("DOTORI_SHELL_PATIENCE_MS", ms);
    for_tests(daemon, home, "500")
}

fn daemon_renewing(home: &Path, every_ms: &str) -> Child {
    for_tests(program(home), home, every_ms)
}

fn for_tests(mut daemon: Command, home: &Path, every_ms: &str) -> Child {
    daemon
        .env("DOTORI_LEASE_RENEW_MS", every_ms)
        .env("DOTORI_TEST_WITHOUT_TRAY", "1")
        .env("DOTORI_TEST_WITHOUT_KEYCHAIN", "1");
    logged(daemon, home)
}

/// `dotori serve` on the server at `home`, which keeps its keys out of the keychain by itself.
#[cfg(target_os = "linux")]
pub fn server(home: &Path) -> Child {
    let mut server = program(home);
    server.arg("serve").env("DOTORI_TEST_AS_ROOT", "1");
    logged(server, home)
}

/// The program as a test PC at `home` runs it.
pub fn program(home: &Path) -> Command {
    let mut program = Command::new(env!("CARGO_BIN_EXE_dotori"));
    program
        .env("DOTORI_HOME", home)
        .env("DOTORI_PEER_PORT", peer_port(home).to_string())
        .env("DOTORI_LEASE_RENEW_MS", "500")
        .env("DOTORI_GATHER_MS", "100")
        .env("HTTPS_PROXY", OFFLINE)
        .env("HTTP_PROXY", OFFLINE)
        .env("ALL_PROXY", OFFLINE)
        .env("NO_PROXY", "127.0.0.1,localhost");
    program
}

fn logged(mut program: Command, home: &Path) -> Child {
    let log = std::fs::File::create(home.join("daemon.log")).expect("a log");
    program
        .stdin(Stdio::null())
        .stdout(log.try_clone().expect("a log"))
        .stderr(log)
        .kill_on_drop(true)
        .spawn()
        .expect("the daemon starts")
}
