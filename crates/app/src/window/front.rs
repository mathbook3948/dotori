//! Hands a launch's window to the process that already holds the windows. Every window runs in
//! that one process, so a second launch speaks to it over a line on this PC, and it opens the
//! window or brings it to the front, instead of starting another.

use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use std::net::SocketAddr;
use std::net::TcpListener;
use std::net::TcpStream;
use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use tokio::sync::mpsc;

use crate::door;
use crate::door::Door;
use crate::door::token;
use crate::home::Home;
use crate::pc_store::PcStore;
use crate::window::Which;

const CONNECT_WAIT: Duration = Duration::from_millis(500);
const CALL_WAIT: Duration = Duration::from_secs(1);
const ANSWER_WAIT: Duration = Duration::from_secs(2);
const ASK_WAIT: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_millis(10);
const LINE: u64 = 256;

/// What came of a launch's ask for a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// The window shows.
    Yes,
    /// The process is ending with its last window, so the launch asks again until it takes the
    /// lock itself or reaches the process that comes next.
    Closing,
    /// The window could not open.
    Failed,
}

/// A launch's ask for the window of `which`. The launch hears only what the process answers, so a
/// process that ends first never tells it a window shows.
#[derive(Debug)]
pub(crate) struct Ask {
    pub(crate) which: Which,
    shown: std_mpsc::Sender<Shown>,
}

impl Ask {
    /// Tells the launch what came of its ask.
    pub(crate) fn answer(self, shown: Shown) {
        let _ = self.shown.send(shown);
    }
}

/// The line another launch asks for a window on, kept for as long as any window is open.
#[derive(Debug)]
pub(crate) struct Front {
    store: PcStore,
    door: Door,
}

impl Front {
    /// Listens for another launch, handing `asked` each window it asks for, and writes the
    /// address at which it is reached.
    pub(crate) fn open(home: &Home, asked: mpsc::UnboundedSender<Ask>) -> Result<Self, String> {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .map_err(|error| format!("cannot listen for another launch: {error}"))?;
        let port = listener
            .local_addr()
            .map_err(|error| format!("cannot read the listener's address: {error}"))?
            .port();
        let address = Door {
            port,
            token: token()?,
        };
        let store = PcStore::new(home);
        store.open_door(door::WINDOWS, &address)?;
        thread::spawn({
            let address = address.clone();
            move || keep(listener, address, asked)
        });
        Ok(Self {
            store,
            door: address,
        })
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        let _ = self.store.close_door(door::WINDOWS, &self.door);
    }
}

/// Asks the process that already holds the windows to show the window of `which`, and tells what
/// came of it. `None` means no process took the call.
pub(crate) fn ask(home: &Home, which: Which) -> Option<Shown> {
    let store = PcStore::new(home);
    // ast-grep-ignore: movements-read-the-gpui-clock
    let until = Instant::now() + ASK_WAIT;
    loop {
        if let Ok(address) = Door::read(&store, door::WINDOWS)
            && let Some(shown) = call(&address, which)
        {
            return Some(shown);
        }
        // ast-grep-ignore: movements-read-the-gpui-clock
        if Instant::now() >= until {
            return None;
        }
        thread::sleep(RETRY);
    }
}

fn keep(listener: TcpListener, address: Door, asked: mpsc::UnboundedSender<Ask>) {
    for mut stream in listener.incoming().flatten() {
        let Some(line) = line_sent(&mut stream) else {
            continue;
        };
        let Some((token, name)) = line.split_once(' ') else {
            continue;
        };
        if token != address.token.expose() {
            continue;
        }
        let Some(which) = Which::named(name) else {
            continue;
        };
        let (shown, showing) = std_mpsc::channel();
        if asked.send(Ask { which, shown }).is_err() {
            return;
        }
        let answer: &[u8] = match showing.recv() {
            Ok(Shown::Yes) => b"ok\n",
            Ok(Shown::Closing) | Err(_) => b"closing\n",
            Ok(Shown::Failed) => b"failed\n",
        };
        let _ = stream.write_all(answer);
    }
}

fn line_sent(stream: &mut TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(CALL_WAIT)).ok()?;
    read_line(stream)
}

fn call(address: &Door, which: Which) -> Option<Shown> {
    let target = SocketAddr::from(([127, 0, 0, 1], address.port));
    let mut stream = TcpStream::connect_timeout(&target, CONNECT_WAIT).ok()?;
    stream.set_write_timeout(Some(CALL_WAIT)).ok()?;
    stream.set_read_timeout(Some(ANSWER_WAIT)).ok()?;
    stream
        .write_all(format!("{} {}\n", address.token.expose(), which.name()).as_bytes())
        .ok()?;
    match read_line(&mut stream)?.as_str() {
        "ok" => Some(Shown::Yes),
        "closing" => Some(Shown::Closing),
        "failed" => Some(Shown::Failed),
        _ => None,
    }
}

fn read_line(stream: &mut TcpStream) -> Option<String> {
    let mut line = String::new();
    BufReader::new(stream.take(LINE))
        .read_line(&mut line)
        .ok()?;
    line.strip_suffix('\n').map(str::to_owned)
}

#[cfg(test)]
#[path = "front.test.rs"]
mod tests;
