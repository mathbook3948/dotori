//! One encrypted line between two PCs over TCP. The PC that dials knows the other's key. A PC
//! joining with an invite also proves it holds the invite's secret. Messages are JSON values,
//! cut into Noise frames.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use snow::HandshakeState;
use snow::TransportState;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::sync::Notify;
use tokio::sync::mpsc;
use tokio::time;

use crate::Identity;
use crate::KEY;
use crate::SECRET;

/// The Noise pattern between devices that already know each other.
pub const LINK: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
const JOIN: &str = "Noise_IKpsk1_25519_ChaChaPoly_BLAKE2s";
/// What both sides mix into every handshake, so a handshake meant for something else fails.
pub const PROLOGUE: &[u8] = b"dotori peers";
/// The version of what PCs say to each other. Two PCs link only when theirs is the same.
pub const PROTOCOL: u32 = 12;
const FRAME: usize = 65535;
const TAG: usize = 16;
const PIECE: usize = FRAME - TAG - 1;
const MESSAGE_LONGEST: usize = 64 * 1024 * 1024;
/// How many messages wait for one line before the line is hung up.
pub const QUEUE_COUNT: usize = 4096;
const QUEUE_BYTES: usize = 2 * MESSAGE_LONGEST;
const WAITING_FRAMES: usize = 16;
const PING_MESSAGE: &[u8] = br#"{"kind":"ping"}"#;
/// The longest a handshake may take from its first byte to its last.
pub const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);
const OPENING_WAIT: Duration = Duration::from_secs(3);
const PING: Duration = Duration::from_secs(15);
const SILENCE: Duration = Duration::from_secs(45);
const LAST: u8 = 1;
const MORE: u8 = 0;

/// How a line starts: between PCs that already know each other, or with an invite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Link,
    Join(Secret<[u8; SECRET]>),
}

/// What each PC says about itself when a line opens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub device: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// The device is a chat window, such as a phone, not a PC. It talks to the PC it dials as one
    /// of that PC's windows and takes no part in what the PCs share among themselves.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub window: bool,
}

/// Whether the key that opened a line may.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Admit {
    Yes,
    /// It may not, and is told nothing.
    No,
    /// The owner took the device with this key away, which it is told.
    Removed,
}

#[derive(Serialize)]
struct Said<'a> {
    protocol: u32,
    #[serde(flatten)]
    hello: &'a Hello,
}

#[derive(Deserialize)]
struct NamedProtocol {
    protocol: Option<u32>,
    #[serde(default)]
    removed: bool,
}

#[derive(Serialize)]
struct TakenAway {
    protocol: u32,
    removed: bool,
}

/// Why a line did not open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The other PC, with the key `public_key`, speaks protocol `theirs`, another than [`PROTOCOL`], as
    /// a PC with another version of dotori does.
    OtherVersion {
        public_key: [u8; KEY],
        theirs: Option<u32>,
    },
    /// The owner took this device away, as the PC that was dialed proved with its key.
    Removed,
    /// Anything else, said in words.
    Failed(String),
}

impl From<String> for Refused {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

impl From<&str> for Refused {
    fn from(error: &str) -> Self {
        Self::Failed(error.to_owned())
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Removed => formatter.write_str("the owner took this device away"),
            Self::OtherVersion {
                theirs: Some(theirs),
                ..
            } => write!(
                formatter,
                "the other PC runs another version of dotori (protocol {theirs}, here {PROTOCOL})"
            ),
            Self::OtherVersion { theirs: None, .. } => write!(
                formatter,
                "the other PC runs another version of dotori (no protocol, here {PROTOCOL})"
            ),
            Self::Failed(error) => formatter.write_str(error),
        }
    }
}

/// An open line, before it starts carrying messages.
#[derive(Debug)]
pub struct Line {
    read: OwnedReadHalf,
    write: OwnedWriteHalf,
    transport: Box<TransportState>,
    pub public_key: [u8; KEY],
    pub hello: Hello,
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
    stream: TcpStream,
    identity: &Identity,
    key: &[u8; KEY],
    start: Start,
    hello: &Hello,
) -> Result<Line, Refused> {
    time::timeout(
        HANDSHAKE_WAIT,
        dial_now(stream, identity, key, start, hello),
    )
    .await
    .map_err(|_| Refused::from("the other PC did not answer in time"))?
}

