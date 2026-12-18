//! A chat window on another device, such as a phone. It joins the owner's PCs with a code as a
//! PC does, then opens a line to one PC and talks to it as one of that PC's windows.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::time;

use crate::Code;
use crate::Identity;
use crate::KEY;
use crate::window::FromWindow;
use crate::window::ToWindow;
use crate::wire;
use crate::wire::Hello;
use crate::wire::Outbox;
use crate::wire::Refused;
use crate::wire::Start;

const DIAL_WAIT: Duration = Duration::from_secs(5);

/// The PC a window joined: its key, to open lines to it later, and what it said about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joined {
    pub public_key: [u8; KEY],
    pub hello: Hello,
}

/// Joins the owner's PCs as a window, with the `code` the PC at `address` handed out. That PC
/// approves this device as a window, and the PCs share it among themselves.
pub async fn join(
    identity: &Identity,
    hello: &Hello,
    code: &Code,
    address: &str,
) -> Result<Joined, Refused> {
    let stream = reach(address).await?;
    let line = wire::dial(
        stream,
        identity,
        &code.public_key,
        Start::Join(code.secret),
        &as_window(hello),
    )
    .await?;
    Ok(Joined {
        public_key: line.public_key,
        hello: line.hello.clone(),
    })
}

/// An open line from this window to one PC.
#[derive(Debug)]
pub struct Window {
    outbox: Outbox,
    heard: Mutex<mpsc::UnboundedReceiver<Value>>,
    carrying: tokio::task::JoinHandle<Result<(), String>>,
}

impl Drop for Window {
    fn drop(&mut self) {
        self.outbox.hang_up();
        self.carrying.abort();
    }
}

/// Opens a line to the PC with `key` at `address`, which approved this device as a window. The
/// PC first sends what the conversation holds, then everything new.
pub async fn open(
    identity: &Identity,
    hello: &Hello,
    key: &[u8; KEY],
    address: &str,
) -> Result<Window, Refused> {
    let stream = reach(address).await?;
    let line = wire::dial(stream, identity, key, Start::Link, &as_window(hello)).await?;
    let (outbox, outgoing) = wire::outbox();
    let (heard, hearing) = mpsc::unbounded_channel();
    let carrying = tokio::spawn(line.carry(outgoing, heard));
    Ok(Window {
        outbox,
        heard: Mutex::new(hearing),
        carrying,
    })
}

impl Window {
    /// Queues `said` for the PC without waiting, and says whether it was queued.
    pub fn say(&self, said: &FromWindow) -> bool {
        serde_json::to_vec(said)
            .is_ok_and(|said| self.outbox.put(Arc::from(said.into_boxed_slice())))
    }

    /// Ends the line at once. A caller waiting on [`Window::next`] gets `None`.
    pub fn close(&self) {
        self.outbox.hang_up();
    }

    /// The next line the PC sends, or `None` once the line is gone. A line this build does not
    /// know is passed over. Lines go to one caller at a time, in order.
    pub async fn next(&self) -> Option<ToWindow> {
        let mut heard = self.heard.lock().await;
        loop {
            if let Ok(line) = serde_json::from_value(heard.recv().await?) {
                return Some(line);
            }
        }
    }
}

fn as_window(hello: &Hello) -> Hello {
    Hello {
        window: true,
        ..hello.clone()
    }
}

async fn reach(address: &str) -> Result<TcpStream, Refused> {
    match time::timeout(DIAL_WAIT, TcpStream::connect(address)).await {
        Err(_) => Err(Refused::from(format!("{address} did not answer in time"))),
        Ok(Err(error)) => Err(Refused::from(format!("cannot reach {address}: {error}"))),
        Ok(Ok(stream)) => Ok(stream),
    }
}
