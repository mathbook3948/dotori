//! Opening one of the app's own SQLite files in the format this dotori writes, and changing it
//! while other dotori processes use it too.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::hooks::Action;

const BUSY: Duration = Duration::from_secs(5);
const NEW: i64 = 0;

/// One step that moves a file from the format before it to the next, run in the transaction
/// that marks the file with the next format.
pub type Upgrade<'a> = &'a dyn Fn(&Connection) -> rusqlite::Result<()>;

/// The format a file is in when it went through every step of `upgrades`: the first format is 1,
/// and each step adds one, so a format can only grow with the step that reaches it.
pub fn format(upgrades: &[Upgrade<'_>]) -> i64 {
    i64::try_from(upgrades.len()).map_or(i64::MAX, |steps| steps.saturating_add(1))
}

/// Opens the SQLite file at `path`, sets the connection up with `pragmas`, and on a new file
/// makes its tables with `schema` and marks it with the format [`format`] gives for `upgrades`.
/// A new file is made beside `path`, flushed to the disk and moved there whole unless another
/// process put its own there first, so no process sees a file half made or waits for one to be
/// made. The tables are made at `path` itself only on a disk without such a move, in an empty
/// file, or where a removed file left its journal or WAL, which SQLite would play into a file
/// moved in beside it. Only the user can read a file made here.
/// A file in an older format is moved to it through the steps it has not had yet, then `schema`
/// adds the tables it lacks, all in one transaction, so a failed step leaves the file as it was.
/// A file in a newer format, or with tables but no format, is refused. A file already in the
/// format is only read, so opening it never waits on another process's write. While another
/// process writes, the connection waits a few seconds rather than failing. Every file is kept in
/// WAL mode, so a write appends to one log instead of making and removing a journal file, and a
/// read never waits on it. A commit is flushed to the disk at the next checkpoint rather than at
/// once, unless `pragmas` say otherwise: a crash of dotori loses nothing, and a power cut can
/// lose only the last writes.
pub fn open(
    path: &Path,
    pragmas: &str,
    schema: &str,
    upgrades: &[Upgrade<'_>],
) -> Result<Connection, String> {
    let version = format(upgrades);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    if !path.exists() && !left_a_log(path) {
        publish(path, pragmas, schema, version)
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    there(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let fail = |error: rusqlite::Error| format!("{}: {error}", path.display());
    let connection = Connection::open(path).map_err(fail)?;
    connection.busy_timeout(BUSY).map_err(fail)?;
    let (found, tables) = kept_state(&connection).map_err(fail)?;
    if found == NEW && tables {
        return Err(format!(
            "{} holds tables but no format, so this dotori does not read it",
            path.display()
        ));
    }
    if found < NEW {
        return Err(format!(
            "{} is marked with format {found}, which no dotori writes",
            path.display()
        ));
    }
    if found > version {
        return Err(format!(
            "{} was written by a newer dotori (format {found}, this one reads up to {version})",
            path.display()
        ));
    }
    in_wal(&connection).map_err(fail)?;
    connection
        .execute_batch("PRAGMA synchronous = NORMAL")
        .map_err(fail)?;
    connection.execute_batch(pragmas).map_err(fail)?;
    if found == version {
        return Ok(connection);
    }
    let made = immediate(&connection, |connection| {
        let found = kept_version(connection)?;
        if found == version {
            return Ok(found);
        }
        if found == NEW {
            if has_tables(connection)? {
                return Ok(found);
            }
        } else if found > version {
            return Ok(found);
        } else {
            for step in upgrades
                .iter()
                .skip(usize::try_from(found - 1).unwrap_or(usize::MAX))
            {
                step(connection)?;
            }
        }
        connection.execute_batch(schema)?;
        connection.pragma_update(None, "user_version", version)?;
        Ok(version)
    })
    .map_err(fail)?;
    if made != version {
        return Err(format!(
            "{} was changed by another program as it was opened (format {made})",
            path.display()
        ));
    }
    Ok(connection)
}

fn there(path: &Path) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(drop)
}

fn left_a_log(path: &Path) -> bool {
    ["-journal", "-wal"].iter().any(|end| {
        let mut log = path.as_os_str().to_owned();
        log.push(end);
        Path::new(&log).exists()
    })
}

fn publish(
    path: &Path,
    pragmas: &str,
    schema: &str,
    version: i64,
) -> Result<(), Box<dyn std::error::Error>> {
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".new-");
    let draft = tempfile::Builder::new()
        .prefix(&name)
        .tempfile_in(folder)?
        .into_temp_path();
    let connection = Connection::open(&draft)?;
    connection.execute_batch(pragmas)?;
    connection.execute_batch("PRAGMA synchronous = OFF")?;
    connection.execute_batch(schema)?;
    connection.pragma_update(None, "user_version", version)?;
    in_wal(&connection)?;
    connection.close().map_err(|(_, error)| error)?;
    std::fs::OpenOptions::new()
        .write(true)
        .open(&draft)?
        .sync_all()?;
    let _ = draft.persist_noclobber(path);
    Ok(())
}

fn has_tables(connection: &Connection) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'table')",
        [],
        |row| row.get(0),
    )
}

