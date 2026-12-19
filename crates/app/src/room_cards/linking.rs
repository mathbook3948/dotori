use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::channel::app::Published;
use dotori_link::window::ToWindow;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpStream;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::time;

use crate::confirm::Status;
use crate::door;
use crate::door::Door;
use crate::home::Home;
use crate::pc_store::PcStore;

use super::RoomCards;

const RETRY: Duration = Duration::from_secs(1);
const CONNECT_WAIT: Duration = Duration::from_secs(5);
const LINE: u64 = 256 * 1024;

/// Settles the chats' cards for calls as every window is told what came of them. When some of
/// those lines were missed, the cards are settled by what `status` says of each call instead.
pub(crate) async fn follow(
    cards: Arc<RoomCards>,
    mut published: broadcast::Receiver<Published>,
    status: impl Fn(u64) -> Status + Send,
) {
    loop {
        let line = match published.recv().await {
            Ok(published) => published.line,
            Err(RecvError::Lagged(_)) => {
                cards.resync(&status);
                continue;
            }
            Err(RecvError::Closed) => return,
        };
        match serde_json::from_str::<ToWindow>(&line) {
            Ok(ToWindow::Decided { id, ok }) => cards.decided(id, Some(ok)),
            Ok(ToWindow::Lapsed { id }) => cards.decided(id, None),
            Ok(ToWindow::Retried) => cards.retried(),
            Ok(
                ToWindow::Reply { .. }
                | ToWindow::Owner { .. }
                | ToWindow::Traffic { .. }
                | ToWindow::Ask { .. },
            ) => cards.failure_passed(),
            _ => {}
        }
    }
}

/// Listens to the browser's screen on this PC as no window does, so the cards it shows can go
/// to a chat, and sends it `lines`, the owner's answers from the chats. It connects again
/// whenever the MCP server starts again.
pub(crate) async fn tap(
    home: Home,
    cards: Arc<RoomCards>,
    mut lines: mpsc::UnboundedReceiver<Value>,
) {
    loop {
        if listen(&home, &cards, &mut lines).await.is_none() {
            return;
        }
        time::sleep(RETRY).await;
    }
}

async fn listen(
    home: &Home,
    cards: &Arc<RoomCards>,
    lines: &mut mpsc::UnboundedReceiver<Value>,
) -> Option<()> {
    let Ok(door) = Door::read(&PcStore::new(home), door::SCREEN) else {
        return Some(());
    };
    let Ok(Ok(stream)) =
        time::timeout(CONNECT_WAIT, TcpStream::connect(("127.0.0.1", door.port))).await
    else {
        return Some(());
    };
    let (read, mut write) = stream.into_split();
    let hello = json!({ "token": door.token, "quiet": true }).to_string();
    if write
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .is_err()
    {
        return Some(());
    }
    let (states_tx, mut states) = mpsc::channel::<Value>(4);
    let reader = tokio::spawn(async move {
        let mut read = BufReader::new(read);
        loop {
            let mut bytes = Vec::new();
            match (&mut read).take(LINE).read_until(b'\n', &mut bytes).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {
                    if let Ok(state) = serde_json::from_slice::<Value>(&bytes)
                        && states_tx.send(state).await.is_err()
                    {
                        return;
                    }
                }
            }
        }
    });
    let ended = loop {
        tokio::select! {
            state = states.recv() => {
                let Some(state) = state else { break Some(()) };
                cards.browser_state(&state);
            }
            line = lines.recv() => {
                let Some(line) = line else { break None };
                if write.write_all(format!("{line}\n").as_bytes()).await.is_err() {
                    break Some(());
                }
            }
        }
    };
    reader.abort();
    ended
}
