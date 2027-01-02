//! Seals a stream with a password. The key is Argon2id of the password and a random salt, and the
//! stream is sealed in chunks of one size with XChaCha20-Poly1305 as the STREAM construction does:
//! each chunk's nonce holds its number and whether it is the last, so a chunk that was changed,
//! moved, left out or cut off at the end does not open. Each chunk also vouches for the header that
//! stands open beside the stream, so nothing opens once that was changed.

use std::io;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::io::Write;

use argon2::Algorithm;
use argon2::Argon2;
use argon2::Params;
use argon2::Version;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::KeyInit;
use chacha20poly1305::XChaCha20Poly1305;
use chacha20poly1305::XNonce;
use chacha20poly1305::aead::Aead;
use chacha20poly1305::aead::Payload;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use crate::keychain::KEY_BYTES;
use crate::keychain::Key;

const CHUNK: usize = 64 << 10;
const SALT_BYTES: usize = 16;
const PREFIX_BYTES: usize = 19;
const NONCE_BYTES: usize = 24;
const MEMORY_KIB: u32 = 64 << 10;
const PASSES: u32 = 3;
const LANES: u32 = 4;
const MOST_MEMORY_KIB: u32 = 256 << 10;
const MOST_PASSES: u32 = 16;
const MOST_LANES: u32 = 16;
const TAG_BYTES: usize = 16;

/// What it takes beside the password to make the key again. None of it is secret.
#[derive(Debug, Deserialize, Serialize)]
pub(super) struct Lock {
    salt: String,
    memory_kib: u32,
    passes: u32,
    lanes: u32,
}

impl Lock {
    /// A new lock that `password` opens, and its key.
    pub(super) fn new(password: &Secret<String>) -> Result<(Self, Secret<Key>), String> {
        let salt: [u8; SALT_BYTES] = random()?;
        let key = key(password, &salt, (MEMORY_KIB, PASSES, LANES))?;
        let lock = Self {
            salt: STANDARD.encode(salt),
            memory_kib: MEMORY_KIB,
            passes: PASSES,
            lanes: LANES,
        };
        Ok((lock, key))
    }

    /// The key `password` makes for this lock. A lock that asks for far more work than any this
    /// dotori makes is refused.
    pub(super) fn key(&self, password: &Secret<String>) -> Result<Secret<Key>, String> {
        if self.memory_kib > MOST_MEMORY_KIB || self.passes > MOST_PASSES || self.lanes > MOST_LANES
        {
            return Err(String::from(
                "the lock of the backup asks for too much work",
            ));
        }
        let salt = STANDARD
            .decode(&self.salt)
            .map_err(|error| error.to_string())?;
        key(password, &salt, (self.memory_kib, self.passes, self.lanes))
    }
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|error| format!("no random source: {error}"))?;
    Ok(bytes)
}

fn key(
    password: &Secret<String>,
    salt: &[u8],
    (memory, passes, lanes): (u32, u32, u32),
) -> Result<Secret<Key>, String> {
    let params =
        Params::new(memory, passes, lanes, Some(KEY_BYTES)).map_err(|error| error.to_string())?;
    let mut key = [0; KEY_BYTES];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.expose().as_bytes(), salt, &mut key)
        .map_err(|error| error.to_string())?;
    Ok(Secret::new(key))
}

fn nonce(prefix: &[u8; PREFIX_BYTES], count: u32, last: bool) -> XNonce {
    let mut nonce = [0; NONCE_BYTES];
    nonce[..PREFIX_BYTES].copy_from_slice(prefix);
    nonce[PREFIX_BYTES..NONCE_BYTES - 1].copy_from_slice(&count.to_be_bytes());
    nonce[NONCE_BYTES - 1] = u8::from(last);
    nonce.into()
}

/// Seals what is written to it into `out`. Only [`Sealing::finish`] writes the last chunk, so a
/// stream that was never finished does not open.
pub(super) struct Sealing<W: Write> {
    out: W,
    cipher: XChaCha20Poly1305,
    header: Vec<u8>,
    prefix: [u8; PREFIX_BYTES],
    count: u32,
    held: Vec<u8>,
}

impl<W: Write> Sealing<W> {
    pub(super) fn new(key: &Secret<Key>, header: Vec<u8>, mut out: W) -> Result<Self, String> {
        let prefix = random()?;
        out.write_all(&prefix).map_err(|error| error.to_string())?;
        Ok(Self {
            out,
            cipher: XChaCha20Poly1305::new(key.expose().into()),
            header,
            prefix,
            count: 0,
            held: Vec::with_capacity(CHUNK),
        })
    }

