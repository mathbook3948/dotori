//! Opening one of the app's own SQLite files in the format this dotori writes, and changing it
//! while other dotori processes use it too.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::OptionalExtension;

const BUSY: Duration = Duration::from_secs(5);

/// Opens the SQLite file at `path`, makes its tables with `schema`, and marks the file with
/// `version` in `PRAGMA user_version`. A file a newer dotori wrote is refused. A file from before
/// formats were marked holds the first format. Raising a version needs its upgrade here first.
/// While another process writes, the connection waits a few seconds rather than failing.
pub(crate) fn open(path: &Path, schema: &str, version: i64) -> Result<Connection, String> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let fail = |error: rusqlite::Error| format!("{}: {error}", path.display());
    let connection = Connection::open(path).map_err(fail)?;
    connection.busy_timeout(BUSY).map_err(fail)?;
    let found: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(fail)?;
    if found > version {
        return Err(format!(
            "{} is from a newer dotori (format {found})",
            path.display()
        ));
    }
    connection.execute_batch(schema).map_err(fail)?;
    if found != version {
        connection
            .pragma_update(None, "user_version", version)
            .map_err(fail)?;
    }
    Ok(connection)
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
