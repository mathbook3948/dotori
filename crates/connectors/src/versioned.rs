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
pub fn open(path: &Path, schema: &str, version: i64) -> Result<Connection, String> {
    upgrading(path, schema, version, |_, _| Ok(()))
}

/// Opens the SQLite file at `path` as [`open`] does, and brings a file in an older format to
/// `version` with `upgrade`, which gets the format the file had: 0 for a new file or one from
/// before formats were marked. Raising a version needs its upgrade first. A file already in
/// `version` is only read, so opening it never waits on another process's write.
///
/// `schema` only makes what is missing, so a table an older file already has keeps its old
/// columns unless `upgrade` changes them. The upgrade is undone unless the file then has the
/// same tables, columns, keys, indexes and triggers as a new file made with `schema`.
pub fn upgrading(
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
                same_shape(connection, schema)?;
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

/// An error that stops an upgrade with `message`, which the caller sees after the file's path.
pub fn refusal(message: String) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
        Some(message),
    )
}

fn same_shape(connection: &Connection, schema: &str) -> rusqlite::Result<()> {
    let fresh = Connection::open_in_memory()?;
    fresh.execute_batch(schema)?;
    let want = shape(&fresh)?;
    let have = shape(connection)?;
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
        "the upgrade left a shape a new file does not have; missing [{}], extra [{}]",
        missing.join("; "),
        extra.join("; ")
    )))
}

fn shape(connection: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut lines = Vec::new();
    let objects: Vec<(String, String, Option<String>)> = connection
        .prepare(
            "SELECT type, name, sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
             ORDER BY type, name",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (kind, name, sql) in objects {
        if kind != "table" {
            let sql = sql.unwrap_or_default();
            lines.push(format!(
                "{kind} {name}: {}",
                sql.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
            continue;
        }
        let (without_rowid, strict): (bool, bool) = connection.query_row(
            "SELECT wr, strict FROM pragma_table_list WHERE schema = 'main' AND name = ?1",
            [&name],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        lines.push(format!(
            "table {name} without_rowid={without_rowid} strict={strict}"
        ));
        let columns: Vec<String> = connection
            .prepare(
                "SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_info(?1) ORDER BY cid",
            )?
            .query_map([&name], |row| {
                Ok(format!(
                    "column {name}.{}: {} notnull={} default={:?} pk={}",
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        lines.extend(columns);
        let mut keys: Vec<String> = connection
            .prepare(
                "SELECT list.origin, list.\"unique\", list.partial, \
                 (SELECT group_concat(info.name, ',') FROM pragma_index_info(list.name) AS info) \
                 FROM pragma_index_list(?1) AS list WHERE list.origin != 'c'",
            )?
            .query_map([&name], |row| {
                Ok(format!(
                    "key {name}: origin={} unique={} partial={} on={}",
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        keys.sort();
        lines.extend(keys);
    }
    Ok(lines)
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
