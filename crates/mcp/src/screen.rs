//! The browser's screen for the chat window: frames go out to every window that connected with
//! the token, and the owner's mouse and keys come back while they hold the browser. One JSON
//! object per line, like the app channel.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_link::door::Proven;
use dotori_link::screen::ScreenLine;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpStream;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

const HELLO_WAIT: Duration = Duration::from_secs(5);
const LINE: usize = dotori_link::screen::LINE_LONGEST;
const KEPT: usize = 8;
const WINDOWS: usize = 8;

/// What the windows ask of the browser.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Watch(bool),
    Take,
    /// The owner is done with the browser: it comes back when they hold it, and otherwise the
    /// ask their window was opened for ends, when it names one.
    Give(Option<u64>),
    Input(Value),
}

/// The meeting point between the browser and the chat windows that show it.
pub struct Screen {
    out: broadcast::Sender<Arc<str>>,
    pub(crate) state: Mutex<Value>,
    states: watch::Sender<Arc<str>>,
    asks: mpsc::UnboundedSender<Ask>,
    watching: AtomicUsize,
    fit: Mutex<Option<Fit>>,
    newest: Mutex<Option<Newest>>,
}

struct Newest {
    view: String,
    line: Arc<str>,
}

/// The room the owner's window has for the page while they hold the browser: its size in the
/// window's own points, and the screen's pixels for each of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fit {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale: f64,
}

impl Fit {
    /// How a page laid out `width` CSS pixels wide fills this window without being laid out
    /// again across: the CSS height that gives it the window's shape, and the pixels it gets for
    /// each CSS pixel so it is drawn at the window's own.
    pub(crate) fn over(self, width: f64) -> (u32, f64) {
        let across = f64::from(self.width) / width;
        let height = (f64::from(self.height) / across)
            .round()
            .clamp(120.0, 4320.0) as u32;
        (height, (self.scale * across).clamp(1.0, 4.0))
    }

    /// The fit a window's `size` line asks for, kept within what a screen can be.
    pub(crate) fn of(input: &Value) -> Option<Self> {
        let number = |name: &str| input.get(name).and_then(Value::as_f64);
        let (width, height) = (number("width")?, number("height")?);
        if !width.is_finite() || !height.is_finite() {
            return None;
        }
        Some(Self {
            width: width.round().clamp(160.0, 7680.0) as u32,
            height: height.round().clamp(120.0, 4320.0) as u32,
            scale: number("scale")
                .filter(|scale| scale.is_finite())
                .unwrap_or(1.0)
                .clamp(1.0, 4.0),
        })
    }
}

impl std::fmt::Debug for Screen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Screen").finish_non_exhaustive()
    }
}

impl Screen {
    /// The screen, and where the browser hears what windows ask of it.
    pub fn new() -> (Arc<Self>, mpsc::UnboundedReceiver<Ask>) {
        let (out, _) = broadcast::channel(KEPT);
        let (asks, heard) = mpsc::unbounded_channel();
        let state = json!({ "kind": "state", "mode": "idle" });
        let screen = Arc::new(Self {
            out,
            states: watch::Sender::new(Arc::from(state.to_string())),
            state: Mutex::new(state),
            asks,
            watching: AtomicUsize::new(0),
            fit: Mutex::new(None),
            newest: Mutex::new(None),
        });
        (screen, heard)
    }

    /// Whether any window shows the screen now.
    pub(crate) fn watched(&self) -> bool {
        self.watching.load(Ordering::SeqCst) > 0
    }

    /// The size the owner's window shows the page at, while they hold the browser.
    pub(crate) fn fit(&self) -> Option<Fit> {
        *self.fit.lock().expect("unpoisoned")
    }

    /// Keeps `fit` as the size the owner's window shows the page at, and says whether it changed.
    pub(crate) fn set_fit(&self, fit: Option<Fit>) -> bool {
        let mut kept = self.fit.lock().expect("unpoisoned");
        let changed = *kept != fit;
        *kept = fit;
        changed
    }

    /// Sends a picture of the window `view`, whose page is laid out `width` by `height` CSS
    /// pixels. The newest one is kept while any window watches, for a window that comes later:
    /// the browser sends a picture only when the page changes, so on a still page that window
    /// would wait for one that never comes.
    pub(crate) fn frame(&self, jpeg: &str, width: f64, height: f64, view: &str) {
        let line = json!({
            "kind": "frame",
            "jpeg": jpeg,
            "width": width,
            "height": height,
            "view": view,
        });
        let line: Arc<str> = Arc::from(line.to_string());
        if self.watched() {
            *self.newest.lock().expect("unpoisoned") = Some(Newest {
                view: view.to_owned(),
                line: Arc::clone(&line),
            });
        }
        let _ = self.out.send(line);
    }

    fn newest_of(&self, state: &Value) -> Option<Arc<str>> {
        let newest = self.newest.lock().expect("unpoisoned");
        let newest = newest.as_ref()?;
        (state.get("view").and_then(Value::as_str) == Some(newest.view.as_str()))
            .then(|| Arc::clone(&newest.line))
    }

    pub(crate) fn pointer(&self, x: f64, y: f64) {
        let line = json!({ "kind": "pointer", "x": x, "y": y });
        let _ = self.out.send(Arc::from(line.to_string()));
    }

    /// Changes some fields of the state every window sees, such as who holds the browser.
    pub(crate) fn update(&self, fields: Value) {
        let line = {
            let mut state = self.state.lock().expect("unpoisoned");
            if let (Some(state), Some(fields)) = (state.as_object_mut(), fields.as_object()) {
                for (key, value) in fields {
                    state.insert(key.clone(), value.clone());
                }
            }
            state.to_string()
        };
        let line: Arc<str> = Arc::from(line);
        self.states.send_replace(Arc::clone(&line));
        let _ = self.out.send(line);
    }

