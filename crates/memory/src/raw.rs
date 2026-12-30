//! Reading the raw record, one SQLite file per year, which memory never writes.

use std::path::Path;
use std::path::PathBuf;

use rusqlite::Connection;
use rusqlite::OpenFlags;
use rusqlite::params;

/// The searchable columns of one raw record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RawRecord {
    pub(crate) id: String,
    pub(crate) at_ms: i64,
    pub(crate) kind: String,
    pub(crate) channel: Option<String>,
    pub(crate) place: Option<String>,
    pub(crate) sender_name: Option<String>,
    pub(crate) role: Option<String>,
    pub(crate) text: Option<String>,
    /// The PC the owner typed a message on, for a message from a chat window.
    pub(crate) pc: Option<String>,
    /// The channel dotori keeps apart that it belongs to, or none for the main conversation.
    pub(crate) topic: Option<String>,
}

/// Every year file of the record folder, oldest first, opened only to read.
pub(crate) fn years(folder: &Path) -> rusqlite::Result<Vec<(String, Connection)>> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Ok(Vec::new());
    };
    let mut years: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".sqlite3"))
                .is_some_and(|stem| stem.len() == 4 && stem.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    years.sort();
    years
        .iter()
        .map(|path| {
            let year = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_owned();
            Ok((
                year,
                Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
            ))
        })
        .collect()
}

/// The next `count` records that arrived in `year` after its `arrived` seq, with their seq.
pub(crate) fn arrived_after(
    year: &Connection,
    arrived: i64,
    count: i64,
) -> rusqlite::Result<Vec<(i64, RawRecord)>> {
    let found = year.prepare(
        "SELECT a.seq, r.id, r.at_ms, r.kind, r.channel, r.place, r.sender_name, r.role, r.text, \
         json_extract(r.line, '$.entry.message.pc'), json_extract(r.line, '$.topic') \
         FROM arrived a JOIN records r ON r.id = a.id \
         WHERE a.seq > ?1 ORDER BY a.seq LIMIT ?2",
    );
    match found {
        Ok(mut found) => found
            .query_map(params![arrived, count], |row| {
                Ok((
                    row.get(0)?,
                    RawRecord {
                        id: row.get(1)?,
                        at_ms: row.get(2)?,
                        kind: row.get(3)?,
                        channel: row.get(4)?,
                        place: row.get(5)?,
                        sender_name: row.get(6)?,
                        role: row.get(7)?,
                        text: row.get(8)?,
                        pc: row.get(9)?,
                        topic: row.get(10)?,
                    },
                ))
            })?
            .collect(),
        Err(error) if no_table(&error) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// The records `year` forgot after its forgotten row `n`, with their row.
pub(crate) fn forgotten_after(year: &Connection, n: i64) -> rusqlite::Result<Vec<(i64, String)>> {
    match year.prepare("SELECT n, id FROM forgotten WHERE n > ?1 ORDER BY n") {
        Ok(mut found) => found
            .query_map([n], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect(),
        Err(error) if no_table(&error) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Whether `year` forgot the record `id`.
pub(crate) fn forgot(year: &Connection, id: &str) -> rusqlite::Result<bool> {
    match year.query_row(
        "SELECT EXISTS(SELECT 1 FROM forgotten WHERE id = ?1)",
        [id],
        |row| row.get(0),
    ) {
        Err(error) if no_table(&error) => Ok(false),
        found => found,
    }
}

fn no_table(error: &rusqlite::Error) -> bool {
    error.to_string().contains("no such table")
}
