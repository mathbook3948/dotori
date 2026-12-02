//! Reading the raw record, one SQLite file per year, which memory never writes.

use std::collections::HashSet;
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
        "SELECT a.seq, r.id, r.at_ms, r.kind, r.channel, r.place, r.sender_name, r.role, r.text \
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

/// Which of `ids` the raw record has forgotten, in any year.
pub(crate) fn forgotten(folder: &Path, ids: &[String]) -> rusqlite::Result<HashSet<String>> {
    let mut found = HashSet::new();
    for (_, year) in years(folder)? {
        let mut asked = match year.prepare("SELECT 1 FROM forgotten WHERE id = ?1") {
            Ok(asked) => asked,
            Err(error) if no_table(&error) => continue,
            Err(error) => return Err(error),
        };
        for id in ids {
            if asked.exists([id])? {
                found.insert(id.clone());
            }
        }
    }
    Ok(found)
}

fn no_table(error: &rusqlite::Error) -> bool {
    error.to_string().contains("no such table")
}
