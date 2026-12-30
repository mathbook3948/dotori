//! How dotori talks across a link. Between the owner's devices everything is encrypted with
//! Noise, and each device has a lasting key. A chat window, on a PC or a phone, sends and hears
//! the same lines wherever it runs.

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
pub mod away;
#[cfg(not(target_arch = "wasm32"))]
pub mod door;
pub mod drawn;
pub mod failure;
pub mod form;
pub mod notice;
pub mod page;
pub mod quote;
pub mod room;
pub mod screen;
pub mod seal;
pub mod talk;
pub mod window;
#[cfg(not(target_arch = "wasm32"))]
pub mod wire;

use dotori_secret::Secret;

/// The length of a PC's public and private keys.
pub const KEY: usize = 32;
/// The length of an invite's secret.
pub const SECRET: usize = 16;
/// The port a PC listens on for the others unless its settings say otherwise.
pub const PORT: u16 = 47820;

/// A PC's lasting key pair. Its public half is how the other PCs know it.
#[derive(Clone, Debug)]
pub struct Identity {
    private_key: Secret<[u8; KEY]>,
    pub public: [u8; KEY],
}

impl Identity {
    /// The key pair [`Identity::written`] wrote, if `text` holds one.
    pub fn read(text: &str) -> Option<Self> {
        let (private, public) = text.trim().split_once(':')?;
        let read = |half: &str| unhex(half).and_then(|bytes| <[u8; KEY]>::try_from(bytes).ok());
        Some(Self {
            private_key: Secret::new(read(private)?),
            public: read(public)?,
        })
    }

    /// Both halves as text, for this PC to keep where only the user can read it.
    pub fn written(&self) -> Secret<String> {
        Secret::new(format!(
            "{}:{}",
            hex(self.private_key.expose()),
            hex(&self.public)
        ))
    }

    /// A new key pair from the operating system's random source.
    pub fn generate() -> Result<Self, String> {
        let pair = snow::Builder::new(talk::LINK.parse().map_err(|error| format!("{error}"))?)
            .generate_keypair()
            .map_err(|error| format!("cannot make a key: {error}"))?;
        let take =
            |bytes: Vec<u8>| <[u8; KEY]>::try_from(bytes).map_err(|_| "a key of the wrong length");
        Ok(Self {
            private_key: Secret::new(take(pair.private)?),
            public: take(pair.public)?,
        })
    }

    pub(crate) fn private_key(&self) -> &[u8; KEY] {
        self.private_key.expose()
    }
}

const CODE_START: &str = "dotori://";
const LINK_STARTS: [&str; 2] = ["http://", "https://"];

/// What the owner copies from one PC to another: the inviting PC's key, the invite's secret, and
/// the addresses of the one way the owner picked to reach the inviting PC. It is written as
/// `dotori://<addresses joined by commas>#<key and secret>` so the owner sees where it leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub public_key: [u8; KEY],
    pub secret: Secret<[u8; SECRET]>,
    pub addresses: Vec<String>,
}

impl Code {
    pub fn write(&self) -> Secret<String> {
        Secret::new(format!(
            "{CODE_START}{}#{}",
            self.addresses.join(","),
            self.written_key().expose()
        ))
    }

    /// The code as a link a browser opens on the inviting PC, at the first address it has. What
    /// follows the `#` stays in the browser, so the code never crosses the network.
    pub fn link(&self) -> Option<Secret<String>> {
        let address = self.addresses.first()?;
        Some(Secret::new(format!(
            "{}{address}/#{}",
            LINK_STARTS[0],
            self.written_key().expose()
        )))
    }

    fn written_key(&self) -> Secret<String> {
        let mut bytes = Vec::with_capacity(KEY + SECRET);
        bytes.extend_from_slice(&self.public_key);
        bytes.extend_from_slice(self.secret.expose());
        Secret::new(base64url(&bytes))
    }

    /// Reads what [`Code::write`] or [`Code::link`] wrote.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let rest = std::iter::once(CODE_START)
            .chain(LINK_STARTS)
            .find_map(|start| text.strip_prefix(start))?;
        let (addresses, secret) = rest.split_once('#')?;
        let bytes = unbase64url(secret)?;
        if bytes.len() != KEY + SECRET {
            return None;
        }
        Some(Self {
            public_key: bytes[..KEY].try_into().ok()?,
            secret: Secret::new(bytes[KEY..KEY + SECRET].try_into().ok()?),
            addresses: addresses
                .split(',')
                .map(|address| address.trim().trim_end_matches('/'))
                .filter(|address| !address.is_empty())
                .map(str::to_owned)
                .collect(),
        })
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

const URL_SAFE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let joined = chunk.iter().enumerate().fold(0u32, |joined, (at, byte)| {
            joined | u32::from(*byte) << (16 - 8 * at)
        });
        for at in 0..=chunk.len() {
            out.push(char::from(
                URL_SAFE[(joined >> (18 - 6 * at)) as usize & 63],
            ));
        }
    }
    out
}

pub fn unbase64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut bits = 0u32;
    let mut held = 0;
    for byte in text.bytes() {
        let value = URL_SAFE.iter().position(|known| *known == byte)?;
        bits = (bits << 6) | value as u32;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
