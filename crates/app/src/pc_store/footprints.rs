//! The footprints the browser leaves on each site, and how far the daemon has read them.

use dotori_connectors::versioned::immediate;
use dotori_core::clock::now_ms;
use dotori_mcp::trail::Footprint;
use dotori_mcp::trail::KEPT_FOR_MS;
use dotori_mcp::trail::RETURN;
use dotori_mcp::trail::Trail;
use rusqlite::params;

use super::PcStore;

/// A footprint as the store numbers it, in the order the browser left them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stored {
    pub(crate) seq: i64,
    pub(crate) footprint: Footprint,
}

/// A site that has footprints the daemon has not read, and when the newest was left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unread {
    pub(crate) origin: String,
    pub(crate) newest_ms: i64,
}

impl Trail for PcStore {
    fn step(&self, footprint: &Footprint) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "INSERT INTO footprints (origin, at_ms, tool, input, ok, result, skilled) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        footprint.origin,
                        footprint.at_ms,
                        footprint.tool,
                        footprint.input,
                        footprint.ok,
                        footprint.result,
                        footprint.skilled
                    ],
                )?;
                connection.execute(
                    "DELETE FROM footprints WHERE at_ms < ?1",
                    [footprint.at_ms.saturating_sub(KEPT_FOR_MS)],
                )?;
                Ok(())
            })
        })?;
        let logged_in = footprint.tool == RETURN;
        if footprint.ok || logged_in {
            self.visited(&footprint.origin, footprint.at_ms, logged_in)?;
        }
        Ok(())
    }

    fn logged_in(&self, origin: &str) -> Result<(), String> {
        self.visited(origin, now_ms(), true)
    }
}

impl PcStore {
    /// The sites with footprints after the point the daemon read each up to, with the time of the
    /// newest, oldest site first.
    pub(crate) fn unread(&self) -> Result<Vec<Unread>, String> {
        self.with(|connection| {
            let mut select = connection.prepare(
                "SELECT f.origin, MAX(f.at_ms) FROM footprints f \
                 LEFT JOIN footprint_reads r ON r.origin = f.origin \
                 WHERE f.seq > COALESCE(r.read_seq, 0) \
                 GROUP BY f.origin ORDER BY MIN(f.seq)",
            )?;
            select
                .query_map([], |row| {
                    Ok(Unread {
                        origin: row.get(0)?,
                        newest_ms: row.get(1)?,
                    })
                })?
                .collect()
        })
    }

    /// The footprints of `origin` after the point the daemon read it up to, in order.
    pub(crate) fn footprints(&self, origin: &str) -> Result<Vec<Stored>, String> {
        self.with(|connection| {
            let mut select = connection.prepare(
                "SELECT f.seq, f.at_ms, f.tool, f.input, f.ok, f.result, f.skilled \
                 FROM footprints f LEFT JOIN footprint_reads r ON r.origin = f.origin \
                 WHERE f.origin = ?1 AND f.seq > COALESCE(r.read_seq, 0) ORDER BY f.seq",
            )?;
            select
                .query_map([origin], |row| {
                    Ok(Stored {
                        seq: row.get(0)?,
                        footprint: Footprint {
                            origin: origin.to_owned(),
                            at_ms: row.get(1)?,
                            tool: row.get(2)?,
                            input: row.get(3)?,
                            ok: row.get(4)?,
                            result: row.get(5)?,
                            skilled: row.get(6)?,
                        },
                    })
                })?
                .collect()
        })
    }

    /// Marks the footprints of `origin` up to number `seq` as read, and drops the marks of sites
    /// that have no footprints left.
    pub(crate) fn mark_read(&self, origin: &str, seq: i64) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "INSERT INTO footprint_reads (origin, read_seq) VALUES (?1, ?2) \
                     ON CONFLICT (origin) DO UPDATE SET \
                     read_seq = MAX(read_seq, excluded.read_seq)",
                    params![origin, seq],
                )?;
                connection.execute(
                    "DELETE FROM footprint_reads WHERE origin NOT IN \
                     (SELECT origin FROM footprints)",
                    [],
                )?;
                Ok(())
            })
        })
    }
}
