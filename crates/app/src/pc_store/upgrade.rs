//! The steps that move a store an older dotori wrote to this format, inside the transaction that
//! marks it, so a step that fails leaves the store as it was.

use dotori_link::Identity;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::keychain;

use super::IDENTITY;
use super::PcStore;
use super::SCHEMA;
use super::logins::sealed_name;
use super::sealed;

const PEER_KEY: &str = "peer_key";

const RENAMED: [&str; 3] = ["peers", "removed_peers", "logins"];

impl PcStore {
    /// Format 1 to 2: the link key and the login copies move from plain text into values sealed
    /// with a key of this PC, each device in the book gets the time it was last heard, and a
    /// removed device keeps only its key.
    pub(super) fn sealed_from_format_1(&self, connection: &Connection) -> rusqlite::Result<()> {
        let identity: Option<String> = connection
            .query_row("SELECT value FROM kept WHERE key = ?1", [PEER_KEY], |row| {
                row.get(0)
            })
            .optional()?;
        let identity = identity.filter(|text| Identity::read(text).is_some());
        for table in RENAMED {
            connection.execute_batch(&format!("ALTER TABLE {table} RENAME TO old_{table}"))?;
        }
        connection.execute_batch(SCHEMA)?;
        connection.execute_batch(
            "INSERT INTO peers (key, device, name, address, since_ms, heard_ms) \
             SELECT key, device, name, address, since_ms, since_ms FROM old_peers; \
             INSERT INTO removed_peers (key) SELECT key FROM old_removed_peers;",
        )?;
        let logins = {
            let mut select = connection.prepare("SELECT side, made_ms, cookies FROM old_logins")?;
            select
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        if identity.is_some() || !logins.is_empty() {
            let (key, id) = self.new_seal().map_err(failed)?;
            sealed::mark(connection, &sealed::check(&key).map_err(failed)?, id)?;
            if let Some(identity) = identity {
                let kept = keychain::seal(&key, IDENTITY, identity.as_bytes()).map_err(failed)?;
                connection.execute(
                    "INSERT INTO sealed (name, sealed) VALUES (?1, ?2)",
                    params![IDENTITY, kept],
                )?;
            }
            for (side, made_ms, cookies) in logins {
                let kept = keychain::seal(&key, &sealed_name(&side), cookies.as_bytes())
                    .map_err(failed)?;
                connection.execute(
                    "INSERT INTO logins (side, made_ms, sealed) VALUES (?1, ?2, ?3)",
                    params![side, made_ms, kept],
                )?;
            }
        }
        connection.execute("DELETE FROM kept WHERE key = ?1", [PEER_KEY])?;
        for table in RENAMED {
            connection.execute_batch(&format!("DROP TABLE old_{table}"))?;
        }
        Ok(())
    }
}

fn failed(error: String) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(error.into())
}
