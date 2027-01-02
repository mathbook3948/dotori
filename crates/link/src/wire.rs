//! One encrypted line between two PCs over TCP. The PC that dials knows the other's key. A PC
//! joining with an invite also proves it holds the invite's secret. Messages are JSON values,
//! cut into Noise frames.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_secret::Secret;
use serde::Serialize;
use serde_json::Value;
use snow::HandshakeState;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::Notify;
use tokio::sync::mpsc;
use tokio::time;

use crate::Identity;
use crate::KEY;
use crate::SECRET;
use crate::hex;
use crate::talk::Dialing;
use crate::talk::JOINS;
use crate::talk::LINKS;
use crate::talk::MESSAGE_LONGEST;
use crate::talk::PING_MESSAGE;
use crate::talk::Pieces;
use crate::talk::Talk;
use crate::talk::builder;
use crate::talk::heard_handshake;
use crate::talk::noise;
use crate::talk::remote;
use crate::talk::said;
use crate::talk::start_psk;
use crate::talk::taken_away;
use crate::talk::write_handshake;

pub use crate::talk::Admit;
pub use crate::talk::Generation;
pub use crate::talk::Hello;
pub use crate::talk::LINK;
pub use crate::talk::PROLOGUE;
pub use crate::talk::PROTOCOL;
pub use crate::talk::Refused;
pub use crate::talk::Start;

/// How many messages wait for one line before the line is hung up.
pub const QUEUE_COUNT: usize = 4096;
const QUEUE_BYTES: usize = 2 * MESSAGE_LONGEST;
const WAITING_FRAMES: usize = 16;
/// The longest a handshake may take from its first byte to its last.
pub const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);
const OPENING_WAIT: Duration = Duration::from_secs(3);
const PING: Duration = Duration::from_secs(15);
const SILENCE: Duration = Duration::from_secs(45);

type Reading = Box<dyn AsyncRead + Send + Sync + Unpin>;
type Writing = Box<dyn AsyncWrite + Send + Sync + Unpin>;

/// What carries a line's bytes both ways: a TCP socket, or anything else through [`Ends::over`],
/// such as a WebSocket a page in a browser opened.
pub struct Ends {
    read: Reading,
    write: Writing,
}

impl Ends {
    pub fn over(stream: impl AsyncRead + AsyncWrite + Send + Sync + 'static) -> Self {
        let (read, write) = tokio::io::split(stream);
        Self {
            read: Box::new(read),
            write: Box::new(write),
        }
    }
}

impl From<TcpStream> for Ends {
    fn from(stream: TcpStream) -> Self {
        let _ = stream.set_nodelay(true);
        let (read, write) = stream.into_split();
        Self {
            read: Box::new(read),
            write: Box::new(write),
        }
    }
}

impl std::fmt::Debug for Ends {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Ends").finish_non_exhaustive()
    }
}

/// An open line, before it starts carrying messages.
pub struct Line {
    read: Reading,
    write: Writing,
    talk: Talk,
    pub public_key: [u8; KEY],
    pub hello: Hello,
}

impl std::fmt::Debug for Line {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Line")
            .field("public_key", &hex(&self.public_key))
            .field("hello", &self.hello)
            .finish_non_exhaustive()
    }
}

/// Where messages wait to go out on a line. It holds at most `QUEUE_COUNT` messages and
/// `QUEUE_BYTES` bytes, the one being written included.
#[derive(Clone, Debug)]
pub struct Outbox {
    send: mpsc::Sender<Arc<[u8]>>,
    queue: Arc<Queue>,
}

/// The end of an `Outbox` that a line carries from.
#[derive(Debug)]
pub struct Outgoing {
    sent: mpsc::Receiver<Arc<[u8]>>,
    queue: Arc<Queue>,
}

#[derive(Debug, Default)]
struct Queue {
    bytes: AtomicUsize,
    hung_up: AtomicBool,
    hang_up: Notify,
}

