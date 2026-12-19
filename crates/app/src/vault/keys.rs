use std::fs::File;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use chacha20poly1305::KeyInit;
use chacha20poly1305::XChaCha20Poly1305;
use chacha20poly1305::XNonce;
use chacha20poly1305::aead::Aead;
use chacha20poly1305::aead::Payload;
use dotori_connectors::versioned::bump;
use dotori_connectors::versioned::immediate;
use dotori_secret::Secret;
use rusqlite::OptionalExtension;
use rusqlite::params;

use super::CHECK;
use super::KEY_BYTES;
use super::KEY_PLACE;
use super::Key;
use super::Make;
use super::VAULT_ID;
use super::Vault;

const KEPT_IN_FILE: i64 = 1;

const KEPT_IN_KEYCHAIN: i64 = 2;

const LOCK_WAIT: Duration = Duration::from_secs(10);

const CHECK_TEXT: &str = "dotori vault";

const KEYCHAIN_SERVICE: &str = "dotori";

const NONCE_BYTES: usize = 24;

enum Found {
    Key(Key),
    Gone,
    Unreadable(String),
}

fn account(id: i64) -> String {
    format!("vault {id}")
}

pub(super) fn seal(key: &Key, name: &str, value: &str) -> Result<Vec<u8>, String> {
    let mut nonce = [0_u8; NONCE_BYTES];
    getrandom::fill(&mut nonce).map_err(|error| format!("no random source: {error}"))?;
    let cipher = XChaCha20Poly1305::new(key.into());
    let sealed = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: value.as_bytes(),
                aad: name.as_bytes(),
            },
        )
        .map_err(|_| String::from("the value could not be sealed"))?;
    Ok([nonce.as_slice(), &sealed].concat())
}

pub(super) fn open(key: &Key, name: &str, sealed: &[u8]) -> Result<String, String> {
    if sealed.len() < NONCE_BYTES {
        return Err(format!("the value kept under {name} is cut short"));
    }
    let (nonce, body) = sealed.split_at(NONCE_BYTES);
    let cipher = XChaCha20Poly1305::new(key.into());
    let opened = cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: body,
                aad: name.as_bytes(),
            },
        )
        .map_err(|_| format!("the value kept under {name} does not open with this vault's key"))?;
    String::from_utf8(opened).map_err(|_| format!("the value kept under {name} is not text"))
}

