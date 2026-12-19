//! The browser's screen for a window on another device, such as a phone. Such a window cannot
//! reach the screen door on this PC, so its line carries the screen both ways: this PC connects
//! to the door as a window on it does, passes on what the screen says, and writes what the window
//! answers. Pictures of the page go only when the window asks for the next one, so they never
//! pile up on a slow line.

use std::sync::Arc;
use std::time::Duration;

use dotori_link::window::Glance;
use dotori_link::window::ToWindow;
use dotori_secret::Secret;
use serde::Deserialize;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time;

/// Finds where the browser's screen door on this PC is now: its port and token, or `None` while
/// it is not open.
#[derive(Clone)]
pub struct ScreenDoor(Arc<dyn Fn() -> Option<(u16, Secret<String>)> + Send + Sync>);

impl ScreenDoor {
    pub fn new(find: impl Fn() -> Option<(u16, Secret<String>)> + Send + Sync + 'static) -> Self {
        Self(Arc::new(find))
    }
}

/// Reads what a window's drawer lists on this PC, worded for a window on another device.
#[derive(Clone)]
pub struct Glancer(Arc<dyn Fn() -> Glance + Send + Sync>);

impl Glancer {
    pub fn new(read: impl Fn() -> Glance + Send + Sync + 'static) -> Self {
        Self(Arc::new(read))
    }

    pub(super) async fn glance(&self, out: &mpsc::UnboundedSender<String>) {
        let read = Arc::clone(&self.0);
        if let Ok(glance) = tokio::task::spawn_blocking(move || read()).await {
            send(out, &ToWindow::Glanced { glance });
        }
    }
}

impl std::fmt::Debug for Glancer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Glancer")
    }
}

impl std::fmt::Debug for ScreenDoor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ScreenDoor")
    }
}

const RETRY: Duration = Duration::from_secs(1);
const CONNECT_WAIT: Duration = Duration::from_secs(5);
const LONGEST_LINE: u64 = 8 * 1024 * 1024;
const LONGEST_INPUT: usize = 64 * 1024;

/// What the window asks of the screen.
#[derive(Debug)]
pub(super) enum Asked {
    NextFrame,
    Line(String),
}

/// One window's watch of the screen. It ends when dropped.
pub(super) struct Watch {
    asked: mpsc::UnboundedSender<Asked>,
    task: JoinHandle<()>,
}

impl Watch {
    /// Starts watching the screen behind `door`, sending each line for the window to `out`.
    pub(super) fn start(door: ScreenDoor, out: mpsc::UnboundedSender<String>) -> Self {
        let (asked, asking) = mpsc::unbounded_channel();
        let task = tokio::spawn(watch(door, out, asking));
        Self { asked, task }
    }

    pub(super) fn ask(&self, asked: Asked) {
        let _ = self.asked.send(asked);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Frames {
    newest: Option<String>,
    wanted: bool,
}

impl Frames {
    fn due(&mut self) -> Option<String> {
        if !self.wanted {
            return None;
        }
        let frame = self.newest.take()?;
        self.wanted = false;
        Some(frame)
    }
}

async fn watch(
    door: ScreenDoor,
    out: mpsc::UnboundedSender<String>,
    mut asking: mpsc::UnboundedReceiver<Asked>,
) {
    let mut frames = Frames {
        newest: None,
        wanted: false,
    };
    loop {
        if let Some(stream) = connect(&door).await
            && let Ended::Window = carry(stream, &out, &mut asking, &mut frames).await
        {
            return;
        }
        frames.newest = None;
        if send(&out, &ToWindow::ScreenDown).is_none() {
            return;
        }
        let waited = time::sleep(RETRY);
        tokio::pin!(waited);
        loop {
            tokio::select! {
                () = &mut waited => break,
                asked = asking.recv() => match asked {
                    None => return,
                    Some(Asked::NextFrame) => frames.wanted = true,
                    Some(Asked::Line(_)) => {}
                },
            }
        }
    }
}

async fn connect(door: &ScreenDoor) -> Option<TcpStream> {
    let (port, token) = (door.0)()?;
    let mut stream = time::timeout(CONNECT_WAIT, TcpStream::connect(("127.0.0.1", port)))
        .await
        .ok()?
        .ok()?;
    let hello = json!({ "token": token.expose() });
    stream
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .ok()?;
    Some(stream)
}

enum Ended {
    Screen,
    Window,
}

async fn carry(
    stream: TcpStream,
    out: &mpsc::UnboundedSender<String>,
    asking: &mut mpsc::UnboundedReceiver<Asked>,
    frames: &mut Frames,
) -> Ended {
    let (read, mut write) = stream.into_split();
    let (lines_tx, mut lines) = mpsc::channel::<String>(4);
    let reader = tokio::spawn(read_lines(read, lines_tx));
    let ended = loop {
        tokio::select! {
            line = lines.recv() => {
                let Some(line) = line else { break Ended::Screen };
                if is_frame(&line) {
                    frames.newest = Some(line);
                } else if send(out, &ToWindow::Screen { line }).is_none() {
                    break Ended::Window;
                }
            }
            asked = asking.recv() => match asked {
                None => break Ended::Window,
                Some(Asked::NextFrame) => frames.wanted = true,
                Some(Asked::Line(line)) => {
                    if line.len() > LONGEST_INPUT || line.contains('\n') {
                        continue;
                    }
                    if write.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                        break Ended::Screen;
                    }
                }
            },
        }
        if let Some(line) = frames.due()
            && send(out, &ToWindow::Screen { line }).is_none()
        {
            break Ended::Window;
        }
    };
    reader.abort();
    ended
}

async fn read_lines(read: OwnedReadHalf, lines: mpsc::Sender<String>) {
    let mut read = BufReader::new(read);
    loop {
        let mut bytes = Vec::new();
        match (&mut read)
            .take(LONGEST_LINE)
            .read_until(b'\n', &mut bytes)
            .await
        {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let line = String::from_utf8_lossy(&bytes).trim().to_owned();
                if line.is_empty() {
                    continue;
                }
                if lines.send(line).await.is_err() {
                    return;
                }
            }
        }
    }
}

#[derive(Deserialize)]
struct Kind<'a> {
    #[serde(borrow)]
    kind: Option<&'a str>,
}

fn is_frame(line: &str) -> bool {
    serde_json::from_str::<Kind<'_>>(line).is_ok_and(|said| said.kind == Some("frame"))
}

fn send(out: &mpsc::UnboundedSender<String>, line: &ToWindow) -> Option<()> {
    out.send(serde_json::to_string(line).ok()?).ok()
}

#[cfg(test)]
#[path = "screen.test.rs"]
mod tests;