/// A new outbox, and the end to give `Line::carry`.
pub fn outbox() -> (Outbox, Outgoing) {
    let (send, sent) = mpsc::channel(QUEUE_COUNT);
    let queue = Arc::new(Queue::default());
    (
        Outbox {
            send,
            queue: Arc::clone(&queue),
        },
        Outgoing { sent, queue },
    )
}

/// `message` as it goes on a line, made once for as many outboxes as it goes to.
pub fn encode(message: &impl Serialize) -> Result<Arc<[u8]>, String> {
    let bytes = serde_json::to_vec(message).map_err(|error| error.to_string())?;
    if bytes.len() > MESSAGE_LONGEST {
        return Err(String::from("a message too long to send"));
    }
    Ok(bytes.into())
}

impl Outbox {
    /// Queues `message` without waiting. Says false when the line has ended or the message does
    /// not fit, and a message that does not fit hangs the line up.
    pub fn put(&self, message: Arc<[u8]>) -> bool {
        if self.queue.hung_up.load(Ordering::SeqCst) {
            return false;
        }
        let length = message.len();
        let before = self.queue.bytes.fetch_add(length, Ordering::SeqCst);
        if before.saturating_add(length) <= QUEUE_BYTES && self.send.try_send(message).is_ok() {
            return true;
        }
        self.queue.bytes.fetch_sub(length, Ordering::SeqCst);
        self.hang_up();
        false
    }

    /// Queues `message` without waiting only while what is queued and the message come to at most
    /// `room` bytes, and says whether it was queued. A message left out keeps the line up, so it
    /// suits messages a newer one makes worthless, such as a picture of a screen.
    pub fn offer(&self, message: Arc<[u8]>, room: usize) -> bool {
        if self.queue.hung_up.load(Ordering::SeqCst) {
            return false;
        }
        let length = message.len();
        let before = self.queue.bytes.fetch_add(length, Ordering::SeqCst);
        if before.saturating_add(length) <= room.min(QUEUE_BYTES)
            && self.send.try_send(message).is_ok()
        {
            return true;
        }
        self.queue.bytes.fetch_sub(length, Ordering::SeqCst);
        false
    }

    /// Ends the line this outbox feeds at once, dropping what is still queued.
    pub fn hang_up(&self) {
        self.queue.hung_up.store(true, Ordering::SeqCst);
        self.queue.hang_up.notify_one();
    }
}

struct Aborted(tokio::task::JoinHandle<()>);

