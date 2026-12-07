//! Hands a launch's window to the process that already holds the windows. Every window runs in
//! that one process, so a second launch speaks to it over a line on this PC, and it opens the
//! window or brings it to the front, instead of starting another.

use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use std::net::SocketAddr;
use std::net::TcpListener;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use tokio::sync::mpsc;

use crate::door::Door;
use crate::door::token;
use crate::home::Home;
use crate::window::Which;

const CONNECT_WAIT: Duration = Duration::from_millis(500);
const CALL_WAIT: Duration = Duration::from_secs(1);
const ASK_WAIT: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_millis(10);
const LINE: u64 = 256;

/// A launch's ask for the window of `which`. It is answered only once the window shows, so a
/// process that ends before then leaves the launch to open the window itself.
#[derive(Debug)]
pub(crate) struct Ask {
    pub(crate) which: Which,
    shown: std_mpsc::Sender<bool>,
}

impl Ask {
    /// Tells the launch whether its window now shows.
    pub(crate) fn answer(self, shown: bool) {
        let _ = self.shown.send(shown);
    }
}

/// The line another launch asks for a window on, kept for as long as any window is open.
#[derive(Debug)]
pub(crate) struct Front {
    path: PathBuf,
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
        let path = home.windows_front();
        address.write(&path)?;
        thread::spawn(move || keep(listener, address, asked));
        Ok(Self { path })
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Asks the process that already holds the windows to show the window of `which`. Tells whether
/// it took the call, so a launch whose process just ended can open the window itself.
pub(crate) fn ask(home: &Home, which: Which) -> bool {
    let path = home.windows_front();
    let until = Instant::now() + ASK_WAIT;
    loop {
        if let Ok(address) = Door::read(&path)
            && call(&address, which)
        {
            return true;
        }
        if Instant::now() >= until {
            return false;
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
        if token != address.token {
            continue;
        }
        let Some(which) = Which::named(name) else {
            continue;
        };
        let (shown, showing) = std_mpsc::channel();
        if asked.send(Ask { which, shown }).is_err() {
            return;
        }
        if showing.recv_timeout(CALL_WAIT) == Ok(true) {
            let _ = stream.write_all(b"ok\n");
        }
    }
}

fn line_sent(stream: &mut TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(CALL_WAIT)).ok()?;
    read_line(stream)
}

fn call(address: &Door, which: Which) -> bool {
    let target = SocketAddr::from(([127, 0, 0, 1], address.port));
    let Ok(mut stream) = TcpStream::connect_timeout(&target, CONNECT_WAIT) else {
        return false;
    };
    let timed = stream.set_write_timeout(Some(CALL_WAIT)).is_ok()
        && stream.set_read_timeout(Some(CALL_WAIT)).is_ok();
    timed
        && stream
            .write_all(format!("{} {}\n", address.token, which.name()).as_bytes())
            .is_ok()
        && read_line(&mut stream).as_deref() == Some("ok")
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
