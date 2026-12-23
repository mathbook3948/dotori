//! The moves of each one-PC-at-a-time job between the linked PCs, as this PC saw them, kept so a
//! later look at this PC can tell when and why a job changed hands.

use dotori_connectors::versioned::immediate;
use rusqlite::params;

use super::PcStore;

/// How long a move is kept, in milliseconds.
pub(crate) const KEPT_FOR_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// How many moves are kept at most, so a link that keeps dropping cannot fill the disk.
pub(crate) const KEPT_AT_MOST: i64 = 10_000;

/// One PC of a move, by its key and the name it had then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mover {
    pub(crate) public_key: String,
    pub(crate) name: String,
}

/// A job that changed hands at `at_ms`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Moved {
    pub(crate) job: String,
    pub(crate) at_ms: i64,
    pub(crate) was: Option<Mover>,
    pub(crate) now: Option<Mover>,
    /// The word for why the job left the PC that held it, when this PC saw a reason.
    pub(crate) why: Option<String>,
}

impl PcStore {
    /// Keeps `moved`, and forgets the moves older than [`KEPT_FOR_MS`] and all but the last
    /// [`KEPT_AT_MOST`].
    pub(crate) fn keep_move(&self, moved: &Moved) -> Result<(), String> {
        let key = |mover: &Option<Mover>| mover.as_ref().map(|mover| mover.public_key.clone());
        let name = |mover: &Option<Mover>| mover.as_ref().map(|mover| mover.name.clone());
        self.with(|connection| {
            immediate(connection, |connection| {
                connection.execute(
                    "INSERT INTO job_moves (job, at_ms, was, was_name, now, now_name, why) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        moved.job,
                        moved.at_ms,
                        key(&moved.was),
                        name(&moved.was),
                        key(&moved.now),
                        name(&moved.now),
                        moved.why
                    ],
                )?;
                connection.execute(
                    "DELETE FROM job_moves WHERE at_ms < ?1",
                    [moved.at_ms.saturating_sub(KEPT_FOR_MS)],
                )?;
                connection.execute(
                    "DELETE FROM job_moves WHERE seq <= (SELECT MAX(seq) FROM job_moves) - ?1",
                    [KEPT_AT_MOST],
                )?;
                Ok(())
            })
        })
    }
}
