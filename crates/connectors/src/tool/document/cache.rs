//! The document cache: the Markdown of each page read before, named by a hash of the file's
//! content and the parsers, so reading a file again parses no page twice.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;

use crate::versioned;

const VERSION: i64 = 1;
const PRAGMAS: &str = "PRAGMA journal_mode = WAL";
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS documents (\
    hash TEXT PRIMARY KEY, format TEXT NOT NULL, pages INTEGER NOT NULL, \
    size INTEGER NOT NULL, read_ms INTEGER NOT NULL); \
    CREATE TABLE IF NOT EXISTS pages (\
    hash TEXT NOT NULL, n INTEGER NOT NULL, text TEXT NOT NULL, PRIMARY KEY (hash, n))";

/// How long a document no read touches stays in the cache.
pub(crate) const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The most text the cache holds, in bytes, past which the documents read longest ago go.
pub(crate) const MOST: i64 = 256 * 1024 * 1024;

pub(crate) struct Cache {
    connection: Connection,
}

impl Cache {
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        Ok(Self {
            connection: versioned::open(path, PRAGMAS, SCHEMA, VERSION)?,
        })
    }

    /// How many pages the document `hash` has, when it was opened before.
    pub(crate) fn pages(&self, hash: &str) -> Option<u32> {
        self.connection
            .query_row(
                "SELECT pages FROM documents WHERE hash = ?1",
                [hash],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// The Markdown of page `n` of the document `hash`, when it was parsed before.
    pub(crate) fn page(&self, hash: &str, n: u32) -> Option<String> {
        self.connection
            .query_row(
                "SELECT text FROM pages WHERE hash = ?1 AND n = ?2",
                params![hash, n],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Notes that the document `hash` was read at `now_ms`, with `pages` pages.
    pub(crate) fn opened(&self, hash: &str, format: &str, pages: u32, now_ms: i64) {
        let _ = self.connection.execute(
            "INSERT INTO documents (hash, format, pages, size, read_ms) VALUES (?1, ?2, ?3, 0, ?4) \
             ON CONFLICT (hash) DO UPDATE SET read_ms = excluded.read_ms",
            params![hash, format, pages, now_ms],
        );
    }

    /// Keeps the Markdown of page `n` of the document `hash`.
    pub(crate) fn keep(&self, hash: &str, n: u32, text: &str) {
        let _ = versioned::immediate(&self.connection, |connection| {
            let added = connection.execute(
                "INSERT OR IGNORE INTO pages (hash, n, text) VALUES (?1, ?2, ?3)",
                params![hash, n, text],
            )?;
            if added > 0 {
                connection.execute(
                    "UPDATE documents SET size = size + ?2 WHERE hash = ?1",
                    params![hash, i64::try_from(text.len()).unwrap_or(i64::MAX)],
                )?;
            }
            Ok(())
        });
    }

    /// Drops the documents not read since `KEPT_FOR` before `now_ms`, and then, while the cache
    /// holds more than `most` bytes of text, the documents read longest ago.
    pub(crate) fn tidy(&self, now_ms: i64, most: i64) {
        let _ = versioned::immediate(&self.connection, |connection| {
            let before = now_ms.saturating_sub(i64::try_from(KEPT_FOR.as_millis()).unwrap_or(0));
            let mut dropped: Vec<String> = connection
                .prepare("SELECT hash FROM documents WHERE read_ms < ?1")?
                .query_map([before], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let kept: Vec<(String, i64)> = connection
                .prepare(
                    "SELECT hash, size FROM documents WHERE read_ms >= ?1 \
                     ORDER BY read_ms DESC, hash",
                )?
                .query_map([before], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let mut total: i64 = 0;
            for (hash, size) in kept {
                total = total.saturating_add(size);
                if total > most {
                    dropped.push(hash);
                }
            }
            for hash in dropped {
                connection.execute("DELETE FROM pages WHERE hash = ?1", [&hash])?;
                connection.execute("DELETE FROM documents WHERE hash = ?1", [&hash])?;
            }
            Ok(())
        });
    }
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
