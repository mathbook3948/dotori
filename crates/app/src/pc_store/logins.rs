//! This PC's copy of the shared logins and the newer copy another PC sent.

use dotori_connectors::versioned::immediate;
use dotori_mcp::browser::LoginCopy;
use dotori_mcp::browser::Logins;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use super::PcStore;

const LOGINS_TAKEN: &str = "logins_taken_ms";

const OURS: &str = "ours";

const THEIRS: &str = "theirs";

impl Logins for PcStore {
    fn ours(&self) -> Option<LoginCopy> {
        self.with(|connection| Self::login_copy(connection, OURS))
            .ok()
            .flatten()
    }

    fn keep_ours(&self, copy: &LoginCopy) -> Result<(), String> {
        self.with(|connection| Self::put_login_copy(connection, OURS, copy))
    }

    fn newer(&self) -> Option<LoginCopy> {
        self.with(|connection| {
            let ours = Self::login_copy(connection, OURS)?.map_or(0, |ours| ours.at);
            let taken = Self::logins_taken(connection)?;
            Ok(Self::login_copy(connection, THEIRS)?.filter(|theirs| theirs.at > ours.max(taken)))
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

impl PcStore {
    fn login_copy(connection: &Connection, side: &str) -> rusqlite::Result<Option<LoginCopy>> {
        let found: Option<(i64, String)> = connection
            .query_row(
                "SELECT made_ms, cookies FROM logins WHERE side = ?1",
                [side],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        Ok(found.and_then(|(at, cookies)| {
            Some(LoginCopy {
                at,
                cookies: Secret::new(serde_json::from_str(&cookies).ok()?),
            })
        }))
    }

    fn put_login_copy(
        connection: &Connection,
        side: &str,
        copy: &LoginCopy,
    ) -> rusqlite::Result<()> {
        let cookies = serde_json::to_string(copy.cookies.expose())
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        connection.execute(
            "INSERT INTO logins (side, made_ms, cookies) VALUES (?1, ?2, ?3) \
             ON CONFLICT (side) DO UPDATE SET made_ms = excluded.made_ms, \
             cookies = excluded.cookies",
            params![side, copy.at, cookies],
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

    /// Keeps a copy of the browser's logins another PC sent, if it is newer than any copy here
    /// and any taken in before. Says whether it was.
    pub(crate) fn keep_theirs(&self, copy: &LoginCopy) -> Result<bool, String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                let newest = [
                    Self::login_copy(connection, OURS)?.map(|copy| copy.at),
                    Self::login_copy(connection, THEIRS)?.map(|copy| copy.at),
                    Some(Self::logins_taken(connection)?),
                ]
                .into_iter()
                .flatten()
                .max()
                .unwrap_or(0);
                if copy.at <= newest {
                    return Ok(false);
                }
                Self::put_login_copy(connection, THEIRS, copy)?;
                Ok(true)
            })
        })
    }
}
