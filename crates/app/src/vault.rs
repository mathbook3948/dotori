//! Keeps the owner's API keys and tokens sealed in a file of their own, with the key that opens
//! them in the OS keychain, and carries them to the other linked PCs over the encrypted link.
//!
//! Each secret is sealed on its own with XChaCha20-Poly1305 under one 32-byte key, with its
//! name bound in so a sealed value cannot be moved under another name. The key lives in the
//! keychain (Keychain on macOS, Credential Manager on Windows, the Secret Service on Linux).
//! Where there is no keychain, such as a Linux machine without a desktop session, it lives in a
//! file next to the vault that only the owner can read.
//!
//! The vault also keeps its key sealed with the key of this PC's store, when the keychain keeps
//! both. The daemon needs that one first anyway, so opening the vault asks the owner for no
//! second keychain item. The vault's own item stays, and opens the vault when the store is gone.
//!
//! A sealed check value made with the key marks which key the vault belongs to. A process only
//! makes a key while it holds `vault.lock` and the vault has no check value, so two processes
//! never seal with two keys, and a key that does not open the check value is never used.

#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_mcp::oauth::Store;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;

use crate::home::Home;
use crate::keychain;
#[cfg(test)]
use crate::keychain::KEY_BYTES;
use crate::keychain::Key;
use crate::pc_store::PcStore;
use crate::settings::Settings;
use dotori_connectors::versioned;
use dotori_connectors::versioned::bump;
use dotori_connectors::versioned::immediate;
use dotori_core::clock::now_ms;
const PRAGMAS: &str = "PRAGMA secure_delete = ON; PRAGMA journal_size_limit = 0;";
const PLAIN: [&str; 1] = ["meta"];
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS secrets (\
    name TEXT PRIMARY KEY, \
    sealed BLOB, \
    changed_ms INTEGER NOT NULL\
);\
CREATE TABLE IF NOT EXISTS checks (\
    name TEXT PRIMARY KEY, \
    sealed BLOB NOT NULL\
);\
CREATE TABLE IF NOT EXISTS meta (\
    key TEXT PRIMARY KEY, \
    value INTEGER NOT NULL\
);";

