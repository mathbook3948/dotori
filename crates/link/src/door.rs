//! The doors between dotori's processes on one PC: a port on 127.0.0.1 and a secret the process
//! that listens made. Every connection opens with the same exchange before anything else. Each
//! side sends a fresh random nonce, and each proves it knows the secret with a keyed hash over
//! both nonces, the door's name and its own side. The answering side proves itself first, so a
//! process that sits on a port a door once had learns nothing from the dialer but a nonce, and
//! neither side's proof can be replayed or turned around. A listener counts a connection as its
//! own only once the dialer proved itself; until then it waits on a small budget of its own.

use std::collections::VecDeque;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use blake2::Blake2b256;
use blake2::Blake2bMac;
use blake2::Digest;
use blake2::digest::KeyInit;
use blake2::digest::Mac;
use blake2::digest::consts::U32;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio::time;

const NONCE: usize = 32;
const PROOF: usize = 32;
const SECRET: usize = 32;
const PROVE_WAIT: Duration = Duration::from_secs(2);
const DIAL_WAIT: Duration = Duration::from_secs(5);
const UNPROVEN: usize = 8;
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);
const LABEL: &[u8] = b"dotori door";

/// Which door: each running process opens its own, and the name goes into every proof, so a proof
/// made for one door never opens another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Name {
    /// The daemon's door, which every window reaches it at.
    Daemon,
    /// The door of the process that holds the windows, which another launch asks for a window at.
    Windows,
    /// The browser's screen, which the daemon opens for the chat window and the room cards.
    Screen,
    /// This PC's own browser screen, which `dotori mcp` opens for the daemon.
    BrowserScreen,
    /// The daemon's channel for its `dotori mcp` child.
    DaemonChannel,
}

impl Name {
    /// The name as it is written down and hashed.
    pub fn code(self) -> &'static str {
        match self {
            Self::Daemon => "daemon",
            Self::Windows => "windows",
            Self::Screen => "screen",
            Self::BrowserScreen => "browser_screen",
            Self::DaemonChannel => "daemon_channel",
        }
    }
}

/// Where a running process is reached on this PC, and the secret both ends prove they know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub name: Name,
    pub port: u16,
    pub secret: Secret<String>,
}

/// A door's listener before it admits anyone.
#[derive(Debug)]
pub struct Doorway {
    name: Name,
    listener: std::net::TcpListener,
    secret: Secret<String>,
}

/// The connections whose dialer proved it knows the door's secret, in the order they did.
#[derive(Debug)]
pub struct Proven(mpsc::Receiver<TcpStream>);

#[derive(Clone, Copy)]
enum Side {
    Dialer,
    Answerer,
}

/// Opens the door `name` on a free port of 127.0.0.1 with a new secret. Nobody gets in until
/// [`Doorway::admit`].
pub fn open(name: Name) -> io::Result<(Door, Doorway)> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let mut bytes = [0u8; SECRET];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let secret = Secret::new(bytes.iter().map(|byte| format!("{byte:02x}")).collect());
    let door = Door {
        name,
        port: listener.local_addr()?.port(),
        secret: Secret::clone(&secret),
    };
    Ok((
        door,
        Doorway {
            name,
            listener,
            secret,
        },
    ))
}

impl Doorway {
    /// Starts admitting connections on the current runtime. At most a few unproven dialers wait
    /// at once, each for a short while and for a few bytes; a new dialer pushes out the one that
    /// waited longest, and a dialer that does not prove itself is hung up on. Silent connections
    /// thus never keep a dialer that proves itself out. It stops once the [`Proven`] is dropped.
    pub fn admit(self) -> io::Result<Proven> {
        let listener = TcpListener::from_std(self.listener)?;
        let (proven_tx, proven) = mpsc::channel(1);
        let (name, secret) = (self.name, Arc::new(self.secret));
        tokio::spawn(async move {
            let mut waiting: VecDeque<AbortHandle> = VecDeque::new();
            loop {
                let accepted = tokio::select! {
                    accepted = listener.accept() => accepted,
                    () = proven_tx.closed() => return,
                };
                let Ok((mut stream, _)) = accepted else {
                    time::sleep(ACCEPT_PAUSE).await;
                    continue;
                };
                let _ = stream.set_nodelay(true);
                waiting.retain(|task| !task.is_finished());
                if waiting.len() >= UNPROVEN
                    && let Some(longest) = waiting.pop_front()
                {
                    longest.abort();
                }
                let (proven_tx, secret) = (proven_tx.clone(), Arc::clone(&secret));
                let task = tokio::spawn(async move {
                    let proved = time::timeout(PROVE_WAIT, answer(&mut stream, name, &secret));
                    if matches!(proved.await, Ok(Ok(true))) {
                        tokio::spawn(async move {
                            let _ = proven_tx.send(stream).await;
                        });
                    }
                });
                waiting.push_back(task.abort_handle());
            }
        });
        Ok(Proven(proven))
    }
}