impl Drop for Aborted {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Opens a line to the PC with `key` on `stream`. A join returns once the other PC hung up, which
/// it does after it approved this one.
pub async fn dial(
    stream: impl Into<Ends>,
    identity: &Identity,
    key: &[u8; KEY],
    start: Start,
    hello: &Hello,
) -> Result<Line, Refused> {
    time::timeout(
        HANDSHAKE_WAIT,
        dial_now(stream.into(), identity, key, start, hello),
    )
    .await
    .map_err(|_| Refused::from("the other PC did not answer in time"))?
}

async fn dial_now(
    ends: Ends,
    identity: &Identity,
    key: &[u8; KEY],
    start: Start,
    hello: &Hello,
) -> Result<Line, Refused> {
    let Ends {
        mut read,
        mut write,
    } = ends;
    let (dialing, opening) = Dialing::start(identity, key, start, hello)?;
    write.write_all(&opening).await.map_err(io)?;
    let (talk, confirming) = dialing.answered(&read_frame(&mut read).await?)?;
    write.write_all(&confirming).await.map_err(io)?;
    let mut line = Line::over(read, write, talk);
    if let Start::Join(_) = start {
        line.hung_up().await;
    }
    Ok(line)
}

/// Answers a line another PC opened on `stream`. `admit` says whether the key that opened it
/// may, once its first message proved the key, and the invite secret when it joins with one.
/// `invite` gives the secret of the invite this PC handed out, if one is good now. The line counts
/// only once the other PC answered this PC's reply, which a recording of an earlier opening
/// cannot do.
pub async fn answer(
    stream: impl Into<Ends>,
    identity: &Identity,
    admit: impl FnOnce(&[u8; KEY], &Start) -> Admit,
    invite: impl FnOnce() -> Option<Secret<[u8; SECRET]>>,
    hello: &Hello,
) -> Result<(Line, Start), Refused> {
    time::timeout(
        HANDSHAKE_WAIT,
        answer_now(stream.into(), identity, admit, invite, hello),
    )
    .await
    .map_err(|_| Refused::from("the other PC did not finish in time"))?
}

async fn answer_now(
    ends: Ends,
    identity: &Identity,
    admit: impl FnOnce(&[u8; KEY], &Start) -> Admit,
    invite: impl FnOnce() -> Option<Secret<[u8; SECRET]>>,
    hello: &Hello,
) -> Result<(Line, Start), Refused> {
    let Ends {
        mut read,
        mut write,
    } = ends;
    let (start, mut handshake, heard) = time::timeout(OPENING_WAIT, async {
        let mut kind = [0u8];
        read.read_exact(&mut kind).await.map_err(io)?;
        let start = match kind[0] {
            LINKS => Start::Link,
            JOINS => Start::Join(invite().ok_or("no invite is open")?),
            _ => return Err(Refused::from("not a dotori PC")),
        };
        let psk = start_psk(start);
        let mut handshake = builder(start, identity, psk.as_ref())?
            .build_responder()
            .map_err(noise)?;
        let heard = read_handshake(&mut handshake, &mut read).await?;
        Ok::<_, Refused>((start, handshake, heard))
    })
    .await
    .map_err(|_| Refused::from("the other PC did not open in time"))??;
    let key = remote(&handshake)?;
    match admit(&key, &start) {
        Admit::Yes => {}
        Admit::No => return Err(Refused::from("a PC the owner has not approved")),
        Admit::Removed => {
            send_handshake(&mut handshake, &mut write, &taken_away()?).await?;
            return Err(Refused::from("a PC the owner took away"));
        }
    }
    send_handshake(&mut handshake, &mut write, &said(hello)?).await?;
    let mut line = Line::over(read, write, Talk::after(handshake, &heard)?);
    line.confirmed().await?;
    Ok((line, start))
}

/// Whether a connection whose first byte is `byte` opens a line, and not something else on the
/// same port, such as a request for a page.
pub fn opens_a_line(byte: u8) -> bool {
    matches!(byte, LINKS | JOINS)
}

async fn send_handshake(
    handshake: &mut HandshakeState,
    write: &mut Writing,
    payload: &[u8],
) -> Result<(), String> {
    let message = write_handshake(handshake, payload)?;
    write.write_all(&message).await.map_err(io)
}

async fn read_handshake(
    handshake: &mut HandshakeState,
    read: &mut Reading,
) -> Result<Vec<u8>, String> {
    heard_handshake(handshake, &read_frame(read).await?)
}

async fn read_frame(read: &mut Reading) -> Result<Vec<u8>, String> {
    let mut length = [0u8; 2];
    read.read_exact(&mut length).await.map_err(io)?;
    let mut frame = vec![0u8; usize::from(u16::from_be_bytes(length))];
    read.read_exact(&mut frame).await.map_err(io)?;
    Ok(frame)
}

impl Line {
    fn over(read: Reading, write: Writing, talk: Talk) -> Self {
        Self {
            read,
            write,
            public_key: talk.public_key,
            hello: talk.hello.clone(),
            talk,
        }
    }

    async fn hung_up(&mut self) {
        while read_frame(&mut self.read).await.is_ok() {}
    }

    async fn confirmed(&mut self) -> Result<(), String> {
        let frame = read_frame(&mut self.read).await?;
        if self.talk.is_confirmed_by(&frame) {
            Ok(())
        } else {
            Err(String::from("the other PC failed the handshake"))
        }
    }

