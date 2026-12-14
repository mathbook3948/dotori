//! Opening one of the app's own SQLite files in the format this dotori writes, and changing it
//! while other dotori processes use it too.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::OptionalExtension;

const BUSY: Duration = Duration::from_secs(5);
const NEW: i64 = 0;

/// Opens the SQLite file at `path`, sets the connection up with `pragmas`, and on a new file
/// makes its tables with `schema` and marks it with `version` in `PRAGMA user_version`. A file in
/// any other format is refused, older or newer. A file already in `version` is only read, so
/// opening it never waits on another process's write. While another process writes, the
/// connection waits a few seconds rather than failing. Every file is kept in WAL mode, so a write
/// appends to one log instead of making and removing a journal file, and a read never waits on
/// it. A commit is flushed to the disk at the next checkpoint rather than at once, unless
/// `pragmas` say otherwise: a crash of dotori loses nothing, and a power cut can lose only the
/// last writes.
pub fn open(path: &Path, pragmas: &str, schema: &str, version: i64) -> Result<Connection, String> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let fail = |error: rusqlite::Error| format!("{}: {error}", path.display());
    let connection = Connection::open(path).map_err(fail)?;
    connection.busy_timeout(BUSY).map_err(fail)?;
    let found = kept_version(&connection).map_err(fail)?;
    if found == NEW && has_tables(&connection).map_err(fail)? {
        return Err(format!(
            "{} holds tables but no format, so this dotori does not read it",
            path.display()
        ));
    }
    if found != NEW && found != version {
        return Err(format!(
            "{} is in format {found}, and this dotori reads only format {version}",
            path.display()
        ));
    }
    connection
        .query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
        .map_err(fail)?;
    connection
        .execute_batch("PRAGMA synchronous = NORMAL")
        .map_err(fail)?;
    connection.execute_batch(pragmas).map_err(fail)?;
    if found == NEW {
        let made = immediate(&connection, |connection| {
            let found = kept_version(connection)?;
            if found == NEW && !has_tables(connection)? {
                connection.execute_batch(schema)?;
                connection.pragma_update(None, "user_version", version)?;
                return Ok(version);
            }
            Ok(found)
        })
        .map_err(fail)?;
        if made != version {
            return Err(format!(
                "{} was changed by another program as it was opened (format {made})",
                path.display()
            ));
        }
    }
    Ok(connection)
}

fn has_tables(connection: &Connection) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table')",
        [],
        |row| row.get(0),
    )
}

/// A connection to a file that overwrites what it removes, with `secure_delete`. After any
/// work that changed the file it moves the WAL into the file and cuts it to nothing, so a value
/// a write removed or replaced is left in neither. When another process holds the WAL open, it
/// tries again after the next work.
#[derive(Debug)]
pub struct Scrubbing {
    connection: Connection,
    pending: bool,
}

impl Scrubbing {
    pub fn new(connection: Connection) -> Self {
        Self {
            connection,
            pending: true,
        }
    }

    /// Runs `work` on the connection, then scrubs the WAL if `work` changed the file or an
    /// earlier scrub could not finish. The first work also scrubs what an earlier process may
    /// have left. A scrub that fails stays pending and never turns committed work into an error.
    pub fn run<T>(
        &mut self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        let before = self.connection.total_changes();
        let done = work(&self.connection)?;
        if self.pending || self.connection.total_changes() != before {
            let busy = self
                .connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    row.get::<_, i64>(0)
                });
            self.pending = !matches!(busy, Ok(0));
        }
        Ok(done)
    }

    /// Whether the last scrub could not finish and waits for the next work.
    pub fn pending(&self) -> bool {
        self.pending
    }
}

fn kept_version(connection: &Connection) -> rusqlite::Result<i64> {
    connection.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// Runs `work` in a transaction that keeps every other writer out from its start, and undoes
/// all of it when `work` fails.
pub fn immediate<T>(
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
pub fn bump(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO meta (key, value) VALUES ('changes', 1) \
         ON CONFLICT (key) DO UPDATE SET value = meta.value + 1",
        [],
    )?;
    Ok(())
}

/// How many changes [`bump`] counted in the file, 0 before the first.
pub fn changes(connection: &Connection) -> rusqlite::Result<i64> {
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
