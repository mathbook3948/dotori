//! The browser's screen for every window on every linked PC. The daemon opens the screen door that
//! the chat windows and the room cards connect to. While this PC holds the browser, it passes
//! each connection on to `dotori mcp` here. Otherwise it carries the connection to the PC that
//! holds the browser, whose daemon opens one on its own `dotori mcp` for it, so a card the
//! browser shows reaches the owner at whichever PC they are. When another PC takes the browser,
//! every connection ends and the windows connect again to where it is now.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_secret::Secret;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

use crate::browser_route::BROWSER_JOB;
use crate::door;
use crate::door::Door;
use crate::main_session::Linked;
use crate::pc_store::PcStore;

const OPEN: &str = "screen_open";
const INPUT: &str = "screen_input";
const CLOSE: &str = "screen_close";
const LINE: &str = "screen_line";
const CLOSED: &str = "screen_closed";
const HELLO_WAIT: Duration = Duration::from_secs(5);
const CONNECT_WAIT: Duration = Duration::from_secs(5);
const LINKED_EVERY: Duration = Duration::from_secs(5);
const LONGEST_LINE: u64 = 8 * 1024 * 1024;
const LONGEST_INPUT: u64 = 64 * 1024;
const FRAME_ROOM: usize = 2 * LONGEST_LINE as usize;
const CONNECTIONS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Holder {
    Here,
    At(String),
    Unknown,
}

struct Viewing {
    pc: String,
    lines: mpsc::UnboundedSender<String>,
    frame: watch::Sender<Option<String>>,
}

/// The daemon's end of the browser's screen.
pub(crate) struct ScreenRelay {
    store: PcStore,
    linked: OnceLock<Linked>,
    viewing: Mutex<HashMap<u64, Viewing>>,
    shown: Mutex<HashMap<(String, u64), mpsc::UnboundedSender<String>>>,
    next: AtomicU64,
}

impl ScreenRelay {
    /// The relay for this PC, whose `dotori mcp` keeps its screen door in `store`.
    pub(crate) fn new(store: PcStore) -> Arc<Self> {
        Arc::new(Self {
            store,
            linked: OnceLock::new(),
            viewing: Mutex::new(HashMap::new()),
            shown: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
        })
    }

    /// Links the relay to the other PCs, so the browser may be on one of them.
    pub(crate) fn link(&self, linked: Linked) {
        let _ = self.linked.set(linked);
    }

