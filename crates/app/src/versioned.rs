//! Opening one of the app's own SQLite files in the format this dotori writes, and changing it
//! while other dotori processes use it too.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::OptionalExtension;

const BUSY: Duration = Duration::from_secs(5);

/// Opens the SQLite file at `path`, makes its tables with `schema`, and marks the file with
/// `version` in `PRAGMA user_version`. A file a newer dotori wrote is refused. A file from before
/// formats were marked holds the first format. While another process writes, the connection
/// waits a few seconds rather than failing.
pub(crate) fn open(path: &Path, schema: &str, version: i64) -> Result<Connection, String> {
    upgrading(path, schema, version, |_, _| Ok(()))
}

/// Opens the SQLite file at `path` as [`open`] does, and brings a file in an older format to
/// `version` with `upgrade`, which gets the format the file had: 0 for a new file or one from
/// before formats were marked. Raising a version needs its upgrade first. A file already in
/// `version` is only read, so opening it never waits on another process's write.
pub(crate) fn upgrading(
    path: &Path,
    schema: &str,
    version: i64,
    upgrade: impl FnOnce(&Connection, i64) -> rusqlite::Result<()>,
) -> Result<Connection, String> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let fail = |error: rusqlite::Error| format!("{}: {error}", path.display());
    let connection = Connection::open(path).map_err(fail)?;
    connection.busy_timeout(BUSY).map_err(fail)?;
    let mut found = kept_version(&connection).map_err(fail)?;
    if found < version {
        found = immediate(&connection, |connection| {
            let found = kept_version(connection)?;
            if found < version {
                connection.execute_batch(schema)?;
                upgrade(connection, found)?;
                connection.pragma_update(None, "user_version", version)?;
            }
            Ok(found)
        })
        .map_err(fail)?;
    }
    if found > version {
        return Err(format!(
            "{} is from a newer dotori (format {found})",
            path.display()
        ));
    }
    Ok(connection)
}

fn kept_version(connection: &Connection) -> rusqlite::Result<i64> {
    connection.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// Runs `work` in a transaction that keeps every other writer out from its start, and undoes
/// all of it when `work` fails.
pub(crate) fn immediate<T>(
    connection: &Connection,
    work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> rusqlite::Result<T> {
    connection.execute_batch("BEGIN IMMEDIATE")?;
    match work(connection) {
        Ok(done) => {
            connection.execute_batch("COMMIT")?;
            Ok(done)
        }
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}

/// Counts one more change in the file's `meta`, which [`changes`] reads.
pub(crate) fn bump(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO meta (key, value) VALUES ('changes', 1) \
         ON CONFLICT (key) DO UPDATE SET value = meta.value + 1",
        [],
    )?;
    Ok(())
}

/// How many changes [`bump`] counted in the file, 0 before the first.
pub(crate) fn changes(connection: &Connection) -> rusqlite::Result<i64> {
    Ok(connection
        .query_row("SELECT value FROM meta WHERE key = 'changes'", [], |row| {
            row.get(0)
        })
        .optional()?
        .unwrap_or(0))
}

#[cfg(test)]
#[path = "versioned.test.rs"]
mod tests;