const UPGRADES: &[versioned::Upgrade<'static>] = &[];
const CHECK: &str = "key";
const UNDER_PC: &str = "key under pc";
const VAULT_ID: &str = "vault_id";
const KEY_PLACE: &str = "key_place";
const ROOM: &str = "WHERE (SELECT COUNT(*) FROM secrets WHERE sealed IS NOT NULL) < ?4 \
    OR ?2 IS NULL OR EXISTS (SELECT 1 FROM secrets WHERE name = ?1)";
const UPSERT: &str = "ON CONFLICT (name) DO UPDATE SET sealed = excluded.sealed, \
    changed_ms = MAX(excluded.changed_ms, secrets.changed_ms + 1)";
/// The longest name a value is kept under.
pub(crate) const MAX_NAME: usize = 128;
const MAX_VALUE: usize = 16 * 1024;
const MAX_SECRETS: i64 = 256;

fn insert(
    connection: &Connection,
    name: &str,
    sealed: Option<&[u8]>,
    now_ms: i64,
) -> rusqlite::Result<usize> {
    connection.execute(
        &format!(
            "INSERT INTO secrets (name, sealed, changed_ms) SELECT ?1, ?2, ?3 {ROOM} {UPSERT}"
        ),
        params![name, sealed, now_ms, MAX_SECRETS],
    )
}
const FUTURE_TAKEN: i64 = 24 * 60 * 60 * 1000;

/// One secret as a PC sends it to the others: its value, or `None` once it was removed, and
/// when that happened there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecretCopy {
    pub(crate) name: String,
    pub(crate) value: Option<Secret<String>>,
    pub(crate) changed_ms: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Make {
    Never,
    New,
    Recover,
}

/// The owner's secrets, sealed on disk.
#[derive(Debug)]
pub(crate) struct Vault {
    path: PathBuf,
    keychain: bool,
    key_file: PathBuf,
    lock_file: PathBuf,
    pc: PcStore,
    held: Mutex<Option<versioned::Scrubbing>>,
    key: Mutex<Option<Secret<Key>>>,
}

impl Vault {
    /// The vault of `home`, opened with a key from the keychain, or from the home's key file
    /// when the keychain cannot keep one. Tests never touch the keychain.
    pub(crate) fn new(home: &Home) -> Self {
        Self::at(home, keychain::usable())
    }

    /// The vault of the dotori home at `root`, whose key is kept in the home's key file and never
    /// in the keychain, for tests.
    #[cfg(test)]
    pub(crate) fn without_keychain(root: &Path) -> Self {
        Self::at(
            &Home {
                root: root.to_owned(),
            },
            false,
        )
    }

    fn at(home: &Home, keychain: bool) -> Self {
        Self {
            path: home.vault(),
            keychain,
            key_file: home.vault_key(),
            lock_file: home.vault_lock(),
            pc: PcStore::at(home, keychain),
            held: Mutex::new(None),
            key: Mutex::new(None),
        }
    }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let mut held = self.held.lock().expect("unpoisoned");
        if held.is_none() {
            let opened = versioned::open(&self.path, PRAGMAS, SCHEMA, UPGRADES)?;
            *held = Some(
                versioned::Scrubbing::new(opened, &PLAIN)
                    .map_err(|error| format!("{}: {error}", self.path.display()))?,
            );
        }
        let connection = held.as_mut().expect("opened");
        connection
            .run(work)
            .map_err(|error| format!("{}: {error}", self.path.display()))
    }

    /// The value kept under `name`, if there is one.
    pub(crate) fn get(&self, name: &str) -> Result<Option<Secret<String>>, String> {
        if !self.path.exists() {
            return Ok(None);
        }
        let sealed: Option<Vec<u8>> = self.with(|connection| {
            connection
                .query_row(
                    "SELECT sealed FROM secrets WHERE name = ?1",
                    [name],
                    |row| row.get(0),
                )
                .optional()
                .map(Option::flatten)
        })?;
        let Some(sealed) = sealed else {
            return Ok(None);
        };
        let key = self.key(Make::Never)?;
        open(&key, name, &sealed).map(|value| Some(Secret::new(value)))
    }

    /// Whether one more name fits in the vault.
    pub(crate) fn has_room(&self) -> Result<bool, String> {
        if !self.path.exists() {
            return Ok(true);
        }
        let held: i64 = self.with(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM secrets WHERE sealed IS NOT NULL",
                [],
                |row| row.get(0),
            )
        })?;
        Ok(held < MAX_SECRETS)
    }

    /// The names that hold a value, never the values.
    pub(crate) fn names(&self) -> Result<Vec<String>, String> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        self.with(|connection| {
            let mut found = connection
                .prepare("SELECT name FROM secrets WHERE sealed IS NOT NULL ORDER BY name")?;
            found
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()
        })
    }

    /// Keeps `value` under `name`, in place of what was there. When the owner gives a key on a
    /// PC that lost the key of its vault, the values that no longer open are emptied here only,
    /// so the other PCs fill them back.
    pub(crate) fn set(&self, name: &str, value: &str, now_ms: i64) -> Result<(), String> {
        let name = checked_name(name)?;
        let value = value.trim();
        if value.is_empty() {
            return Err(String::from("an empty value is not kept"));
        }
        if value.len() > MAX_VALUE {
            return Err(format!("a value is at most {MAX_VALUE} bytes"));
        }
        let key = self.key(Make::Recover)?;
        let sealed = seal(&key, name, value)?;
        self.write(name, Some(&sealed), now_ms)
    }

    #[cfg(test)]
    pub(crate) fn fill(&self, prefix: &str, now_ms: i64) -> Result<(), String> {
        let key = self.key(Make::Recover)?;
        let sealed = (0..MAX_SECRETS)
            .map(|n| {
                let name = format!("{prefix}{n}");
                seal(&key, &name, "value").map(|sealed| (name, sealed))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let written = self.with(|connection| {
            immediate(connection, |connection| {
                let mut written = 0;
                for (name, sealed) in &sealed {
                    written += insert(connection, name, Some(sealed), now_ms)?;
                }
                bump(connection)?;
                Ok(written)
            })
        })?;
        if written != sealed.len() {
            return Err(format!("{written} of {} names went in", sealed.len()));
        }
        Ok(())
    }

    /// Removes what is kept under `name`. The other PCs remove it too.
    pub(crate) fn remove(&self, name: &str, now_ms: i64) -> Result<(), String> {
        let name = checked_name(name)?;
        self.write(name, None, now_ms)
    }

    fn write(&self, name: &str, sealed: Option<&[u8]>, now_ms: i64) -> Result<(), String> {
        let written = self.with(|connection| {
            immediate(connection, |connection| {
                let written = insert(connection, name, sealed, now_ms)?;
                if written > 0 {
                    bump(connection)?;
                }
                Ok(written)
            })
        })?;
        if written == 0 {
            return Err(format!("the vault keeps at most {MAX_SECRETS} names"));
        }
        Ok(())
    }

    /// A number that changes whenever anything here changes.
    pub(crate) fn changes(&self) -> Result<i64, String> {
        if !self.path.exists() {
            return Ok(0);
        }
        self.with(versioned::changes)
    }

    /// Every secret opened, and every removal, for the other PCs. Values this PC cannot open
    /// are left out.
    pub(crate) fn copy(&self) -> Result<Vec<SecretCopy>, String> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let rows: Vec<(String, Option<Vec<u8>>, i64)> = self.with(|connection| {
            let mut found = connection.prepare(
                "SELECT name, sealed, changed_ms FROM secrets WHERE changed_ms > 0 ORDER BY name",
            )?;
            found
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect()
        })?;
        let key = if rows.iter().any(|(_, sealed, _)| sealed.is_some()) {
            Some(self.key(Make::Never)?)
        } else {
            None
        };
        Ok(rows
            .into_iter()
            .filter_map(|(name, sealed, changed_ms)| {
                let value = match (sealed, &key) {
                    (Some(sealed), Some(key)) => Some(Secret::new(open(key, &name, &sealed).ok()?)),
                    _ => None,
                };
                Some(SecretCopy {
                    name,
                    value,
                    changed_ms,
                })
            })
            .collect())
    }

    /// Takes each secret another PC changed later than this one. A secret dated more than a day
    /// ahead of this PC's clock is left out, and removed names do not count toward the most
    /// names taken. Says whether any was taken.
    pub(crate) fn take(&self, copies: &[SecretCopy], now_ms: i64) -> Result<bool, String> {
        let latest = now_ms.saturating_add(FUTURE_TAKEN);
        let mut held = 0;
        let wanted: Vec<(&str, &SecretCopy)> = copies
            .iter()
            .filter(|copy| copy.changed_ms > 0 && copy.changed_ms <= latest)
            .filter(|copy| {
                copy.value.as_ref().is_none_or(|value| {
                    let value = value.expose();
                    !value.trim().is_empty() && value.len() <= MAX_VALUE
                })
            })
            .filter_map(|copy| Some((checked_name(&copy.name).ok()?, copy)))
            .filter(|(_, copy)| {
                held += i64::from(copy.value.is_some());
                copy.value.is_none() || held <= MAX_SECRETS
            })
            .collect();
        if wanted.is_empty() {
            return Ok(false);
        }
        let key = if wanted.iter().any(|(_, copy)| copy.value.is_some()) {
            Some(self.key(Make::New)?)
        } else {
            None
        };
        let sealed = wanted
            .iter()
            .map(|(name, copy)| match (&copy.value, &key) {
                (Some(value), Some(key)) => seal(key, name, value.expose().trim()).map(Some),
                _ => Ok(None),
            })
            .collect::<Result<Vec<Option<Vec<u8>>>, String>>()?;
        self.with(|connection| {
            immediate(connection, |connection| {
                let mut taken = 0;
                for ((name, copy), sealed) in wanted.iter().zip(&sealed) {
                    taken += connection.execute(
                        &format!(
                            "INSERT INTO secrets (name, sealed, changed_ms) SELECT ?1, ?2, ?3 {ROOM} \
                             ON CONFLICT (name) DO UPDATE SET sealed = excluded.sealed, \
                             changed_ms = excluded.changed_ms \
                             WHERE excluded.changed_ms > secrets.changed_ms"
                        ),
                        params![name, sealed, copy.changed_ms, MAX_SECRETS],
                    )?;
                }
                if taken > 0 {
                    bump(connection)?;
                }
                Ok(taken > 0)
            })
        })
    }
}

