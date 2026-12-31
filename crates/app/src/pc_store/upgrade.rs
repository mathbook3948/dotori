//! The steps that move a store an older dotori wrote to this format, inside the transaction that
//! marks it, so a step that fails leaves the store as it was.

use dotori_link::Identity;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use dotori_connectors::versioned::Upgrade;

use crate::keychain;
use crate::keychain::Key;

use super::IDENTITY;
use super::PcStore;
use super::sealed;

const PEER_KEY: &str = "peer_key";

const BUSY: std::time::Duration = std::time::Duration::from_secs(5);

const FORMAT_2: &str = include_str!("../../formats/pc_store/2.sql");
const FORMAT_3: &str = include_str!("../../formats/pc_store/3.sql");
const FORMAT_4: &str = include_str!("../../formats/pc_store/4.sql");
const FORMAT_5: &str = include_str!("../../formats/pc_store/5.sql");
const FORMAT_6: &str = include_str!("../../formats/pc_store/6.sql");

/// The key a store moved from format 1 is sealed with, and its id in the keychain, made before
/// the move so that no process waits on the keychain while it holds the store.
pub(super) type Sealing = (Key, Option<i64>);

fn job_moves_from_format_2(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(FORMAT_3)
}

const LOGINS_OF_THEIR_OWN: &str = "
INSERT INTO kept (key, value) SELECT 'copied_logins', made_ms FROM logins
    WHERE side = 'theirs'
    AND made_ms > COALESCE((SELECT made_ms FROM logins WHERE side = 'ours'), 0);
INSERT INTO sealed (name, sealed) SELECT 'logins ours', sealed FROM logins
    WHERE side = 'ours' AND NOT EXISTS (SELECT 1 FROM kept WHERE key = 'copied_logins');
INSERT INTO kept (key, value) SELECT 'logins_ours_ms', made_ms FROM logins
    WHERE side = 'ours' AND NOT EXISTS (SELECT 1 FROM kept WHERE key = 'copied_logins');
DROP TABLE logins;
DELETE FROM kept WHERE key = 'logins_taken_ms';
DELETE FROM jobs WHERE name = 'linked';
UPDATE jobs SET name = 'refresh' WHERE name = 'browser';
";

const RENAMED: [&str; 3] = ["peers", "removed_peers", "logins"];

impl PcStore {
    /// Runs `then` with the steps that move this store from each older format, the format 1 step
    /// sealing with `sealing`.
    pub(super) fn with_steps<T>(
        &self,
        sealing: Option<&Sealing>,
        then: impl FnOnce(&[Upgrade<'_>]) -> T,
    ) -> T {
        let from_1 = |connection: &Connection| sealed_from_format_1(connection, sealing);
        then(&[
            &from_1,
            &job_moves_from_format_2,
            &seats_with_when_they_were_said,
            &logins_of_each_pcs_own_browser,
            &sites_by_host,
        ])
    }

    /// The key to seal the store with when it is still in format 1 and holds something to seal,
    /// made while this process holds the lock that only one process at a time makes a key under,
    /// which stays held until the store is open. A store in any other format, or one with
    /// nothing to seal, needs none.
    pub(super) fn sealing_for_format_1(&self) -> Result<Option<(Sealing, std::fs::File)>, String> {
        if !secrets_in_format_1(&self.path)? {
            return Ok(None);
        }
        let lock = keychain::lock(&self.lock_file)?;
        if !secrets_in_format_1(&self.path)? {
            return Ok(None);
        }
        Ok(Some((self.new_seal()?, lock)))
    }
}

/// Takes away the key made for a move that did not go through, so no failed start leaves a key
/// behind in the keychain.
pub(super) fn unused((_, id): &Sealing) {
    if let Some(id) = id {
        keychain::forget_keychain(&sealed::account(*id));
    }
}

fn secrets_in_format_1(path: &std::path::Path) -> Result<bool, String> {
    if !path.exists() {
        return Ok(false);
    }
    let fail = |error: rusqlite::Error| format!("{}: {error}", path.display());
    let connection = Connection::open(path).map_err(fail)?;
    connection.busy_timeout(BUSY).map_err(fail)?;
    let format: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(fail)?;
    if format != 1 {
        return Ok(false);
    }
    Ok(identity_in_format_1(&connection).map_err(fail)?.is_some()
        || connection
            .query_row("SELECT EXISTS (SELECT 1 FROM logins)", [], |row| row.get(0))
            .map_err(fail)?)
}

fn identity_in_format_1(connection: &Connection) -> rusqlite::Result<Option<String>> {
    let identity: Option<String> = connection
        .query_row("SELECT value FROM kept WHERE key = ?1", [PEER_KEY], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(identity.filter(|text| Identity::read(text).is_some()))
}

fn sealed_from_format_1(
    connection: &Connection,
    sealing: Option<&Sealing>,
) -> rusqlite::Result<()> {
    let identity = identity_in_format_1(connection)?;
    for table in RENAMED {
        connection.execute_batch(&format!("ALTER TABLE {table} RENAME TO old_{table}"))?;
    }
    connection.execute_batch(FORMAT_2)?;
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
        let (key, id) =
            sealing.ok_or_else(|| failed(String::from("no key to seal the store with")))?;
        sealed::mark(connection, &sealed::check(key).map_err(failed)?, *id)?;
        if let Some(identity) = identity {
            let kept = keychain::seal(key, IDENTITY, identity.as_bytes()).map_err(failed)?;
            connection.execute(
                "INSERT INTO sealed (name, sealed) VALUES (?1, ?2)",
                params![IDENTITY, kept],
            )?;
        }
        for (side, made_ms, cookies) in logins {
            let kept = keychain::seal(key, &format!("logins {side}"), cookies.as_bytes())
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

fn seats_with_when_they_were_said(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch("ALTER TABLE push_seats RENAME TO old_push_seats")?;
    connection.execute_batch(FORMAT_4)?;
    connection.execute_batch(
        "INSERT INTO push_seats (phone, said_ms, address, seal, pusher) \
             SELECT phone, 0, address, seal, pusher FROM old_push_seats; \
             DROP TABLE old_push_seats;",
    )
}

fn logins_of_each_pcs_own_browser(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(LOGINS_OF_THEIR_OWN)
}

fn sites_by_host(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch(FORMAT_5)?;
    connection.execute_batch("ALTER TABLE site_browsers RENAME TO old_site_browsers")?;
    connection.execute_batch(FORMAT_6)?;
    connection.execute_batch(
        "INSERT INTO site_browsers (site, host, pc, opened_ms, logged_in_ms) \
             SELECT site, '', pc, opened_ms, logged_in_ms FROM old_site_browsers; \
             DROP TABLE old_site_browsers;",
    )
}

fn failed(error: String) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(error.into())
}