    /// Serves the windows [`Door`](dotori_link::door::Door) `proven` admits until the process
    /// ends.
    pub async fn serve(self: Arc<Self>, mut proven: Proven) {
        while let Some(stream) = proven.next().await {
            if self.watching.load(Ordering::SeqCst) >= WINDOWS {
                continue;
            }
            tokio::spawn(Arc::clone(&self).window(stream));
        }
    }

    async fn window(self: Arc<Self>, stream: TcpStream) {
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read);
        let mut first = String::new();
        let greeted = time::timeout(HELLO_WAIT, read_line(&mut lines, &mut first)).await;
        if !matches!(greeted, Ok(Ok(true))) {
            return;
        }
        let hello: Option<Value> = serde_json::from_str(first.trim()).ok();
        if hello.as_ref().and_then(|hello| hello.get("quiet")) == Some(&Value::Bool(true)) {
            self.listen(lines, write).await;
            return;
        }
        let mut out = self.out.subscribe();
        let state = self.state.lock().expect("unpoisoned").clone();
        if write
            .write_all(format!("{state}\n").as_bytes())
            .await
            .is_err()
        {
            return;
        }
        let first = self.watching.fetch_add(1, Ordering::SeqCst) == 0;
        if first {
            *self.newest.lock().expect("unpoisoned") = None;
            let _ = self.asks.send(Ask::Watch(true));
        } else if let Some(newest) = self.newest_of(&state)
            && (write.write_all(newest.as_bytes()).await.is_err()
                || write.write_all(b"\n").await.is_err())
        {
            self.left();
            return;
        }
        let asks = self.asks.clone();
        let mut heard = tokio::spawn(async move {
            let mut line = String::new();
            while let Ok(true) = read_line(&mut lines, &mut line).await {
                if let Some(ask) = ask_of(line.trim()) {
                    let _ = asks.send(ask);
                }
            }
        });
        loop {
            tokio::select! {
                sent = out.recv() => match sent {
                    Ok(sent) => {
                        if write.write_all(sent.as_bytes()).await.is_err() || write.write_all(b"\n").await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let state = self.state.lock().expect("unpoisoned").to_string();
                        if write.write_all(format!("{state}\n").as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                _ = &mut heard => break,
            }
        }
        heard.abort();
        self.left();
    }

    fn left(&self) {
        if self.watching.fetch_sub(1, Ordering::SeqCst) == 1 {
            *self.newest.lock().expect("unpoisoned") = None;
            let _ = self.asks.send(Ask::Watch(false));
        }
    }

    async fn listen(
        self: Arc<Self>,
        mut lines: BufReader<tokio::net::tcp::OwnedReadHalf>,
        mut write: tokio::net::tcp::OwnedWriteHalf,
    ) {
        let mut states = self.states.subscribe();
        let asks = self.asks.clone();
        let mut heard = tokio::spawn(async move {
            let mut line = String::new();
            while let Ok(true) = read_line(&mut lines, &mut line).await {
                if let Some(allowed) = allowed(line.trim()) {
                    let _ = asks.send(Ask::Input(allowed));
                }
            }
        });
        loop {
            let state = states.borrow_and_update().clone();
            if write.write_all(state.as_bytes()).await.is_err()
                || write.write_all(b"\n").await.is_err()
            {
                break;
            }
            tokio::select! {
                changed = states.changed() => if changed.is_err() {
                    break;
                },
                _ = &mut heard => break,
            }
        }
        heard.abort();
    }
}

async fn read_line(
    lines: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    line: &mut String,
) -> std::io::Result<bool> {
    line.clear();
    let mut bytes = Vec::new();
    let read = (&mut *lines)
        .take(LINE as u64)
        .read_until(b'\n', &mut bytes)
        .await?;
    if read == 0 || (read == LINE && !bytes.ends_with(b"\n")) {
        return Ok(false);
    }
    *line = String::from_utf8_lossy(&bytes).into_owned();
    Ok(true)
}

/// The answer to a log-in card in a listener's line, if it is one: whether to log in, with which
/// account, and whether to stop asking. A listener never types into a card.
pub(crate) fn allowed(line: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(line).ok()?;
    if ScreenLine::of(&value) != Some(ScreenLine::Fill) {
        return None;
    }
    Some(ScreenLine::Fill.line(json!({
        "id": value.get("id").and_then(Value::as_u64)?,
        "allow": value.get("allow").and_then(Value::as_bool)?,
        "trust": value.get("trust").and_then(Value::as_bool).unwrap_or(false),
        "account": value.get("account").and_then(Value::as_u64).unwrap_or(0),
    })))
}

/// What a window's line asks for, if it is something the browser does.
pub(crate) fn ask_of(line: &str) -> Option<Ask> {
    let value: Value = serde_json::from_str(line).ok()?;
    Some(match ScreenLine::of(&value)? {
        ScreenLine::Take => Ask::Take,
        ScreenLine::Give => Ask::Give(value.get("ask").and_then(Value::as_u64)),
        ScreenLine::Mouse
        | ScreenLine::Wheel
        | ScreenLine::Key
        | ScreenLine::Text
        | ScreenLine::Compose
        | ScreenLine::Pick
        | ScreenLine::Auth
        | ScreenLine::Fill
        | ScreenLine::Ask
        | ScreenLine::Size => Ask::Input(value),
    })
}

#[cfg(test)]
#[path = "screen.test.rs"]
mod tests;
