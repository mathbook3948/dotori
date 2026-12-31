//! The files a line of the conversation names that are not at that place on this PC, found on
//! the PC that sent them.

use std::fmt;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use dotori_core::BoxFuture;
use dotori_link::window::ToWindow;
use tokio::sync::mpsc;
use tokio::sync::watch;

/// Where a file a line names is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sought {
    /// At this path on this PC, brought here when it was elsewhere.
    Here(String),
    /// On another PC, and not brought here.
    Elsewhere,
    Gone,
}

/// A piece of a file, with what tells whether the next piece is of the same file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePiece {
    pub size: u64,
    pub modified_ms: u64,
    pub bytes: Vec<u8>,
}

/// Finds files that were sent in the conversation from any of the owner's PCs.
pub trait Seeking: Send + Sync + 'static {
    /// Finds the file a line names at `path`, and brings it here when `whole` is set or it is
    /// small.
    fn seek(self: Arc<Self>, path: String, whole: bool) -> BoxFuture<'static, Sought>;

    /// Reads a piece of the file a line names at `path` from byte `at`, or nothing when no
    /// reachable PC has sent such a file.
    fn read(self: Arc<Self>, path: String, at: u64) -> BoxFuture<'static, Option<FilePiece>>;

    /// Changes each time a PC that may have a file comes into reach or goes out of it, or
    /// nothing while there is no other PC.
    fn reach(&self) -> Option<watch::Receiver<()>>;
}

impl fmt::Debug for dyn Seeking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Seeking")
    }
}

/// Tells the window where the file is. One nobody asked for by hand is looked for again each time
/// a PC comes into reach, until it is here or the window is gone.
pub(super) fn answer(
    seeking: Arc<dyn Seeking>,
    path: String,
    whole: bool,
    out: mpsc::UnboundedSender<String>,
) {
    tokio::spawn(async move {
        let mut reach = if whole { None } else { seeking.reach() };
        let mut told = None;
        loop {
            let sought = Arc::clone(&seeking).seek(path.clone(), whole).await;
            if told.as_ref() != Some(&sought) {
                tell(&path, &sought, &out);
            }
            if matches!(sought, Sought::Here(_)) {
                return;
            }
            told = Some(sought);
            let Some(reach) = &mut reach else {
                return;
            };
            tokio::select! {
                changed = reach.changed() => if changed.is_err() {
                    return;
                },
                () = out.closed() => return,
            }
        }
    });
}

fn tell(path: &str, sought: &Sought, out: &mpsc::UnboundedSender<String>) {
    let at = match sought {
        Sought::Here(at) => Some(at.clone()),
        Sought::Elsewhere | Sought::Gone => None,
    };
    if let Ok(line) = serde_json::to_string(&ToWindow::SoughtFile {
        path: path.to_owned(),
        at,
        elsewhere: *sought == Sought::Elsewhere,
    }) {
        let _ = out.send(line);
    }
}

pub(super) fn answer_piece(
    seeking: Arc<dyn Seeking>,
    path: String,
    at: u64,
    out: mpsc::UnboundedSender<String>,
) {
    tokio::spawn(async move {
        let piece = seeking.read(path.clone(), at).await;
        let (size, modified_ms) = piece
            .as_ref()
            .map_or((0, 0), |piece| (piece.size, piece.modified_ms));
        if let Ok(line) = serde_json::to_string(&ToWindow::FilePiece {
            path,
            at,
            size,
            modified_ms,
            data: piece.map(|piece| BASE64.encode(piece.bytes)),
        }) {
            let _ = out.send(line);
        }
    });
}

#[cfg(test)]
#[path = "sought.test.rs"]
mod tests;