async fn dial_now(
    stream: TcpStream,
    identity: &Identity,
    key: &[u8; KEY],
    start: Start,
    hello: &Hello,
) -> Result<Line, Refused> {
    let _ = stream.set_nodelay(true);
    let (mut read, mut write) = stream.into_split();
    let psk = start_psk(start);
    let mut handshake = builder(start, identity, psk.as_ref())?
        .remote_public_key(key)
        .map_err(noise)?
        .build_initiator()
        .map_err(noise)?;
    write
        .write_all(&[match start {
            Start::Link => b'L',
            Start::Join(_) => b'J',
        }])
        .await
        .map_err(io)?;
    send_handshake(&mut handshake, &mut write, &said(hello)?).await?;
    let heard = read_handshake(&mut handshake, &mut read).await?;
    let mut line = finish(read, write, handshake, &heard)?;
    line.confirm().await?;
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
    stream: TcpStream,
    identity: &Identity,
    admit: impl FnOnce(&[u8; KEY], &Start) -> Admit,
    invite: impl FnOnce() -> Option<Secret<[u8; SECRET]>>,
    hello: &Hello,
) -> Result<(Line, Start), Refused> {
    time::timeout(
        HANDSHAKE_WAIT,
        answer_now(stream, identity, admit, invite, hello),
    )
    .await
    .map_err(|_| Refused::from("the other PC did not finish in time"))?
}

async fn answer_now(
    stream: TcpStream,
    identity: &Identity,
    admit: impl FnOnce(&[u8; KEY], &Start) -> Admit,
    invite: impl FnOnce() -> Option<Secret<[u8; SECRET]>>,
    hello: &Hello,
) -> Result<(Line, Start), Refused> {
    let _ = stream.set_nodelay(true);
    let (mut read, mut write) = stream.into_split();
    let (start, mut handshake, heard) = time::timeout(OPENING_WAIT, async {
        let mut kind = [0u8];
        read.read_exact(&mut kind).await.map_err(io)?;
        let start = match kind[0] {
            b'L' => Start::Link,
            b'J' => Start::Join(invite().ok_or("no invite is open")?),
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
    let mut line = finish(read, write, handshake, &heard)?;
    line.confirmed().await?;
    Ok((line, start))
}

fn start_psk(start: Start) -> Option<[u8; 32]> {
    match start {
        Start::Link => None,
        Start::Join(secret) => {
            let mut psk = [0u8; 32];
            psk[..SECRET].copy_from_slice(secret.expose());
            Some(psk)
        }
    }
}

fn builder<'a>(
    start: Start,
    identity: &'a Identity,
    psk: Option<&'a [u8; 32]>,
) -> Result<snow::Builder<'a>, String> {
    let pattern = match start {
        Start::Link => LINK,
        Start::Join(_) => JOIN,
    };
    let mut builder = snow::Builder::new(pattern.parse().map_err(noise)?)
        .prologue(PROLOGUE)
        .map_err(noise)?
        .local_private_key(identity.private_key())
        .map_err(noise)?;
    if let Some(psk) = psk {
        builder = builder.psk(1, psk).map_err(noise)?;
    }
    Ok(builder)
}

fn remote(handshake: &HandshakeState) -> Result<[u8; KEY], String> {
    handshake
        .get_remote_static()
        .and_then(|key| <[u8; KEY]>::try_from(key).ok())
        .ok_or_else(|| String::from("the other PC gave no key"))
}

fn said(hello: &Hello) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&Said {
        protocol: PROTOCOL,
        hello,
    })
    .map_err(|error| error.to_string())
}

fn taken_away() -> Result<Vec<u8>, String> {
    serde_json::to_vec(&TakenAway {
        protocol: PROTOCOL,
        removed: true,
    })
    .map_err(|error| error.to_string())
}

fn heard_hello(key: [u8; KEY], heard: &[u8]) -> Result<Hello, Refused> {
    let NamedProtocol { protocol, removed } =
        serde_json::from_slice(heard).map_err(|_| "the other PC sent no hello")?;
    if removed {
        return Err(Refused::Removed);
    }
    if protocol != Some(PROTOCOL) {
        return Err(Refused::OtherVersion {
            public_key: key,
            theirs: protocol,
        });
    }
    Ok(serde_json::from_slice(heard).map_err(|_| "the other PC sent no hello")?)
}

fn finish(
    read: OwnedReadHalf,
    write: OwnedWriteHalf,
    handshake: HandshakeState,
    heard: &[u8],
) -> Result<Line, Refused> {
    let key = remote(&handshake)?;
    let hello = heard_hello(key, heard)?;
    Ok(Line {
        read,
        write,
        transport: Box::new(handshake.into_transport_mode().map_err(noise)?),
        public_key: key,
        hello,
    })
}

async fn send_handshake(
    handshake: &mut HandshakeState,
    write: &mut OwnedWriteHalf,
    payload: &[u8],
) -> Result<(), String> {
    let mut frame = vec![0u8; FRAME];
    let length = handshake
        .write_message(payload, &mut frame)
        .map_err(noise)?;
    write_frame(write, &frame[..length]).await
}

async fn read_handshake(
    handshake: &mut HandshakeState,
    read: &mut OwnedReadHalf,
) -> Result<Vec<u8>, String> {
    let frame = read_frame(read).await?;
    let mut payload = vec![0u8; FRAME];
    let length = handshake
        .read_message(&frame, &mut payload)
        .map_err(|_| String::from("the other PC failed the handshake"))?;
    payload.truncate(length);
    Ok(payload)
}