    /// Carries messages until either side stops: what comes out of `outgoing` goes to the other
    /// PC, and what the other PC sends goes into `heard`, each while the other goes on. A quiet
    /// line is pinged, and a line silent for too long, or one that takes no frame for as long, is
    /// closed. A line whose outbox overflowed closes at once, even mid-message.
    pub async fn carry(
        self,
        outgoing: Outgoing,
        heard: mpsc::UnboundedSender<Value>,
    ) -> Result<(), String> {
        let Outgoing { mut sent, queue } = outgoing;
        tokio::select! {
            ended = self.carry_until_stopped(&mut sent, &queue, heard) => ended,
            () = queue.hang_up.notified() => Err(String::from("the other PC fell too far behind")),
        }
    }

    async fn carry_until_stopped(
        self,
        sent: &mut mpsc::Receiver<Arc<[u8]>>,
        queue: &Queue,
        heard: mpsc::UnboundedSender<Value>,
    ) -> Result<(), String> {
        let Self {
            mut read,
            mut write,
            mut talk,
            ..
        } = self;
        let (frames_tx, mut frames) = mpsc::channel::<Vec<u8>>(WAITING_FRAMES);
        let reader = Aborted(tokio::spawn(async move {
            while let Ok(frame) = read_frame(&mut read).await {
                if frames_tx.send(frame).await.is_err() {
                    return;
                }
            }
        }));
        let (written, mut to_write) = mpsc::channel::<Vec<u8>>(WAITING_FRAMES);
        let mut writer = Writer(tokio::spawn(async move {
            while let Some(frame) = to_write.recv().await {
                time::timeout(SILENCE, write.write_all(&frame))
                    .await
                    .map_err(|_| String::from("the other PC stopped taking what was sent"))?
                    .map_err(io)?;
            }
            Ok(())
        }));
        let mut ping = time::interval(PING);
        let mut last_heard = time::Instant::now();
        let mut sending: Option<Sending> = None;
        let mut said_all = false;
        let ended = loop {
            tokio::select! {
                frame = frames.recv() => {
                    let Some(frame) = frame else { break Ok(()) };
                    last_heard = time::Instant::now();
                    match talk.hear(&frame) {
                        Ok(Some(message)) => {
                            if heard.send(message).is_err() {
                                break Ok(());
                            }
                        }
                        Ok(None) => {}
                        Err(error) => break Err(error),
                    }
                }
                room = written.reserve(), if sending.is_some() => {
                    let Ok(room) = room else { break writer.ended().await };
                    let Some(going) = sending.as_mut() else { continue };
                    match talk.say(&mut going.pieces) {
                        Ok(frame) => room.send(frame),
                        Err(error) => break Err(error),
                    }
                    if going.pieces.done() {
                        if going.counted {
                            queue.bytes.fetch_sub(going.pieces.message.len(), Ordering::SeqCst);
                        }
                        sending = None;
                    }
                }
                out = sent.recv(), if sending.is_none() => {
                    let Some(out) = out else {
                        said_all = true;
                        break Ok(());
                    };
                    if out.is_empty() {
                        break Err(String::from("an empty message"));
                    }
                    sending = Some(Sending { pieces: Pieces::of(out), counted: true });
                }
                _ = ping.tick() => {
                    if last_heard.elapsed() > SILENCE {
                        break Err(String::from("the other PC went quiet"));
                    }
                    if sending.is_none() {
                        sending = Some(Sending {
                            pieces: Pieces::of(Arc::from(PING_MESSAGE)),
                            counted: false,
                        });
                    }
                }
            }
        };
        drop(reader);
        drop(written);
        if let Some(going) = sending.filter(|going| going.counted) {
            queue
                .bytes
                .fetch_sub(going.pieces.message.len(), Ordering::SeqCst);
        }
        if said_all {
            return writer.ended().await;
        }
        ended
    }
}

struct Sending {
    pieces: Pieces<Arc<[u8]>>,
    counted: bool,
}

struct Writer(tokio::task::JoinHandle<Result<(), String>>);

impl Writer {
    async fn ended(&mut self) -> Result<(), String> {
        (&mut self.0)
            .await
            .unwrap_or_else(|_| Err(String::from("the line stopped while it sent")))
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn io(error: std::io::Error) -> String {
    format!("the line broke: {error}")
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