fn read_key_file(file: &Path) -> Result<Option<Key>, String> {
    match std::fs::read(file) {
        Ok(bytes) => Key::try_from(bytes.as_slice())
            .map(Some)
            .map_err(|_| format!("{} is not a vault key", file.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", file.display())),
    }
}

fn write_key_file(file: &Path, key: &Key) -> Result<(), String> {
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

fn read_keychain(account: &str) -> Found {
    let entry = match keyring::Entry::new(KEYCHAIN_SERVICE, account) {
        Ok(entry) => entry,
        Err(error) => return Found::Unreadable(format!("the keychain cannot be used: {error}")),
    };
    match entry.get_secret() {
        Ok(bytes) => Key::try_from(bytes.as_slice()).map_or_else(
            |_| {
                Found::Unreadable(String::from(
                    "the vault key in the keychain is not a vault key",
                ))
            },
            Found::Key,
        ),
        Err(keyring::Error::NoEntry) => Found::Gone,
        Err(error) => {
            Found::Unreadable(format!("the keychain did not give the vault key: {error}"))
        }
    }
}

fn write_keychain(account: &str, key: &Key) -> bool {
    let Ok(entry) = keyring::Entry::new(KEYCHAIN_SERVICE, account) else {
        return false;
    };
    entry.set_secret(key).is_ok() && entry.get_secret().is_ok_and(|kept| kept == key)
}

impl Vault {
    pub(super) fn key(&self, make: Make) -> Result<Key, String> {
        let mut held = self.key.lock().expect("unpoisoned");
        if let Some(kept) = *held {
            let key = *kept.expose();
            if self.confirmed(&key)? {
                return Ok(key);
            }
            *held = None;
        }
        let key = match self.find_key()? {
            Found::Key(key) if self.confirmed(&key)? => key,
            _ => {
                let lock = self.lock()?;
                let found = self.key_locked(make);
                drop(lock);
                found?
            }
        };
        *held = Some(Secret::new(key));
        Ok(key)
    }

    fn key_locked(&self, make: Make) -> Result<Key, String> {
        let check = self.check()?;
        match (self.find_key()?, &check, make) {
            (Found::Key(key), Some(_), _) if self.confirmed(&key)? => Ok(key),
            (Found::Key(_), Some(_), _) => Err(String::from(
                "the vault key here does not open this vault; it was made with another key",
            )),
            (Found::Key(key), None, _) => {
                self.mark(&key)?;
                Ok(key)
            }
            (Found::Unreadable(error), Some(_), _) => Err(error),
            (Found::Gone | Found::Unreadable(_), _, Make::Never)
            | (Found::Gone, Some(_), Make::New) => Err(String::from(
                "the key that opens the vault is gone; give the keys again in the settings window",
            )),
            (Found::Gone, Some(_), Make::Recover) => {
                self.forget_unreadable()?;
                self.make_key()
            }
            (Found::Gone | Found::Unreadable(_), None, Make::New | Make::Recover) => {
                self.make_key()
            }
        }
    }

    fn find_key(&self) -> Result<Found, String> {
        match read_key_file(&self.key_file) {
            Ok(Some(key)) => return Ok(Found::Key(key)),
            Ok(None) => {}
            Err(error) => return Ok(Found::Unreadable(error)),
        }
        let (Some(id), Some(KEPT_IN_KEYCHAIN)) = (self.meta(VAULT_ID)?, self.meta(KEY_PLACE)?)
        else {
            return Ok(Found::Gone);
        };
        if !self.keychain {
            return Ok(Found::Gone);
        }
        Ok(read_keychain(&account(id)))
    }

    fn meta(&self, key: &str) -> Result<Option<i64>, String> {
        self.with(|connection| {
            connection
                .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
                    row.get(0)
                })
                .optional()
        })
    }

    fn check(&self) -> Result<Option<Vec<u8>>, String> {
        self.with(|connection| {
            connection
                .query_row(
                    "SELECT sealed FROM checks WHERE name = ?1",
                    [CHECK],
                    |row| row.get(0),
                )
                .optional()
        })
    }

    fn confirmed(&self, key: &Key) -> Result<bool, String> {
        Ok(self
            .check()?
            .is_some_and(|sealed| open(key, CHECK, &sealed).is_ok_and(|text| text == CHECK_TEXT)))
    }

    fn make_key(&self) -> Result<Key, String> {
        let mut key = [0_u8; KEY_BYTES];
        getrandom::fill(&mut key).map_err(|error| format!("no random source: {error}"))?;
        let mut id = [0_u8; 8];
        getrandom::fill(&mut id).map_err(|error| format!("no random source: {error}"))?;
        let id = i64::from_le_bytes(id) & i64::MAX;
        let place = if self.keychain && write_keychain(&account(id), &key) {
            KEPT_IN_KEYCHAIN
        } else {
            write_key_file(&self.key_file, &key)?;
            KEPT_IN_FILE
        };
        self.with(|connection| {
            immediate(connection, |connection| {
                for (key, value) in [(VAULT_ID, id), (KEY_PLACE, place)] {
                    connection.execute(
                        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                        params![key, value],
                    )?;
                }
                Ok(())
            })
        })?;
        self.mark(&key)?;
        Ok(key)
    }

    fn mark(&self, key: &Key) -> Result<(), String> {
        let sealed = seal(key, CHECK, CHECK_TEXT)?;
        self.with(|connection| {
            connection.execute(
                "INSERT OR IGNORE INTO checks (name, sealed) VALUES (?1, ?2)",
                params![CHECK, sealed],
            )?;
            Ok(())
        })
    }

    fn forget_unreadable(&self) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "UPDATE secrets SET sealed = NULL, changed_ms = 0 WHERE sealed IS NOT NULL",
                    [],
                )?;
                connection.execute("DELETE FROM checks", [])?;
                bump(connection)
            })
        })
    }

    pub(super) fn lock(&self) -> Result<File, String> {
        if let Some(folder) = self.lock_file.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        let fail = |error: std::io::Error| format!("{}: {error}", self.lock_file.display());
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&self.lock_file)
            .map_err(fail)?;
        let waited = std::time::Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(std::fs::TryLockError::WouldBlock) if waited.elapsed() < LOCK_WAIT => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(std::fs::TryLockError::WouldBlock) => {
                    return Err(format!(
                        "{} stays locked by another dotori",
                        self.lock_file.display()
                    ));
                }
                Err(std::fs::TryLockError::Error(error)) => return Err(fail(error)),
            }
        }
    }
}
