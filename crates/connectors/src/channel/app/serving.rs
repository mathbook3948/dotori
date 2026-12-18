//! One window's connection: checking its greeting, catching it up on the conversation, then
//! passing messages both ways until it or dotori goes.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;

use dotori_core::channel::Inbox;
use dotori_core::message::Attachment;
use dotori_core::message::Content;
use dotori_secret::Secret;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::time;

use crate::attachment;
use crate::quote::QuoteForm;

use super::Decision;
use super::Hub;
use super::Published;
use super::messages::FromWindow;
use super::messages::Hello;
use super::messages::Split;
use super::messages::ToWindow;
use super::messages::Welcome;
use super::owner_line;

const MAX_LINE: u64 = 256 * 1024;
const HELLO_WAIT: Duration = Duration::from_secs(5);

pub(super) struct Gate {
    pub(super) token: Secret<String>,
    pub(super) build: String,
    pub(super) still: Duration,
}

pub(super) async fn serve(stream: TcpStream, gate: Gate, hub: Arc<Hub>, inbox: Arc<dyn Inbox>) {
    let (read, mut write) = stream.into_split();
    let mut reader = BufReader::new(read);
    let mut line = Vec::new();
    let mut quitting = hub.quitting.subscribe();
    let greeted = tokio::select! {
        biased;
        () = quits(&mut quitting) => {
            say_quitting(&mut write).await;
            return;
        }
        greeted = time::timeout(HELLO_WAIT, next_line(&mut reader, &mut line)) => greeted,
    };
    let hello = match greeted {
        Ok(Ok(true)) => serde_json::from_slice::<Hello>(&line).ok(),
        _ => None,
    };
    let Some(hello) = hello.filter(|hello| hello.token == gate.token) else {
        return;
    };
    if let Some(theirs) = hello.build {
        let Ok(welcome) = serde_json::to_string(&Welcome {
            build: gate.build.clone(),
        }) else {
            return;
        };
        if send(&mut write, &welcome).await.is_err() {
            return;
        }
        if theirs != gate.build {
            if !hub.turned_away.swap(true, Ordering::Relaxed) {
                eprintln!(
                    "dotori: a window from another build of dotori connected, so it is turned \
                     away; quit dotori and start it again"
                );
            }
            return;
        }
    }
    if hello.quit {
        hub.quit_asked.send_replace(true);
        quits(&mut quitting).await;
        say_quitting(&mut write).await;
        return;
    }
    let mut still = time::interval_at(time::Instant::now() + gate.still, gate.still);
    still.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    let mut browser = hub.browser.subscribe();
    let mut working = hub.working.subscribe();
    let mut again = hub.again.subscribe();
    again.mark_unchanged();
    let joining = Arc::clone(&hub);
    let sending = async move {
        let mut live = catch_up(&joining, &mut write, &mut browser, &mut working).await?;
        loop {
            tokio::select! {
                biased;
                () = quits(&mut quitting) => {
                    say_quitting(&mut write).await;
                    return Ok(());
                }
                changed = again.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    if let Ok(line) = serde_json::to_string(&ToWindow::Again) {
                        send(&mut write, &line).await?;
                    }
                    live = catch_up(&joining, &mut write, &mut browser, &mut working).await?;
                }
                published = live.recv() => match published {
                    Ok(published) => send(&mut write, &published.line).await?,
                    Err(RecvError::Lagged(_) | RecvError::Closed) => {
                        return Ok::<(), io::Error>(());
                    }
                },
                changed = browser.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let now = browser.borrow_and_update().clone();
                    if let Some(line) = now {
                        send(&mut write, &line).await?;
                    }
                }
                changed = working.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    let busy = *working.borrow_and_update();
                    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
                        send(&mut write, &line).await?;
                    }
                }
                _ = still.tick() => {
                    let busy = *working.borrow_and_update();
                    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
                        send(&mut write, &line).await?;
                    }
                }
            }
        }
    };
    let receiving = async {
        while let Ok(true) = next_line(&mut reader, &mut line).await {
            let (text, files, quote) = match serde_json::from_slice::<FromWindow>(&line) {
                Ok(FromWindow::Say { text, files, quote }) => (text, files, quote),
                Ok(FromWindow::Decide { id, ok, app_wide }) => {
                    hub.decide(Decision { id, ok, app_wide });
                    continue;
                }
                Ok(FromWindow::ForgetFact { id }) => {
                    hub.forget(id);
                    continue;
                }
                Ok(FromWindow::SplitFact { id }) => {
                    hub.split(Split::Fact(id));
                    continue;
                }
                Ok(FromWindow::SplitAlias { id }) => {
                    hub.split(Split::Alias(id));
                    continue;
                }
                Ok(FromWindow::LeaveGroup { entity, group }) => {
                    hub.split(Split::Group { entity, group });
                    continue;
                }
                Ok(FromWindow::SplitGroupName { id }) => {
                    hub.split(Split::GroupName(id));
                    continue;
                }
                Ok(FromWindow::Retry) => {
                    hub.retry();
                    continue;
                }
                Ok(FromWindow::Fill { id, values }) => {
                    hub.fill((id, values));
                    continue;
                }
                Err(_) => continue,
            };
            let Ok(content) = Content::with_attachments(text, described(files).await) else {
                continue;
            };
            let content = content.quoting(quote.map(QuoteForm::into_quote));
            hub.publish(&owner_line(&content));
            if inbox
                .push(hub.incoming(content, Some(SystemTime::now())))
                .await
                .is_err()
            {
                return;
            }
        }
    };
    tokio::select! {
        _ = sending => {}
        () = receiving => {}
    }
}

