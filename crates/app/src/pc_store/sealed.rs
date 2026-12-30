//! This PC's own secrets in its store, sealed with a key the keychain keeps, so a copy of the
//! store alone opens none of them. A store whose key is gone, or that a key here does not open,
//! starts over: its sealed values are dropped and made again, as on a new PC.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use dotori_connectors::versioned::immediate;
use dotori_core::lock::locked;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::keychain;
use crate::keychain::Found;
use crate::keychain::KEPT_IN_FILE;
use crate::keychain::KEPT_IN_KEYCHAIN;
use crate::keychain::Key;

use super::PcStore;

const SEAL_ID: &str = "seal_id";

const SEAL_PLACE: &str = "seal_place";

const CHECK: &str = "check";

const CHECK_TEXT: &str = "dotori pc";

static KEYS: Mutex<BTreeMap<PathBuf, Secret<Key>>> = Mutex::new(BTreeMap::new());

pub(super) fn account(id: i64) -> String {
    format!("pc {id}")
}

impl PcStore {
    pub(super) fn seal_key(&self) -> Result<Key, String> {
        let cached = locked(&KEYS).get(&self.path).map(|key| *key.expose());
        if let Some(key) = cached
            && self.opens(&key)?
        {
            return Ok(key);
        }
        let key = match self.find_key()? {
            (Found::Key(key), _) if self.opens(&key)? => key,
            (Found::Unreadable(error), _) => return Err(error),
            _ => {
                let lock = keychain::lock(&self.lock_file)?;
                let made = self.key_locked();
                drop(lock);
                made?
            }
        };
        locked(&KEYS).insert(self.path.clone(), Secret::new(key));
        Ok(key)
    }

    fn key_locked(&self) -> Result<Key, String> {
        match self.find_key()? {
            (Found::Key(key), _) if self.opens(&key)? => Ok(key),
            (Found::Unreadable(error), _) => Err(error),
            (Found::Key(key), id) => {
                self.start_over(&key, id)?;
                Ok(key)
            }
            (Found::Gone, _) => {
                let (key, id) = self.new_seal()?;
                self.start_over(&key, id)?;
                Ok(key)
            }
        }
    }

    /// A new key for this PC's secrets, kept in the keychain where there is one and else in the
    /// key file, with the id it has in the keychain.
    pub(super) fn new_seal(&self) -> Result<(Key, Option<i64>), String> {
        let key = keychain::new_key()?;
        let id = keychain::new_id()?;
        if self.keychain && keychain::write_keychain(&account(id), &key) {
            return Ok((key, Some(id)));
        }
        match std::fs::remove_file(&self.key_file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {error}", self.key_file.display()));
            }
            _ => {}
        }
        keychain::write_key_file(&self.key_file, &key)?;
        Ok((key, None))
    }

    fn find_key(&self) -> Result<(Found, Option<i64>), String> {
        let (place, id) = self
            .with(|connection| Ok((meta(connection, SEAL_PLACE)?, meta(connection, SEAL_ID)?)))?;
        Ok(match (place, id) {
            (Some(KEPT_IN_KEYCHAIN), Some(id)) if self.keychain => {
                (keychain::read_keychain(&account(id)), Some(id))
            }
            (Some(KEPT_IN_KEYCHAIN), _) => (Found::Gone, None),
            _ => (keychain::read_key_file(&self.key_file), None),
        })
    }

    fn opens(&self, key: &Key) -> Result<bool, String> {
        let check = self.with(|connection| sealed(connection, CHECK))?;
        Ok(check.is_some_and(|check| {
            keychain::open(key, CHECK, &check).is_ok_and(|text| text == CHECK_TEXT.as_bytes())
        }))
    }

    fn start_over(&self, key: &Key, id: Option<i64>) -> Result<(), String> {
        let check = check(key)?;
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute_batch("DELETE FROM sealed; DELETE FROM site_browsers;")?;
                mark(connection, &check, id)
            })
        })
    }

    pub(super) fn sealed(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.with(|connection| sealed(connection, name))
    }

    /// The secret kept sealed under `name`, made with `make` and kept the first time.
    pub(super) fn sealed_or_made(
        &self,
        name: &str,
        make: impl FnOnce() -> Result<Secret<String>, String>,
    ) -> Result<Secret<String>, String> {
        let key = self.seal_key()?;
        let found = match self.with(|connection| sealed(connection, name))? {
            Some(found) => found,
            None => {
                let made = keychain::seal(&key, name, make()?.expose().as_bytes())?;
                self.with(|connection| {
                    immediate(connection, |connection| {
                        connection.execute(
                            "INSERT INTO sealed (name, sealed) VALUES (?1, ?2) \
                             ON CONFLICT (name) DO NOTHING",
                            params![name, made],
                        )?;
                        Ok(sealed(connection, name)?.unwrap_or(made))
                    })
                })?
            }
        };
        let opened = keychain::open(&key, name, &found)?;
        String::from_utf8(opened)
            .map(Secret::new)
            .map_err(|_| format!("the value kept under {name} is not text"))
    }
}

/// Marks the store as sealed with the key whose `check` is given and which the keychain keeps
/// under `id`, or the key file when there is no id.
pub(super) fn mark(connection: &Connection, check: &[u8], id: Option<i64>) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO sealed (name, sealed) VALUES (?1, ?2)",
        params![CHECK, check],
    )?;
    let place = if id.is_some() {
        KEPT_IN_KEYCHAIN
    } else {
        KEPT_IN_FILE
    };
    connection.execute("DELETE FROM meta WHERE key = ?1", [SEAL_ID])?;
    for (name, value) in [(SEAL_PLACE, Some(place)), (SEAL_ID, id)] {
        if let Some(value) = value {
            connection.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![name, value],
            )?;
        }
    }
    Ok(())
}

/// The check that a key opens this store, sealed with `key`.
pub(super) fn check(key: &Key) -> Result<Vec<u8>, String> {
    keychain::seal(key, CHECK, CHECK_TEXT.as_bytes())
}

fn meta(connection: &Connection, key: &str) -> rusqlite::Result<Option<i64>> {
    connection
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
}

fn sealed(connection: &Connection, name: &str) -> rusqlite::Result<Option<Vec<u8>>> {
    connection
        .query_row("SELECT sealed FROM sealed WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()
}