    /// Serves the windows of this PC on `listener` until the process ends. A window proves itself
    /// with `token`, as it would to `dotori mcp`.
    pub(crate) async fn serve(self: Arc<Self>, listener: TcpListener, token: Secret<String>) {
        let token = Arc::new(token);
        let open = Arc::new(tokio::sync::Semaphore::new(CONNECTIONS));
        loop {
            let Ok(permit) = Arc::clone(&open).acquire_owned().await else {
                return;
            };
            let Ok((stream, _)) = listener.accept().await else {
                time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            let relay = Arc::clone(&self);
            let token = Arc::clone(&token);
            tokio::spawn(async move {
                let _permit = permit;
                relay.window(stream, &token).await;
            });
        }
    }

    /// Takes in a message about the screen from another PC, and says whether it was one.
    pub(crate) fn hear(self: &Arc<Self>, heard: &Heard) -> bool {
        let message = &heard.message;
        let Some(kind) = message.get("kind").and_then(Value::as_str) else {
            return false;
        };
        if ![OPEN, INPUT, CLOSE, LINE, CLOSED].contains(&kind) {
            return false;
        }
        let Some(stream) = message.get("stream").and_then(Value::as_u64) else {
            return true;
        };
        let pc = heard.public_key.clone();
        let line = message.get("line").and_then(Value::as_str);
        match kind {
            OPEN => {
                let quiet = message.get("quiet").and_then(Value::as_bool) == Some(true);
                tokio::spawn(Arc::clone(self).show(pc, stream, quiet));
            }
            INPUT => {
                if let Some(line) = line
                    && let Some(shown) = self.shown.lock().expect("unpoisoned").get(&(pc, stream))
                {
                    let _ = shown.send(line.to_owned());
                }
            }
            CLOSE => {
                self.shown.lock().expect("unpoisoned").remove(&(pc, stream));
            }
            LINE => {
                if let Some(line) = line
                    && let Some(viewing) = self.viewing.lock().expect("unpoisoned").get(&stream)
                    && viewing.pc == pc
                {
                    if is_frame(line) {
                        viewing.frame.send_replace(Some(line.to_owned()));
                    } else {
                        let _ = viewing.lines.send(line.to_owned());
                    }
                }
            }
            _ => {
                let mut viewing = self.viewing.lock().expect("unpoisoned");
                if viewing.get(&stream).is_some_and(|viewing| viewing.pc == pc) {
                    viewing.remove(&stream);
                }
            }
        }
        true
    }

    fn holder(&self) -> (Holder, Option<watch::Receiver<Option<String>>>) {
        let Some(linked) = self.linked.get() else {
            return (Holder::Here, None);
        };
        let Some(watched) = linked.keeper.watch(BROWSER_JOB) else {
            return (Holder::Unknown, None);
        };
        let holder = match watched.borrow().as_deref() {
            Some(key) if key == linked.own => Holder::Here,
            Some(key) => Holder::At(key.to_owned()),
            None => Holder::Unknown,
        };
        (holder, Some(watched))
    }

    async fn window(&self, stream: TcpStream, token: &Secret<String>) {
        let (read, mut write) = stream.into_split();
        let mut read = BufReader::new(read);
        let mut first = Vec::new();
        let greeted = time::timeout(
            HELLO_WAIT,
            (&mut read)
                .take(LONGEST_INPUT)
                .read_until(b'\n', &mut first),
        )
        .await;
        if !matches!(greeted, Ok(Ok(1..))) {
            return;
        }
        let Ok(hello) = serde_json::from_slice::<Value>(&first) else {
            return;
        };
        if hello.get("token").and_then(Value::as_str) != Some(token.expose().as_str()) {
            return;
        }
        let quiet = hello.get("quiet") == Some(&Value::Bool(true));
        let (holder, watched) = self.holder();
        match holder {
            Holder::Here => {
                let Some(screen) = self.open_here(quiet).await else {
                    return;
                };
                let (mut from_screen, mut to_screen) = screen.into_split();
                tokio::select! {
                    _ = tokio::io::copy(&mut read, &mut to_screen) => {}
                    _ = tokio::io::copy(&mut from_screen, &mut write) => {}
                    () = moved(watched, Holder::Here, self.linked.get()) => {}
                }
            }
            Holder::At(pc) => {
                let Some(linked) = self.linked.get() else {
                    return;
                };
                let stream = self.next.fetch_add(1, Ordering::SeqCst);
                let (lines_tx, mut lines) = mpsc::unbounded_channel();
                let (frame_tx, mut frame) = watch::channel(None);
                self.viewing.lock().expect("unpoisoned").insert(
                    stream,
                    Viewing {
                        pc: pc.clone(),
                        lines: lines_tx,
                        frame: frame_tx,
                    },
                );
                let link = linked.hub.line_of(&pc);
                let opened = linked.hub.send(
                    &pc,
                    json!({ "kind": OPEN, "stream": stream, "quiet": quiet }),
                );
                if opened {
                    let (inputs_tx, mut inputs) = mpsc::channel::<String>(16);
                    let reader = tokio::spawn(read_lines(read, LONGEST_INPUT, inputs_tx));
                    let moved = moved(watched, Holder::At(pc.clone()), Some(linked));
                    tokio::pin!(moved);
                    let mut every = time::interval(LINKED_EVERY);
                    loop {
                        tokio::select! {
                            line = lines.recv() => {
                                let Some(line) = line else { break };
                                if write.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                            changed = frame.changed() => {
                                if changed.is_err() {
                                    break;
                                }
                                let line = frame.borrow_and_update().clone();
                                if let Some(line) = line
                                    && write.write_all(format!("{line}\n").as_bytes()).await.is_err()
                                {
                                    break;
                                }
                            }
                            _ = every.tick() => {
                                if !still_linked(linked, &pc, link) {
                                    break;
                                }
                            }
                            input = inputs.recv() => {
                                let Some(input) = input else { break };
                                let message = json!({ "kind": INPUT, "stream": stream, "line": input });
                                if !linked.hub.send(&pc, message) {
                                    break;
                                }
                            }
                            () = &mut moved => break,
                        }
                    }
                    reader.abort();
                }
                self.viewing.lock().expect("unpoisoned").remove(&stream);
                linked
                    .hub
                    .send(&pc, json!({ "kind": CLOSE, "stream": stream }));
            }
            Holder::Unknown => {}
        }
    }

    async fn show(self: Arc<Self>, pc: String, stream: u64, quiet: bool) {
        let Some(linked) = self.linked.get() else {
            return;
        };
        let (holder, watched) = self.holder();
        let screen = match holder {
            Holder::Here => self.open_here(quiet).await,
            Holder::At(_) | Holder::Unknown => None,
        };
        let Some(screen) = screen else {
            linked
                .hub
                .send(&pc, json!({ "kind": CLOSED, "stream": stream }));
            return;
        };
        let link = linked.hub.line_of(&pc);
        let key = (pc.clone(), stream);
        let (inputs_tx, mut inputs) = mpsc::unbounded_channel();
        self.shown
            .lock()
            .expect("unpoisoned")
            .insert(key.clone(), inputs_tx);
        let (read, mut write) = screen.into_split();
        let (lines_tx, mut lines) = mpsc::channel::<String>(16);
        let reader = tokio::spawn(read_lines(BufReader::new(read), LONGEST_LINE, lines_tx));
        let moved = moved(watched, Holder::Here, Some(linked));
        tokio::pin!(moved);
        let mut every = time::interval(LINKED_EVERY);
        loop {
            tokio::select! {
                line = lines.recv() => {
                    let Some(line) = line else { break };
                    let message = json!({ "kind": LINE, "stream": stream, "line": line });
                    let sent = if is_frame(&line) {
                        linked.hub.offer(&pc, &message, FRAME_ROOM) || still_linked(linked, &pc, link)
                    } else {
                        linked.hub.send(&pc, message)
                    };
                    if !sent {
                        break;
                    }
                }
                input = inputs.recv() => {
                    let Some(input) = input else { break };
                    if input.contains('\n') {
                        continue;
                    }
                    if write.write_all(format!("{input}\n").as_bytes()).await.is_err() {
                        break;
                    }
                }
                _ = every.tick() => {
                    if !still_linked(linked, &pc, link) {
                        break;
                    }
                }
                () = &mut moved => break,
            }
        }
        reader.abort();
        self.shown.lock().expect("unpoisoned").remove(&key);
        linked
            .hub
            .send(&pc, json!({ "kind": CLOSED, "stream": stream }));
    }

    async fn open_here(&self, quiet: bool) -> Option<TcpStream> {
        let door = Door::read(&self.store, door::BROWSER_SCREEN).ok()?;
        let mut stream = time::timeout(CONNECT_WAIT, TcpStream::connect(("127.0.0.1", door.port)))
            .await
            .ok()?
            .ok()?;
        let hello = json!({ "token": door.token.expose(), "quiet": quiet });
        stream
            .write_all(format!("{hello}\n").as_bytes())
            .await
            .ok()?;
        Some(stream)
    }
}

fn still_linked(linked: &Linked, pc: &str, link: Option<u64>) -> bool {
    link.is_some() && linked.hub.line_of(pc) == link
}

#[derive(Deserialize)]
struct Kind<'a> {
    kind: &'a str,
}

fn is_frame(line: &str) -> bool {
    serde_json::from_str::<Kind<'_>>(line).is_ok_and(|line| line.kind == "frame")
}

async fn moved(
    watched: Option<watch::Receiver<Option<String>>>,
    chosen: Holder,
    linked: Option<&Linked>,
) {
    let (Some(mut watched), Some(linked)) = (watched, linked) else {
        return std::future::pending().await;
    };
    loop {
        if watched.changed().await.is_err() {
            return std::future::pending().await;
        }
        let now = match watched.borrow_and_update().as_deref() {
            Some(key) if key == linked.own => Holder::Here,
            Some(key) => Holder::At(key.to_owned()),
            None => Holder::Unknown,
        };
        if now != chosen {
            return;
        }
    }
}

async fn read_lines(
    mut read: BufReader<impl AsyncRead + Unpin>,
    longest: u64,
    lines: mpsc::Sender<String>,
) {
    loop {
        let mut bytes = Vec::new();
        match (&mut read)
            .take(longest)
            .read_until(b'\n', &mut bytes)
            .await
        {
            Ok(0) | Err(_) => return,
            Ok(_) if !bytes.ends_with(b"\n") => return,
            Ok(_) => {
                let line = String::from_utf8_lossy(&bytes).trim_end().to_owned();
                if lines.send(line).await.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "screen_relay.test.rs"]
mod tests;