    fn seal(&mut self, last: bool) -> io::Result<()> {
        let sealed = self
            .cipher
            .encrypt(
                &nonce(&self.prefix, self.count, last),
                Payload {
                    msg: &self.held,
                    aad: &self.header,
                },
            )
            .map_err(|_| io::Error::other("a part of the backup could not be sealed"))?;
        self.out.write_all(&sealed)?;
        self.held.clear();
        self.count = self
            .count
            .checked_add(1)
            .ok_or_else(|| io::Error::other("the backup is too large to seal"))?;
        Ok(())
    }

    /// Seals what is left as the last chunk.
    pub(super) fn finish(mut self) -> io::Result<()> {
        self.seal(true)?;
        self.out.flush()
    }
}

impl<W: Write> Write for Sealing<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        if self.held.len() == CHUNK {
            self.seal(false)?;
        }
        let taken = bytes.len().min(CHUNK - self.held.len());
        self.held.extend_from_slice(&bytes[..taken]);
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Opens a sealed stream that lies in `from` at `start`, chunk by chunk, wherever it is read.
pub(super) struct Opening<R> {
    from: R,
    cipher: XChaCha20Poly1305,
    header: Vec<u8>,
    prefix: [u8; PREFIX_BYTES],
    start: u64,
    sealed: u64,
    at: u64,
    open: Option<(u64, Vec<u8>)>,
}

impl<R: Read + Seek> Opening<R> {
    /// Begins with the last chunk, so nothing is given of a stream that was cut off or of one the
    /// key does not open. `None` then.
    pub(super) fn new(
        key: &Secret<Key>,
        header: Vec<u8>,
        mut from: R,
        start: u64,
        length: u64,
    ) -> io::Result<Option<Self>> {
        let mut prefix = [0; PREFIX_BYTES];
        let Some(sealed) = length
            .checked_sub(PREFIX_BYTES as u64)
            .filter(|sealed| *sealed >= TAG_BYTES as u64)
        else {
            return Ok(None);
        };
        let end = from.seek(SeekFrom::End(0))?;
        if start.checked_add(length).is_none_or(|ends| ends > end) {
            return Ok(None);
        }
        from.seek(SeekFrom::Start(start))?;
        from.read_exact(&mut prefix)?;
        let mut opening = Self {
            from,
            cipher: XChaCha20Poly1305::new(key.expose().into()),
            header,
            prefix,
            start: start + PREFIX_BYTES as u64,
            sealed,
            at: 0,
            open: None,
        };
        let last = opening.last();
        Ok(opening.chunk(last)?.then_some(opening))
    }

    fn last(&self) -> u64 {
        self.sealed.div_ceil((CHUNK + TAG_BYTES) as u64) - 1
    }

    fn length(&self) -> u64 {
        self.sealed
            .saturating_sub((self.last() + 1) * TAG_BYTES as u64)
    }

    fn chunk(&mut self, number: u64) -> io::Result<bool> {
        let size = (CHUNK + TAG_BYTES) as u64;
        let begins = number * size;
        let mut sealed = Vec::with_capacity(CHUNK + TAG_BYTES);
        self.from.seek(SeekFrom::Start(self.start + begins))?;
        (&mut self.from)
            .take(size.min(self.sealed - begins))
            .read_to_end(&mut sealed)?;
        let count = u32::try_from(number).map_err(io::Error::other)?;
        let opened = self.cipher.decrypt(
            &nonce(&self.prefix, count, number == self.last()),
            Payload {
                msg: &sealed,
                aad: &self.header,
            },
        );
        self.open = opened.ok().map(|opened| (number, opened));
        Ok(self.open.is_some())
    }
}

impl<R: Read + Seek> Read for Opening<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.length() || into.is_empty() {
            return Ok(0);
        }
        let number = self.at / CHUNK as u64;
        if self.open.as_ref().is_none_or(|(open, _)| *open != number) && !self.chunk(number)? {
            return Err(io::Error::other("a part of the backup was changed"));
        }
        let within = usize::try_from(self.at % CHUNK as u64).map_err(io::Error::other)?;
        let given = self
            .open
            .as_ref()
            .and_then(|(_, open)| open.get(within..))
            .unwrap_or_default();
        let taken = given.len().min(into.len());
        into[..taken].copy_from_slice(&given[..taken]);
        self.at += taken as u64;
        Ok(taken)
    }
}

impl<R: Read + Seek> Seek for Opening<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.length().checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

#[cfg(test)]
#[path = "sealed.test.rs"]
pub(super) mod tests;
