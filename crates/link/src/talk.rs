//! What the two ends of a line say and how it is encrypted, apart from what carries the bytes, so
//! a PC speaks it over TCP and a browser over a WebSocket.

use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use snow::HandshakeState;
use snow::TransportState;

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
pub(crate) const FRAME: usize = 65535;
const TAG: usize = 16;
const PIECE: usize = FRAME - TAG - 1;
pub(crate) const MESSAGE_LONGEST: usize = 64 * 1024 * 1024;
pub(crate) const PING_MESSAGE: &[u8] = br#"{"kind":"ping"}"#;
const LAST: u8 = 1;
const MORE: u8 = 0;
const LENGTH: usize = 2;
/// The first byte of a line between PCs that know each other.
pub(crate) const LINKS: u8 = b'L';
/// The first byte of a line that joins with an invite.
pub(crate) const JOINS: u8 = b'J';

/// How a line starts: between PCs that already know each other, or with an invite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Link,
    Join(Secret<[u8; SECRET]>),
}

impl Start {
    pub(crate) fn kind(self) -> u8 {
        match self {
            Self::Link => LINKS,
            Self::Join(_) => JOINS,
        }
    }
}

/// Which data a PC holds. Every restore of a backup makes a new one, and PCs that hold different
/// ones exchange nothing: the PC of the earlier one starts over from the others. A later one
/// orders after an earlier one.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Generation {
    /// How many restores led to this data.
    pub count: u64,
    /// When the last of them was, in milliseconds since the Unix epoch.
    pub at_ms: i64,
    /// Tells apart two restores made at once on PCs that did not reach each other.
    pub id: String,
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
    /// The generation of the data the PC holds. A window holds none, and a dotori from before
    /// generations says nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<Generation>,
}

impl Hello {
    /// This device as it dials a PC to be one of its windows.
    pub(crate) fn as_window(&self) -> Self {
        Self {
            window: true,
            generation: None,
            ..self.clone()
        }
    }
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

#[cfg(not(target_arch = "wasm32"))]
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

fn framed(frame: &[u8]) -> Result<Vec<u8>, String> {
    let length = u16::try_from(frame.len()).map_err(|_| "a frame too long")?;
    let mut framed = Vec::with_capacity(LENGTH + frame.len());
    framed.extend_from_slice(&length.to_be_bytes());
    framed.extend_from_slice(frame);
    Ok(framed)
}

/// The frames in bytes that arrive cut anywhere, as a WebSocket's messages may be.
#[derive(Debug, Default)]
pub(crate) struct Frames {
    arrived: Vec<u8>,
    taken: usize,
}

impl Frames {
    pub(crate) fn add(&mut self, bytes: &[u8]) {
        self.arrived.drain(..self.taken);
        self.taken = 0;
        self.arrived.extend_from_slice(bytes);
    }

    /// The next frame that arrived whole, without its length.
    pub(crate) fn next(&mut self) -> Option<Vec<u8>> {
        let (length, rest) = self.arrived[self.taken..].split_first_chunk::<LENGTH>()?;
        let length = usize::from(u16::from_be_bytes(*length));
        let frame = rest.get(..length)?.to_vec();
        self.taken += LENGTH + length;
        Some(frame)
    }
}

/// The next handshake message as it goes out, with `payload` in it.
pub(crate) fn write_handshake(
    handshake: &mut HandshakeState,
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    let mut frame = vec![0u8; FRAME];
    let length = handshake
        .write_message(payload, &mut frame)
        .map_err(noise)?;
    framed(&frame[..length])
}

/// What the other end put in the handshake message `frame`.
pub(crate) fn heard_handshake(
    handshake: &mut HandshakeState,
    frame: &[u8],
) -> Result<Vec<u8>, String> {
    let mut payload = vec![0u8; FRAME];
    let length = handshake
        .read_message(frame, &mut payload)
        .map_err(|_| String::from("the other PC failed the handshake"))?;
    payload.truncate(length);
    Ok(payload)
}

/// The end that opens a line, between its first bytes and the answer.
#[derive(Debug)]
pub(crate) struct Dialing(Box<HandshakeState>);

impl Dialing {
    /// Opens a line to the PC with `key`, and gives the bytes that open it.
    pub(crate) fn start(
        identity: &Identity,
        key: &[u8; KEY],
        start: Start,
        hello: &Hello,
    ) -> Result<(Self, Vec<u8>), String> {
        let psk = start_psk(start);
        let mut handshake = builder(start, identity, psk.as_ref())?
            .remote_public_key(key)
            .map_err(noise)?
            .build_initiator()
            .map_err(noise)?;
        let mut opening = vec![start.kind()];
        opening.extend(write_handshake(&mut handshake, &said(hello)?)?);
        Ok((Self(Box::new(handshake)), opening))
    }