async fn write_frame(write: &mut OwnedWriteHalf, frame: &[u8]) -> Result<(), String> {
    let length = u16::try_from(frame.len()).map_err(|_| "a frame too long")?;
    let mut framed = Vec::with_capacity(length.to_be_bytes().len() + frame.len());
    framed.extend_from_slice(&length.to_be_bytes());
    framed.extend_from_slice(frame);
    write.write_all(&framed).await.map_err(io)
}

async fn read_frame(read: &mut OwnedReadHalf) -> Result<Vec<u8>, String> {
    let mut length = [0u8; 2];
    read.read_exact(&mut length).await.map_err(io)?;
    let mut frame = vec![0u8; usize::from(u16::from_be_bytes(length))];
    read.read_exact(&mut frame).await.map_err(io)?;
    Ok(frame)
}

impl Line {
    async fn confirm(&mut self) -> Result<(), String> {
        let mut frame = vec![0u8; FRAME];
        let length = self
            .transport
            .write_message(&[], &mut frame)
            .map_err(noise)?;
        write_frame(&mut self.write, &frame[..length]).await
    }

    async fn hung_up(&mut self) {
        while read_frame(&mut self.read).await.is_ok() {}
    }

    async fn confirmed(&mut self) -> Result<(), String> {
        let frame = read_frame(&mut self.read).await?;
        let mut plain = vec![0u8; FRAME];
        match self.transport.read_message(&frame, &mut plain) {
            Ok(0) => Ok(()),
            _ => Err(String::from("the other PC failed the handshake")),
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
            mut transport,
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
                time::timeout(SILENCE, write_frame(&mut write, &frame))
                    .await
                    .map_err(|_| String::from("the other PC stopped taking what was sent"))??;
            }
            Ok(())
        }));
        let mut ping = time::interval(PING);
        let mut last_heard = time::Instant::now();
        let mut pieces = Vec::new();
        let mut plain = vec![0u8; FRAME];
        let mut sealed = vec![0u8; FRAME];
        let mut sending: Option<Sending> = None;
        let mut said_all = false;
        let ended = loop {
            tokio::select! {
                frame = frames.recv() => {
                    let Some(frame) = frame else { break Ok(()) };
                    last_heard = time::Instant::now();
                    let Ok(length) = transport.read_message(&frame, &mut plain) else {
                        break Err(String::from("a frame that does not decrypt"));
                    };
                    let Some((flag, piece)) = plain[..length].split_first() else {
                        break Err(String::from("an empty frame"));
                    };
                    if pieces.len() + piece.len() > MESSAGE_LONGEST {
                        break Err(String::from("a message too long"));
                    }
                    pieces.extend_from_slice(piece);
                    if *flag == LAST {
                        let message = std::mem::take(&mut pieces);
                        let Ok(message) = serde_json::from_slice::<Value>(&message) else {
                            break Err(String::from("a message that is not JSON"));
                        };
                        if message.get("kind").and_then(Value::as_str) != Some("ping")
                            && heard.send(message).is_err()
                        {
                            break Ok(());
                        }
                    }
                }
                room = written.reserve(), if sending.is_some() => {
                    let Ok(room) = room else { break writer.ended().await };
                    let Some(going) = sending.as_mut() else { continue };
                    let piece = going.next_piece();
                    let length = match transport.write_message(&piece, &mut sealed) {
                        Ok(length) => length,
                        Err(error) => break Err(noise(error)),
                    };
                    room.send(sealed[..length].to_vec());
                    if going.done() {
                        if going.counted {
                            queue.bytes.fetch_sub(going.message.len(), Ordering::SeqCst);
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
                    sending = Some(Sending { message: out, at: 0, counted: true });
                }
                _ = ping.tick() => {
                    if last_heard.elapsed() > SILENCE {
                        break Err(String::from("the other PC went quiet"));
                    }
                    if sending.is_none() {
                        sending = Some(Sending {
                            message: Arc::from(PING_MESSAGE),
                            at: 0,
                            counted: false,
                        });
                    }
                }
            }
        };
        drop(reader);
        drop(written);
        if let Some(going) = sending.filter(|going| going.counted) {
            queue.bytes.fetch_sub(going.message.len(), Ordering::SeqCst);
        }
        if said_all {
            return writer.ended().await;
        }
        ended
    }
}

struct Sending {
    message: Arc<[u8]>,
    at: usize,
    counted: bool,
}

impl Sending {
    fn next_piece(&mut self) -> Vec<u8> {
        let end = self.message.len().min(self.at + PIECE);
        let mut piece = Vec::with_capacity(end - self.at + 1);
        piece.push(if end == self.message.len() {
            LAST
        } else {
            MORE
        });
        piece.extend_from_slice(&self.message[self.at..end]);
        self.at = end;
        piece
    }

    fn done(&self) -> bool {
        self.at == self.message.len()
    }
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

fn noise(error: impl std::fmt::Display) -> String {
    format!("encryption failed: {error}")
}

fn io(error: std::io::Error) -> String {
    format!("the line broke: {error}")
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