impl Proven {
    /// The next connection that proved itself, or `None` once the door no longer admits.
    pub async fn next(&mut self) -> Option<TcpStream> {
        self.0.recv().await
    }
}

impl Door {
    /// Connects to the door and proves both ends know its secret. A peer that cannot prove it is
    /// refused with [`io::ErrorKind::PermissionDenied`] before this side sends anything but a
    /// nonce.
    pub async fn dial(&self) -> io::Result<TcpStream> {
        time::timeout(DIAL_WAIT, self.prove())
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "the door did not answer"))?
    }

    async fn prove(&self) -> io::Result<TcpStream> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).await?;
        let _ = stream.set_nodelay(true);
        let dialer = nonce()?;
        stream.write_all(&dialer).await?;
        let mut heard = [0u8; NONCE + PROOF];
        stream.read_exact(&mut heard).await?;
        let (answerer, theirs) = heard.split_at(NONCE);
        let answerer: [u8; NONCE] = answerer.try_into().map_err(io::Error::other)?;
        let proved = proof(&self.secret, self.name, Side::Answerer, &dialer, &answerer)
            .verify_slice(theirs)
            .is_ok();
        if !proved {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the door's answer did not prove its secret",
            ));
        }
        let ours = proof(&self.secret, self.name, Side::Dialer, &dialer, &answerer).finalize();
        stream.write_all(&ours.into_bytes()).await?;
        Ok(stream)
    }
}

async fn answer(stream: &mut TcpStream, name: Name, secret: &Secret<String>) -> io::Result<bool> {
    let mut dialer = [0u8; NONCE];
    stream.read_exact(&mut dialer).await?;
    let answerer = nonce()?;
    let ours = proof(secret, name, Side::Answerer, &dialer, &answerer).finalize();
    let mut said = Vec::with_capacity(NONCE + PROOF);
    said.extend_from_slice(&answerer);
    said.extend_from_slice(&ours.into_bytes());
    stream.write_all(&said).await?;
    let mut theirs = [0u8; PROOF];
    stream.read_exact(&mut theirs).await?;
    Ok(proof(secret, name, Side::Dialer, &dialer, &answerer)
        .verify_slice(&theirs)
        .is_ok())
}

fn proof(
    secret: &Secret<String>,
    name: Name,
    side: Side,
    dialer: &[u8; NONCE],
    answerer: &[u8; NONCE],
) -> Blake2bMac<U32> {
    let key = Blake2b256::digest(secret.expose().as_bytes());
    let mut mac = <Blake2bMac<U32> as KeyInit>::new_from_slice(&key).expect("32 bytes are a key");
    let code = name.code().as_bytes();
    mac.update(LABEL);
    mac.update(&[u8::try_from(code.len()).unwrap_or(u8::MAX)]);
    mac.update(code);
    mac.update(match side {
        Side::Dialer => b"d",
        Side::Answerer => b"a",
    });
    mac.update(dialer);
    mac.update(answerer);
    mac
}

fn nonce() -> io::Result<[u8; NONCE]> {
    let mut bytes = [0u8; NONCE];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes)
}

/// The lines a door's peer sends, each at most `longest` bytes, so a peer cannot make this side
/// hold more than that.
#[derive(Debug)]
pub struct Lines<R> {
    reader: BufReader<R>,
    longest: u64,
}

impl<R: AsyncRead + Unpin> Lines<R> {
    pub fn new(read: R, longest: u64) -> Self {
        Self {
            reader: BufReader::new(read),
            longest,
        }
    }

    /// The next line without its end, `None` at the end of the stream, or an error for a line
    /// longer than allowed.
    pub async fn next(&mut self) -> io::Result<Option<String>> {
        let mut line = Vec::new();
        let read = (&mut self.reader)
            .take(self.longest + 1)
            .read_until(b'\n', &mut line)
            .await?;
        if read == 0 {
            return Ok(None);
        }
        if line.len() as u64 > self.longest {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        String::from_utf8(line)
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

#[cfg(test)]
#[path = "door.test.rs"]
mod tests;
