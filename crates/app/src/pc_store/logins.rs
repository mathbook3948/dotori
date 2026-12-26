//! This PC's copy of the shared logins and the newer copy another PC sent, both sealed with the
//! key the keychain keeps.

use dotori_connectors::versioned::immediate;
use dotori_mcp::browser::LoginCopy;
use dotori_mcp::browser::Logins;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::keychain;
use crate::keychain::Key;

use super::PcStore;

const LOGINS_TAKEN: &str = "logins_taken_ms";

const OURS: &str = "ours";

const THEIRS: &str = "theirs";

impl Logins for PcStore {
    fn ours(&self) -> Option<LoginCopy> {
        let key = self.seal_key().ok()?;
        self.with(|connection| Self::login_copy(connection, &key, OURS))
            .ok()
            .flatten()
    }

    fn keep_ours(&self, copy: &LoginCopy) -> Result<(), String> {
        let key = self.seal_key()?;
        let sealed = sealed_copy(&key, OURS, copy)?;
        self.with(|connection| {
            immediate(connection, |connection| {
                let ours = Self::login_copy(connection, &key, OURS)?.map_or(0, |ours| ours.at);
                let taken = Self::logins_taken(connection)?;
                let at = copy.at.max(ours.max(taken).saturating_add(1));
                Self::put_login_copy(connection, OURS, at, &sealed)
            })
        })
    }

    fn newer(&self) -> Option<LoginCopy> {
        let key = self.seal_key().ok()?;
        self.with(|connection| {
            let ours = Self::login_copy(connection, &key, OURS)?.map_or(0, |ours| ours.at);
            let taken = Self::logins_taken(connection)?;
            Ok(Self::login_copy(connection, &key, THEIRS)?
                .filter(|theirs| theirs.at > ours.max(taken)))
        })
        .ok()
        .flatten()
    }

    fn taken(&self, at: i64) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let taken = Self::logins_taken(connection)?.max(at);
                connection.execute(
                    "INSERT INTO kept (key, value) VALUES (?1, ?2) \
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    params![LOGINS_TAKEN, taken.to_string()],
                )?;
                connection.execute(
                    "DELETE FROM logins WHERE side = ?1 AND made_ms <= ?2",
                    params![THEIRS, taken],
                )?;
                Ok(())
            })
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Sealed {
    Whole {
        cookies: Secret<Vec<Value>>,
        stayed: Vec<String>,
    },
    Bare(Secret<Vec<Value>>),
}

fn sealed_copy(key: &Key, side: &str, copy: &LoginCopy) -> Result<Vec<u8>, String> {
    let whole = serde_json::to_vec(&Sealed::Whole {
        cookies: copy.cookies.clone(),
        stayed: copy.stayed.clone(),
    })
    .map_err(|error| error.to_string())?;
    keychain::seal(key, &sealed_name(side), &whole)
}

pub(super) fn sealed_name(side: &str) -> String {
    format!("logins {side}")
}

impl PcStore {
    fn login_copy(
        connection: &Connection,
        key: &Key,
        side: &str,
    ) -> rusqlite::Result<Option<LoginCopy>> {
        let found: Option<(i64, Vec<u8>)> = connection
            .query_row(
                "SELECT made_ms, sealed FROM logins WHERE side = ?1",
                [side],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(found.and_then(|(at, sealed)| {
            let opened = keychain::open(key, &sealed_name(side), &sealed).ok()?;
            let (cookies, stayed) = match serde_json::from_slice(&opened).ok()? {
                Sealed::Whole { cookies, stayed } => (cookies, stayed),
                Sealed::Bare(cookies) => (cookies, Vec::new()),
            };
            Some(LoginCopy {
                at,
                cookies,
                stayed,
            })
        }))
    }

    fn put_login_copy(
        connection: &Connection,
        side: &str,
        at: i64,
        sealed: &[u8],
    ) -> rusqlite::Result<()> {
        connection.execute(
            "INSERT INTO logins (side, made_ms, sealed) VALUES (?1, ?2, ?3) \
             ON CONFLICT (side) DO UPDATE SET made_ms = excluded.made_ms, \
             sealed = excluded.sealed",
            params![side, at, sealed],
        )?;
        Ok(())
    }

    fn logins_taken(connection: &Connection) -> rusqlite::Result<i64> {
        Ok(connection
            .query_row(
                "SELECT value FROM kept WHERE key = ?1",
                [LOGINS_TAKEN],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|taken| taken.parse().ok())
            .unwrap_or(0))
    }

    fn newest_at(connection: &Connection, key: &Key) -> rusqlite::Result<i64> {
        Ok([
            Self::login_copy(connection, key, OURS)?.map(|copy| copy.at),
            Self::login_copy(connection, key, THEIRS)?.map(|copy| copy.at),
            Some(Self::logins_taken(connection)?),
        ]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(0))
    }

    /// Keeps a copy of the browser's logins another PC sent, if it is newer than any copy here
    /// and any taken in before. Says whether it was.
    pub(crate) fn keep_theirs(&self, copy: &LoginCopy) -> Result<bool, String> {
        let key = self.seal_key()?;
        let sealed = sealed_copy(&key, THEIRS, copy)?;
        self.with(|connection| {
            immediate(connection, |connection| {
                let newest = Self::newest_at(connection, &key)?;
                if copy.at <= newest {
                    return Ok(false);
                }
                Self::put_login_copy(connection, THEIRS, copy.at, &sealed)?;
                Ok(true)
            })
        })
    }
}
