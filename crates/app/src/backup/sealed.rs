//! Seals a stream with a password. The key is Argon2id of the password and a random salt, and the
//! stream is sealed in chunks of one size with XChaCha20-Poly1305 as the STREAM construction does:
//! each chunk's nonce holds its number and whether it is the last, so a chunk that was changed,
//! moved, left out or cut off at the end does not open. Each chunk also vouches for the header that
//! stands open beside the stream, so nothing opens once that was changed.

use std::io;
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

/// What it takes beside the password to make the key again. None of it is secret.
#[derive(Debug, Serialize)]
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

#[cfg(test)]
#[path = "sealed.test.rs"]
pub(super) mod tests;