/// A connection to a file that overwrites what it removes, with `secure_delete`. After a write it
/// moves the WAL into the file and cuts it to nothing, so a value the write removed or replaced
/// is left in neither. Only a write to nothing but tables named as `plain`, which hold no secret,
/// goes without. When another process holds the WAL open, it tries again after the next work.
#[derive(Debug)]
pub struct Scrubbing {
    connection: Connection,
    plain_rows: Arc<AtomicU64>,
    pending: bool,
}

impl Scrubbing {
    /// Scrubs `connection` after every write, except those to the tables of `plain`. SQLite tells
    /// which table each row it writes is in, and a change it does not tell of counts as one to a
    /// table that is not plain, so no write has to ask for a scrub and none can go without one.
    pub fn new(
        mut connection: Connection,
        plain: &'static [&'static str],
    ) -> rusqlite::Result<Self> {
        let plain_rows = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&plain_rows);
        connection.update_hook(Some(move |_: Action, _: &str, table: &str, _: i64| {
            if plain.contains(&table) {
                count.fetch_add(1, Ordering::Relaxed);
            }
        }))?;
        Ok(Self {
            connection,
            plain_rows,
            pending: true,
        })
    }

    /// Runs `work` on the connection, then scrubs the WAL if `work` changed more than plain
    /// tables, even when it failed, or an earlier scrub could not finish. The first work also
    /// scrubs what an earlier process may have left. A scrub that fails stays pending and never
    /// turns committed work into an error.
    pub fn run<T>(
        &mut self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        let written = self.connection.total_changes();
        let plain = self.plain_rows.load(Ordering::Relaxed);
        let done = work(&self.connection);
        let written = self.connection.total_changes() - written;
        let plain = self.plain_rows.load(Ordering::Relaxed) - plain;
        if self.pending || written != plain {
            let busy = self
                .connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    row.get::<_, i64>(0)
                });
            self.pending = !matches!(busy, Ok(0));
        }
        done
    }

    /// Whether the last scrub could not finish and waits for the next work.
    pub fn pending(&self) -> bool {
        self.pending
    }
}

