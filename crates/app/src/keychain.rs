//! Keys that stay on this PC: kept in the OS keychain (Keychain on macOS, Credential Manager on
//! Windows, the Secret Service on Linux), or, where there is no keychain, in a file only the owner
//! can read. A value sealed with such a key is XChaCha20-Poly1305 with its name bound in, so a
//! sealed value cannot be moved under another name.

use std::fs::File;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chacha20poly1305::KeyInit;
use chacha20poly1305::XChaCha20Poly1305;
use chacha20poly1305::XNonce;
use chacha20poly1305::aead::Aead;
use chacha20poly1305::aead::Payload;

/// How long a key is, in bytes.
pub(crate) const KEY_BYTES: usize = 32;

/// A key that seals values.
pub(crate) type Key = [u8; KEY_BYTES];

/// Where a key is kept: in a file only the owner can read.
pub(crate) const KEPT_IN_FILE: i64 = 1;

/// Where a key is kept: in the OS keychain.
pub(crate) const KEPT_IN_KEYCHAIN: i64 = 2;

const WITHOUT_KEYCHAIN: &str = "DOTORI_TEST_WITHOUT_KEYCHAIN";

const KEYCHAIN_SERVICE: &str = "dotori";

const NONCE_BYTES: usize = 24;

const LOCK_WAIT: Duration = Duration::from_secs(10);

/// What looking for a key found.
pub(crate) enum Found {
    Key(Key),
    /// The key is not there: the keychain said it has none, or the file is missing.
    Gone,
    /// The key could not be read now, which is not the same as gone.
    Unreadable(String),
}

static IN_FILES: AtomicBool = AtomicBool::new(false);

/// Keeps the keys this process makes from now on in files, not in the keychain. A dotori that
/// starts with the system does this, since no one has unlocked a keychain by then.
#[cfg(target_os = "linux")]
pub(crate) fn keep_in_files() {
    IN_FILES.store(true, Ordering::Relaxed);
}

/// Whether keys may go into the keychain: not once [`keep_in_files`] said otherwise, and never in
/// unit tests, nor in test daemons, which say so in `DOTORI_TEST_WITHOUT_KEYCHAIN` so they never
/// touch the keychain of the PC the tests run on.
pub(crate) fn usable() -> bool {
    !cfg!(test) && !IN_FILES.load(Ordering::Relaxed) && std::env::var_os(WITHOUT_KEYCHAIN).is_none()
}

/// A new random key.
pub(crate) fn new_key() -> Result<Key, String> {
    let mut key = [0_u8; KEY_BYTES];
    getrandom::fill(&mut key).map_err(|error| format!("no random source: {error}"))?;
    Ok(key)
}

/// A new random id for a key in the keychain.
pub(crate) fn new_id() -> Result<i64, String> {
    let mut id = [0_u8; 8];
    getrandom::fill(&mut id).map_err(|error| format!("no random source: {error}"))?;
    Ok(i64::from_le_bytes(id) & i64::MAX)
}

/// `value` sealed with `key` under `name`.
pub(crate) fn seal(key: &Key, name: &str, value: &[u8]) -> Result<Vec<u8>, String> {
    let mut nonce = [0_u8; NONCE_BYTES];
    getrandom::fill(&mut nonce).map_err(|error| format!("no random source: {error}"))?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let sealed = cipher
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: value,
                aad: name.as_bytes(),
            },
        )
        .map_err(|_| String::from("the value could not be sealed"))?;
    Ok([nonce.as_slice(), &sealed].concat())
}

/// The value sealed with `key` under `name`.
pub(crate) fn open(key: &Key, name: &str, sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < NONCE_BYTES {
        return Err(format!("the value kept under {name} is cut short"));
    }
    let (nonce, body) = sealed.split_at(NONCE_BYTES);
    let nonce =
        XNonce::try_from(nonce).map_err(|_| format!("the value kept under {name} is cut short"))?;
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(
            &nonce,
            Payload {
                msg: body,
                aad: name.as_bytes(),
            },
        )
        .map_err(|_| format!("the value kept under {name} does not open with this key"))
}

/// The key in `file`, if there is one.
pub(crate) fn read_key_file(file: &Path) -> Found {
    match std::fs::read(file) {
        Ok(bytes) => Key::try_from(bytes.as_slice()).map_or_else(
            |_| Found::Unreadable(format!("{} is not a key", file.display())),
            Found::Key,
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Found::Gone,
        Err(error) => Found::Unreadable(format!("{}: {error}", file.display())),
    }
}

/// Writes `key` into `file`, which only the owner can read. Fails if the file is there already.
pub(crate) fn write_key_file(file: &Path, key: &Key) -> Result<(), String> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let draft = file.with_extension("key.new");
    let fail = |error: std::io::Error| format!("{}: {error}", file.display());
    let _ = std::fs::remove_file(&draft);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&draft).map_err(fail)?;
    out.write_all(key)
        .and_then(|()| out.sync_all())
        .map_err(fail)?;
    drop(out);
    match std::fs::hard_link(&draft, file) {
        Ok(()) => {
            let _ = std::fs::remove_file(&draft);
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let _ = std::fs::remove_file(&draft);
            Err(fail(error))
        }
        Err(_) => std::fs::rename(&draft, file).map_err(fail),
    }
}

/// The key the keychain keeps for `account`.
pub(crate) fn read_keychain(account: &str) -> Found {
    let entry = match keyring::Entry::new(KEYCHAIN_SERVICE, account) {
        Ok(entry) => entry,
        Err(error) => return Found::Unreadable(format!("the keychain cannot be used: {error}")),
    };
    match entry.get_secret() {
        Ok(bytes) => Key::try_from(bytes.as_slice()).map_or_else(
            |_| Found::Unreadable(format!("the keychain's {account} is not a key")),
            Found::Key,
        ),
        Err(keyring::Error::NoEntry) => Found::Gone,
        Err(error) => Found::Unreadable(format!("the keychain did not give {account}: {error}")),
    }
}

/// Keeps `key` in the keychain for `account`, and says whether it is there now.
pub(crate) fn write_keychain(account: &str, key: &Key) -> bool {
    let Ok(entry) = keyring::Entry::new(KEYCHAIN_SERVICE, account) else {
        return false;
    };
    entry.set_secret(key).is_ok() && entry.get_secret().is_ok_and(|kept| kept == key)
}

/// Takes the key the keychain keeps for `account` away, as far as the keychain lets it.
pub(crate) fn forget_keychain(account: &str) {
    if let Ok(entry) = keyring::Entry::new(KEYCHAIN_SERVICE, account) {
        let _ = entry.delete_credential();
    }
}

/// Holds `file` locked, waiting a while for another process that holds it, so only one process
/// at a time makes a key.
pub(crate) fn lock(file: &Path) -> Result<File, String> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let fail = |error: std::io::Error| format!("{}: {error}", file.display());
    let opened = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file)
        .map_err(fail)?;
    let waited = std::time::Instant::now();
    loop {
        match opened.try_lock() {
            Ok(()) => return Ok(opened),
            Err(std::fs::TryLockError::WouldBlock) if waited.elapsed() < LOCK_WAIT => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(format!("{} stays locked by another dotori", file.display()));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(fail(error)),
        }
    }
}