fn checked_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(format!("`{name}` is not a name a key is kept under"));
    }
    Ok(name)
}

/// Every name a secret goes by here: those the settings read and those the vault keeps. Programs
/// dotori starts for the model, and MCP servers, do not inherit variables of these names.
pub(crate) fn secret_names(settings: &Settings, vault: &Vault) -> Vec<String> {
    let mut names = settings.secret_names();
    match vault.names() {
        Ok(kept) => names.extend(kept),
        Err(error) => eprintln!("dotori: the vault's names cannot be read: {error}"),
    }
    names.sort();
    names.dedup();
    names
}

impl Store for Vault {
    fn read(&self, name: &str) -> Option<Secret<String>> {
        lookup(self)(name)
    }

    fn write(&self, name: &str, value: &str) -> Result<(), String> {
        self.set(name, value, now_ms())
    }
}

/// Whether this PC refreshes the connector logins, as the daemon tells the MCP server.
pub(crate) const REFRESH_JOB: &str = "refresh";

/// The connector logins the relays use: the vault, refreshed only on one PC, as [`REFRESH_JOB`] says. The vault carries every login to the linked PCs, and a refresh token spent
/// on two of them at once is refused by a server that rotates them.
pub(crate) fn connector_logins(vault: &Arc<Vault>, store: &PcStore) -> Arc<dyn Store> {
    Arc::new(ConnectorLogins {
        vault: Arc::clone(vault),
        store: store.clone(),
    })
}