fn in_wal(connection: &Connection) -> rusqlite::Result<()> {
    let until = Instant::now() + BUSY;
    loop {
        match connection.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())) {
            Err(rusqlite::Error::SqliteFailure(failure, _))
                if failure.code == rusqlite::ErrorCode::DatabaseBusy && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

fn kept_state(connection: &Connection) -> rusqlite::Result<(i64, bool)> {
    let reading = connection.unchecked_transaction()?;
    let tables = has_tables(&reading)?;
    let found = kept_version(&reading)?;
    reading.commit()?;
    Ok((found, tables))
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

/// Checks the formats of one kind of file against the schemas `folder` keeps of each, as
/// `1.sql`, `2.sql` and on: the newest must be `schema`, and a file made with any older one,
/// opened with `schema` and `upgrades`, must end up with the same tables, columns and indexes as
/// a new file. So a change to the tables fails until it comes as a new format with its step.
pub fn frozen(folder: &Path, schema: &str, upgrades: &[Upgrade<'_>]) -> Result<(), String> {
    let version = format(upgrades);
    let kept = |at: i64| std::fs::read_to_string(folder.join(format!("{at}.sql"))).ok();
    if kept(version.saturating_add(1)).is_some() {
        return Err(format!(
            "{} keeps a format past {version}, which has no step that reaches it",
            folder.display()
        ));
    }
    if kept(version).as_deref().map(str::trim) != Some(schema.trim()) {
        return Err(format!(
            "the schema is not {}/{version}.sql: a change to the tables is a new format, with a \
             step from format {version} in its upgrades and its schema kept as {}.sql",
            folder.display(),
            version.saturating_add(1)
        ));
    }
    let scratch =
        std::env::temp_dir().join(format!("dotori-frozen-{}-{}", std::process::id(), new_id()));
    std::fs::create_dir_all(&scratch).map_err(|error| error.to_string())?;
    let checked = moved_alike(folder, &scratch, schema, upgrades);
    let _ = std::fs::remove_dir_all(&scratch);
    checked
}

fn moved_alike(
    folder: &Path,
    scratch: &Path,
    schema: &str,
    upgrades: &[Upgrade<'_>],
) -> Result<(), String> {
    let kept = |at: i64| std::fs::read_to_string(folder.join(format!("{at}.sql"))).ok();
    let version = format(upgrades);
    let fresh = open(&scratch.join("new.sqlite3"), "", schema, upgrades)?;
    let wanted = shape(&fresh).map_err(|error| error.to_string())?;
    for at in 1..version {
        let old = kept(at).ok_or_else(|| format!("{}/{at}.sql is missing", folder.display()))?;
        let path = scratch.join(format!("{at}.sqlite3"));
        let made = Connection::open(&path).map_err(|error| error.to_string())?;
        made.execute_batch(&old)
            .and_then(|()| made.pragma_update(None, "user_version", at))
            .map_err(|error| format!("{}/{at}.sql: {error}", folder.display()))?;
        drop(made);
        let moved = open(&path, "", schema, upgrades)?;
        let found = shape(&moved).map_err(|error| error.to_string())?;
        if found != wanted {
            return Err(format!(
                "a file in format {at} does not end up as a new one: {found:?} against {wanted:?}"
            ));
        }
    }
    Ok(())
}

fn new_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn shape(connection: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut names = connection
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")?;
    let found = names
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut shape = Vec::new();
    for (kind, name, table, sql) in found {
        let pragma = match kind.as_str() {
            "table" => "SELECT name, type, \"notnull\", dflt_value, pk FROM pragma_table_xinfo(?1)",
            "index" => "SELECT name, '', 0, NULL, seqno FROM pragma_index_xinfo(?1)",
            _ => "SELECT NULL, '', 0, NULL, 0 WHERE ?1 IS NULL",
        };
        let mut columns = connection.prepare(pragma)?;
        let columns = columns
            .query_map([&name], |row| {
                Ok(format!(
                    "{}:{}:{}:{}:{}",
                    row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    row.get::<_, i64>(4)?
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let sql = sql.as_deref().map(written).unwrap_or_default();
        shape.push(format!(
            "{kind} {name} on {table}: {} [{sql}]",
            columns.join(", ")
        ));
    }
    Ok(shape)
}

fn written(sql: &str) -> String {
    let words = sql
        .replace('"', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut text = words.replace("IF NOT EXISTS ", "");
    for mark in ["(", ")", ","] {
        text = text
            .replace(&format!(" {mark}"), mark)
            .replace(&format!("{mark} "), mark);
    }
    text
}

#[cfg(test)]
#[path = "versioned.test.rs"]
mod tests;
