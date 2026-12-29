//! The files a line of the conversation names that are not at that place on this PC, found on
//! the PC that sent them.

use std::fmt;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use dotori_core::BoxFuture;
use dotori_link::window::ToWindow;
use tokio::sync::mpsc;

/// Where a file a line names is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sought {
    /// At this path on this PC, brought here when it was elsewhere.
    Here(String),
    /// On another PC that is reached now, and not brought here.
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
}

impl fmt::Debug for dyn Seeking {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Seeking")
    }
}

pub(super) fn answer(
    seeking: Arc<dyn Seeking>,
    path: String,
    whole: bool,
    out: mpsc::UnboundedSender<String>,
) {
    tokio::spawn(async move {
        let sought = seeking.seek(path.clone(), whole).await;
        let elsewhere = sought == Sought::Elsewhere;
        let at = match sought {
            Sought::Here(at) => Some(at),
            Sought::Elsewhere | Sought::Gone => None,
        };
        if let Ok(line) = serde_json::to_string(&ToWindow::SoughtFile {
            path,
            at,
            elsewhere,
        }) {
            let _ = out.send(line);
        }
    });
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
