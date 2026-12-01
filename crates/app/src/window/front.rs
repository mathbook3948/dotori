//! Brings an open window to the front when the owner asks for it again. Windows run as processes
//! of their own, so a second launch speaks to the first over a line on this PC instead of opening
//! another window.

use std::fs;
use std::io::Read;
use std::io::Write;
use std::net::SocketAddr;
use std::net::TcpListener;
use std::net::TcpStream;
use std::path::Path;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use serde::Deserialize;
use serde::Serialize;
use tokio::sync::mpsc;

use crate::door::keep_private;
use crate::door::token;
use crate::home::Home;
use crate::window::Which;

const CONNECT_WAIT: Duration = Duration::from_millis(500);
const CALL_WAIT: Duration = Duration::from_secs(1);
const RAISE_WAIT: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_millis(10);
const LINE: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Address {
    port: u16,
    token: String,
}

impl Address {
    fn write(&self, path: &Path) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|error| error.to_string())?;
        keep_private(path, &text)
    }

    fn read(path: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
    }
}

/// The line that another launch calls a window on, kept for as long as the window is open.
#[derive(Debug)]
pub(crate) struct Front {
    path: PathBuf,
}

impl Front {
    /// Listens for another launch, telling `raised` when one asks, and writes the address at
    /// which it is reached.
    pub(crate) fn open(
        home: &Home,
        which: Which,
        raised: mpsc::UnboundedSender<()>,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .map_err(|error| format!("cannot listen for another launch: {error}"))?;
        let port = listener
            .local_addr()
            .map_err(|error| format!("cannot read the listener's address: {error}"))?
            .port();
        let address = Address {
            port,
            token: token()?,
        };
        let path = home.window_front(which.name());
        address.write(&path)?;
        thread::spawn(move || keep(listener, address, raised));
        Ok(Self { path })
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Asks the window of `which` that is already open to come to the front. Tells whether a window
/// took the call, so a launch whose window just closed can open one instead.
pub(crate) fn raise(home: &Home, which: Which) -> bool {
    let path = home.window_front(which.name());
    let until = Instant::now() + RAISE_WAIT;
    loop {
        if let Ok(address) = Address::read(&path)
            && call(&address)
        {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        thread::sleep(RETRY);
    }
}

fn keep(listener: TcpListener, address: Address, raised: mpsc::UnboundedSender<()>) {
    for mut stream in listener.incoming().flatten() {
        let Some(sent) = token_sent(&mut stream) else {
            continue;
        };
        if sent != address.token {
            continue;
        }
        if raised.send(()).is_err() {
            return;
        }
        let _ = stream.write_all(b"ok\n");
    }
}

fn token_sent(stream: &mut TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(CALL_WAIT)).ok()?;
    let mut line = [0_u8; LINE];
    let mut read = 0;
    while read < line.len() {
        match stream.read(&mut line[read..]) {
            Ok(0) => break,
            Ok(now) => {
                read += now;
                if line[..read].contains(&b'\n') {
                    break;
                }
            }
            Err(_) => return None,
        }
    }
    let sent = line[..read]
        .iter()
        .position(|byte| *byte == b'\n')
        .unwrap_or(read);
    String::from_utf8(line[..sent].to_vec()).ok()
}

fn call(address: &Address) -> bool {
    let target = SocketAddr::from(([127, 0, 0, 1], address.port));
    let Ok(mut stream) = TcpStream::connect_timeout(&target, CONNECT_WAIT) else {
        return false;
    };
    let timed = stream.set_write_timeout(Some(CALL_WAIT)).is_ok()
        && stream.set_read_timeout(Some(CALL_WAIT)).is_ok();
    if !timed
        || stream
            .write_all(format!("{}\n", address.token).as_bytes())
            .is_err()
    {
        return false;
    }
    let mut reply = [0_u8; 4];
    let mut read = 0;
    while read < reply.len() {
        match stream.read(&mut reply[read..]) {
            Ok(0) => break,
            Ok(now) => {
                read += now;
                if reply[..read].contains(&b'\n') {
                    break;
                }
            }
            Err(_) => return false,
        }
    }
    &reply[..read] == b"ok\n"
}

#[cfg(test)]
#[path = "front.test.rs"]
mod tests;
