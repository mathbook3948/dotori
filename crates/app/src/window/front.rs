//! Hands a launch's window to the process that already holds the windows. Every window runs in
//! that one process, so a second launch speaks to it over a line on this PC, and it opens the
//! window or brings it to the front, instead of starting another.

use std::thread;
use std::time::Duration;
use std::time::Instant;

use dotori_link::door::Lines;
use dotori_link::door::Proven;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio::sync::Semaphore;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::time;

use crate::door;
use crate::door::Door;
use crate::door::Name;
use crate::home::Home;
use crate::pc_store::PcStore;
use crate::window::Which;

const CALL_WAIT: Duration = Duration::from_secs(1);
const ANSWER_WAIT: Duration = Duration::from_secs(2);
const ASK_WAIT: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_millis(10);
const LINE: u64 = 256;
const LAUNCHES: usize = 8;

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
    shown: oneshot::Sender<Shown>,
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
        let (address, doorway) = dotori_link::door::open(Name::Windows)
            .map_err(|error| format!("cannot listen for another launch: {error}"))?;
        let runtime = runtime()?;
        let proven = {
            let _entered = runtime.enter();
            doorway
                .admit()
                .map_err(|error| format!("cannot listen for another launch: {error}"))?
        };
        let store = PcStore::new(home);
        store.open_door(&address)?;
        thread::spawn(move || runtime.block_on(keep(proven, asked)));
        Ok(Self {
            store,
            door: address,
        })
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        let _ = self.store.close_door(&self.door);
    }
}

/// Asks the process that already holds the windows to show the window of `which`, and tells what
/// came of it. `None` means no process took the call.
pub(crate) fn ask(home: &Home, which: Which) -> Option<Shown> {
    let store = PcStore::new(home);
    let runtime = runtime().ok()?;
    // ast-grep-ignore: movements-read-the-gpui-clock
    let until = Instant::now() + ASK_WAIT;
    loop {
        if let Ok(address) = door::read(&store, Name::Windows)
            && let Some(shown) = runtime.block_on(call(&address, which))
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

fn runtime() -> Result<Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("cannot start the line for another launch: {error}"))
}

async fn keep(mut proven: Proven, asked: mpsc::UnboundedSender<Ask>) {
    let launches = std::sync::Arc::new(Semaphore::new(LAUNCHES));
    loop {
        let Ok(permit) = std::sync::Arc::clone(&launches).acquire_owned().await else {
            return;
        };
        let Some(stream) = proven.next().await else {
            return;
        };
        if asked.is_closed() {
            return;
        }
        let asked = asked.clone();
        tokio::spawn(async move {
            let _permit = permit;
            serve(stream, &asked).await;
        });
    }
}

async fn serve(stream: TcpStream, asked: &mpsc::UnboundedSender<Ask>) {
    let (read, mut write) = stream.into_split();
    let Ok(Ok(Some(name))) = time::timeout(CALL_WAIT, Lines::new(read, LINE).next()).await else {
        return;
    };
    let Some(which) = Which::named(&name) else {
        return;
    };
    let (shown, showing) = oneshot::channel();
    if asked.send(Ask { which, shown }).is_err() {
        return;
    }
    let answer: &[u8] = match showing.await {
        Ok(Shown::Yes) => b"ok\n",
        Ok(Shown::Closing) | Err(_) => b"closing\n",
        Ok(Shown::Failed) => b"failed\n",
    };
    let _ = write.write_all(answer).await;
}

async fn call(address: &Door, which: Which) -> Option<Shown> {
    let stream = address.dial().await.ok()?;
    let (read, mut write) = stream.into_split();
    let asked = async {
        write
            .write_all(format!("{}\n", which.name()).as_bytes())
            .await
            .ok()?;
        time::timeout(ANSWER_WAIT, Lines::new(read, LINE).next())
            .await
            .ok()?
            .ok()?
    };
    match time::timeout(CALL_WAIT + ANSWER_WAIT, asked)
        .await
        .ok()??
        .as_str()
    {
        "ok" => Some(Shown::Yes),
        "closing" => Some(Shown::Closing),
        "failed" => Some(Shown::Failed),
        _ => None,
    }
}

#[cfg(test)]
#[path = "front.test.rs"]
mod tests;