struct ConnectorLogins {
    vault: Arc<Vault>,
    store: PcStore,
}

impl Store for ConnectorLogins {
    fn read(&self, name: &str) -> Option<Secret<String>> {
        lookup(&self.vault)(name)
    }

    fn write(&self, name: &str, value: &str) -> Result<(), String> {
        self.vault.set(name, value, now_ms())
    }

    fn refreshes(&self) -> bool {
        crate::tools::holds_job(&self.store, REFRESH_JOB)
    }
}

/// Reads a key or token from the vault by the name it is kept under.
pub(crate) fn lookup(vault: &Vault) -> impl Fn(&str) -> Option<Secret<String>> + '_ {
    move |name| match vault.get(name) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("dotori: {name} could not be read from the vault: {error}");
            None
        }
    }
}

#[cfg(test)]
pub(crate) trait Shown {
    fn shown(&self) -> Option<&str>;
}

#[cfg(test)]
impl Shown for Option<Secret<String>> {
    fn shown(&self) -> Option<&str> {
        self.as_ref().map(|secret| secret.expose().as_str())
    }
}

mod keys;
mod sharing;

use keys::open;
use keys::seal;
pub(crate) use sharing::hear;
pub(crate) use sharing::share;
pub(crate) use sharing::take_heard;

#[cfg(test)]
#[path = "vault.test.rs"]
mod tests;