pub(super) async fn quits(quitting: &mut watch::Receiver<bool>) {
    let _ = quitting.wait_for(|quitting| *quitting).await;
}

async fn say_quitting(write: &mut OwnedWriteHalf) {
    if let Ok(line) = serde_json::to_string(&ToWindow::Quitting) {
        let _ = send(write, &line).await;
    }
}

async fn catch_up(
    hub: &Hub,
    write: &mut OwnedWriteHalf,
    browser: &mut watch::Receiver<Option<String>>,
    working: &mut watch::Receiver<bool>,
) -> io::Result<broadcast::Receiver<Published>> {
    let (backlog, live) = hub.join();
    for line in backlog {
        send(write, &line).await?;
    }
    let now = browser.borrow_and_update().clone();
    if let Some(line) = now {
        send(write, &line).await?;
    }
    let busy = *working.borrow_and_update();
    if let Ok(line) = serde_json::to_string(&ToWindow::Working { busy }) {
        send(write, &line).await?;
    }
    if let Ok(line) = serde_json::to_string(&ToWindow::Live) {
        send(write, &line).await?;
    }
    Ok(live)
}

async fn described(files: Vec<String>) -> Vec<Attachment> {
    if files.is_empty() {
        return Vec::new();
    }
    tokio::task::spawn_blocking(move || {
        files
            .iter()
            .filter_map(|path| attachment::describe(Path::new(path)).ok())
            .collect()
    })
    .await
    .unwrap_or_default()
}

pub(super) async fn next_line(
    reader: &mut BufReader<OwnedReadHalf>,
    line: &mut Vec<u8>,
) -> io::Result<bool> {
    line.clear();
    let read = (&mut *reader)
        .take(MAX_LINE + 1)
        .read_until(b'\n', line)
        .await?;
    if read == 0 {
        return Ok(false);
    }
    if line.len() as u64 > MAX_LINE {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
    }
    Ok(true)
}

pub(super) async fn send(
    write: &mut tokio::net::tcp::OwnedWriteHalf,
    line: &str,
) -> io::Result<()> {
    write.write_all(line.as_bytes()).await?;
    write.write_all(b"\n").await
}