    /// Takes the other PC's answer, and gives the line and the bytes that confirm it.
    pub(crate) fn answered(mut self, frame: &[u8]) -> Result<(Talk, Vec<u8>), Refused> {
        let heard = heard_handshake(&mut self.0, frame)?;
        let mut talk = Talk::after(*self.0, &heard)?;
        let confirming = talk.confirm()?;
        Ok((talk, confirming))
    }
}

/// An open line's encryption, both ways, and what the other end said about itself.
#[derive(Debug)]
pub(crate) struct Talk {
    transport: Box<TransportState>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) public_key: [u8; KEY],
    pub(crate) hello: Hello,
    pieces: Vec<u8>,
    plain: Vec<u8>,
}

impl Talk {
    /// The line `handshake` opened, on which the other end said `heard` last.
    pub(crate) fn after(handshake: HandshakeState, heard: &[u8]) -> Result<Self, Refused> {
        let public_key = remote(&handshake)?;
        let hello = heard_hello(public_key, heard)?;
        Ok(Self {
            transport: Box::new(handshake.into_transport_mode().map_err(noise)?),
            #[cfg(not(target_arch = "wasm32"))]
            public_key,
            hello,
            pieces: Vec::new(),
            plain: vec![0u8; FRAME],
        })
    }

    fn confirm(&mut self) -> Result<Vec<u8>, String> {
        self.seal(&[])
    }

    /// Whether `frame` is the other end's confirmation, which a recording cannot make.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn is_confirmed_by(&mut self, frame: &[u8]) -> bool {
        matches!(self.transport.read_message(frame, &mut self.plain), Ok(0))
    }

    fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let mut frame = vec![0u8; plain.len() + TAG];
        let length = self
            .transport
            .write_message(plain, &mut frame)
            .map_err(noise)?;
        framed(&frame[..length])
    }

    /// The next piece of `message` as it goes out.
    pub(crate) fn say<M: AsRef<[u8]>>(
        &mut self,
        message: &mut Pieces<M>,
    ) -> Result<Vec<u8>, String> {
        self.seal(&message.next_piece())
    }

    /// Takes a frame of the other end, and gives the message it completes, if any. A ping is
    /// passed over.
    pub(crate) fn hear(&mut self, frame: &[u8]) -> Result<Option<Value>, String> {
        let length = self
            .transport
            .read_message(frame, &mut self.plain)
            .map_err(|_| "a frame that does not decrypt")?;
        let (flag, piece) = self.plain[..length].split_first().ok_or("an empty frame")?;
        if self.pieces.len() + piece.len() > MESSAGE_LONGEST {
            return Err(String::from("a message too long"));
        }
        self.pieces.extend_from_slice(piece);
        if *flag != LAST {
            return Ok(None);
        }
        let message = std::mem::take(&mut self.pieces);
        let message: Value =
            serde_json::from_slice(&message).map_err(|_| "a message that is not JSON")?;
        let is_ping = message.get("kind").and_then(Value::as_str) == Some("ping");
        Ok((!is_ping).then_some(message))
    }
}

/// A message on its way out, cut into the pieces each frame holds.
#[derive(Debug)]
pub(crate) struct Pieces<M> {
    pub(crate) message: M,
    at: usize,
}

impl<M: AsRef<[u8]>> Pieces<M> {
    pub(crate) fn of(message: M) -> Self {
        Self { message, at: 0 }
    }

    fn next_piece(&mut self) -> Vec<u8> {
        let message = self.message.as_ref();
        let end = message.len().min(self.at + PIECE);
        let mut piece = Vec::with_capacity(end - self.at + 1);
        piece.push(if end == message.len() { LAST } else { MORE });
        piece.extend_from_slice(&message[self.at..end]);
        self.at = end;
        piece
    }

    pub(crate) fn done(&self) -> bool {
        self.at == self.message.as_ref().len()
    }
}

pub(crate) fn start_psk(start: Start) -> Option<[u8; 32]> {
    match start {
        Start::Link => None,
        Start::Join(secret) => {
            let mut psk = [0u8; 32];
            psk[..SECRET].copy_from_slice(secret.expose());
            Some(psk)
        }
    }
}

pub(crate) fn builder<'a>(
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

pub(crate) fn remote(handshake: &HandshakeState) -> Result<[u8; KEY], String> {
    handshake
        .get_remote_static()
        .and_then(|key| <[u8; KEY]>::try_from(key).ok())
        .ok_or_else(|| String::from("the other PC gave no key"))
}

pub(crate) fn said(hello: &Hello) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&Said {
        protocol: PROTOCOL,
        hello,
    })
    .map_err(|error| error.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn taken_away() -> Result<Vec<u8>, String> {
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

pub(crate) fn noise(error: impl std::fmt::Display) -> String {
    format!("encryption failed: {error}")
}

#[cfg(test)]
#[path = "talk.test.rs"]
mod tests;
