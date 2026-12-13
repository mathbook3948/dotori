//! Opening one of the app's own SQLite files in the format this dotori writes, and changing it
//! while other dotori processes use it too.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::OptionalExtension;

const BUSY: Duration = Duration::from_secs(5);

/// Opens the SQLite file at `path`, sets the connection up with `pragmas`, makes its tables with
/// `schema`, and marks the file with `version` in `PRAGMA user_version`. A file a newer dotori
/// wrote is refused. A file from before formats were marked holds the first format. While another
/// process writes, the connection waits a few seconds rather than failing. Every file is kept in
/// WAL mode, so a write appends to one log instead of making and removing a journal file, and a
/// read never waits on it. A commit is flushed to the disk at the next checkpoint rather than at
/// once, unless `pragmas` say otherwise: a crash of dotori loses nothing, and a power cut can lose
/// only the last writes.
pub fn open(path: &Path, pragmas: &str, schema: &str, version: i64) -> Result<Connection, String> {
    upgrading(path, pragmas, schema, version, |_, _| Ok(()))
}

/// Opens the SQLite file at `path` as [`open`] does, and brings a file in an older format to
/// `version` with `upgrade`, which gets the format the file had: 0 for a new file or one from
/// before formats were marked. Raising a version needs its upgrade first. A file already in
/// `version` is only read, so opening it never waits on another process's write. `pragmas` are
/// set before the upgrade, so it already runs with them.
///
/// `schema` only makes what is missing, so a table an older file already has keeps its old
/// definition unless `upgrade` changes it. Triggers and indexes are made again from `schema`
/// after `upgrade`. The upgrade is undone unless every table then has the definition a new file
/// made with `schema` has, apart from case, spacing and quoting.
pub fn upgrading(
    path: &Path,
    pragmas: &str,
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
    connection
        .query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
        .map_err(fail)?;
    connection
        .execute_batch("PRAGMA synchronous = NORMAL")
        .map_err(fail)?;
    connection.execute_batch(pragmas).map_err(fail)?;
    let mut found = kept_version(&connection).map_err(fail)?;
    if found < version {
        found = immediate(&connection, |connection| {
            let found = kept_version(connection)?;
            if found < version {
                connection.execute_batch(schema)?;
                upgrade(connection, found)?;
                remake_derived(connection, schema)?;
                same_tables(connection, schema)?;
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

/// An error that stops an upgrade with `message`, which the caller sees after the file's path.
pub fn refusal(message: String) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
        Some(message),
    )
}

fn remake_derived(connection: &Connection, schema: &str) -> rusqlite::Result<()> {
    let derived: Vec<(String, String)> = connection
        .prepare(
            "SELECT type, name FROM sqlite_schema \
             WHERE type IN ('trigger', 'index') AND sql IS NOT NULL",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (kind, name) in derived {
        let name = name.replace('"', "\"\"");
        connection.execute_batch(&format!("DROP {kind} \"{name}\""))?;
    }
    connection.execute_batch(schema)
}

fn same_tables(connection: &Connection, schema: &str) -> rusqlite::Result<()> {
    let fresh = Connection::open_in_memory()?;
    fresh.execute_batch(schema)?;
    let want = tables(&fresh)?;
    let have = tables(connection)?;
    if have == want {
        return Ok(());
    }
    let missing: Vec<&str> = want
        .iter()
        .filter(|line| !have.contains(line))
        .map(String::as_str)
        .collect();
    let extra: Vec<&str> = have
        .iter()
        .filter(|line| !want.contains(line))
        .map(String::as_str)
        .collect();
    Err(refusal(format!(
        "the upgrade left tables a new file does not have; missing [{}], extra [{}]",
        missing.join("; "),
        extra.join("; ")
    )))
}

fn tables(connection: &Connection) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare(
            "SELECT sql FROM sqlite_schema \
             WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY name",
        )?
        .query_map([], |row| Ok(plain(&row.get::<_, String>(0)?)))?
        .collect()
}

fn plain(sql: &str) -> String {
    let mut words = Vec::new();
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let close = match c {
            '\'' => Some('\''),
            '"' => Some('"'),
            '`' => Some('`'),
            '[' => Some(']'),
            _ => None,
        };
        if let Some(close) = close {
            let mut word = String::new();
            while let Some(next) = chars.next() {
                if next == close {
                    if chars.peek() == Some(&close) {
                        chars.next();
                        word.push(close);
                        continue;
                    }
                    break;
                }
                word.push(next);
            }
            words.push(if c == '\'' {
                format!("'{}'", word.replace('\'', "''"))
            } else {
                word.to_lowercase()
            });
        } else if c.is_alphanumeric() || c == '_' {
            let mut word = c.to_lowercase().to_string();
            while let Some(&next) = chars.peek() {
                if !(next.is_alphanumeric() || next == '_') {
                    break;
                }
                word.extend(next.to_lowercase());
                chars.next();
            }
            words.push(word);
        } else {
            words.push(c.to_string());
        }
    }
    words.join(" ")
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
