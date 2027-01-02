//! Which data this PC holds, counted by the restores that led to it, and how far this PC is with
//! starting over once another PC restored a backup.

use dotori_connectors::versioned::immediate;
use dotori_link::wire::Generation;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;

use crate::first_run::DONE;
use crate::first_run::JOINED;

use super::DEVICE;
use super::FIRST_RUN;
use super::PcStore;

const GENERATION: &str = "generation";
const BEHIND: &str = "behind";
const REFILLING: &str = "refilling";
const PUT_ASIDE: &str = "put_aside_ms";
const RESTORING: &str = "restoring";
const RESTORED: &str = "restored_here";
const RESTORE_FAILED: &str = "restore_failed";

/// A later generation that this PC starts over for when dotori starts next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Behind {
    pub(crate) generation: Generation,
    /// A window was open when dotori learned of it, and comes back once dotori started over.
    pub(crate) window: bool,
}

fn read(connection: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    connection
        .query_row("SELECT value FROM kept WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
}

fn write(connection: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO kept (key, value) VALUES (?1, ?2) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn forget(connection: &Connection, key: &str) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM kept WHERE key = ?1", [key])?;
    Ok(())
}

fn written(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|error| error.to_string())
}

fn parsed(text: Option<String>) -> Result<Generation, String> {
    text.map_or_else(
        || Ok(Generation::default()),
        |text| {
            serde_json::from_str(&text)
                .map_err(|error| format!("the generation of this PC's data does not read: {error}"))
        },
    )
}

impl PcStore {
    /// The generation of the data this PC holds, the first one until a backup is restored.
    pub(crate) fn held_generation(&self) -> Result<Generation, String> {
        parsed(self.kept(GENERATION)?)
    }

    /// Counts the data this PC holds as `generation` while it is new and holds none, unless it is
    /// a later one already. A PC past its first run has data of its own, which would mix with the
    /// others' under the same generation.
    pub(crate) fn take_generation(&self, generation: &Generation) -> Result<(), String> {
        let text = written(generation)?;
        self.with(|connection| {
            immediate(connection, |connection| {
                let ours = parsed(read(connection, GENERATION)?);
                let new = !read(connection, FIRST_RUN)?
                    .is_some_and(|first_run| first_run == DONE || first_run == JOINED);
                if new && ours.is_ok_and(|ours| ours < *generation) {
                    write(connection, GENERATION, &text)?;
                }
                Ok(())
            })
        })
    }

    /// Keeps that the data this PC holds is behind, for the next start.
    pub(crate) fn keep_behind(&self, behind: &Behind) -> Result<(), String> {
        self.keep(BEHIND, &written(behind)?)
    }

    /// The later generation this PC still has to start over for, if there is one.
    pub(crate) fn behind(&self) -> Result<Option<Behind>, String> {
        let Some(text) = self.kept(BEHIND)? else {
            return Ok(None);
        };
        let behind: Behind = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        Ok((behind.generation > self.held_generation()?).then_some(behind))
    }

    /// Keeps that this PC holds data of `generation` and has yet to take it from the others, with
    /// `first_run` as how far first run is. It gets a new name for the records it makes: the PCs
    /// tell each other how far they hold the records of a name, so one made under the old name
    /// before the older ones came back would hide those.
    pub(crate) fn begin_refill(
        &self,
        generation: &Generation,
        first_run: &str,
        now_ms: i64,
    ) -> Result<(), String> {
        let text = written(generation)?;
        self.with(|connection| {
            immediate(connection, |connection| {
                write(connection, GENERATION, &text)?;
                write(connection, REFILLING, "on")?;
                write(connection, FIRST_RUN, first_run)?;
                write(connection, PUT_ASIDE, &now_ms.to_string())?;
                forget(connection, BEHIND)?;
                forget(connection, RESTORED)?;
                forget(connection, DEVICE)?;
                connection.execute("DELETE FROM footprints", [])?;
                connection.execute("DELETE FROM footprint_reads", [])?;
                Ok(())
            })
        })
    }

    /// Keeps that the unpacked backup takes the place of this PC's data at the next start, as a
    /// generation later than every one this PC knows of.
    #[cfg(any(feature = "window", test))]
    pub(crate) fn keep_restoring(&self, id: &str, now_ms: i64) -> Result<(), String> {
        let later = self
            .behind()
            .ok()
            .flatten()
            .map_or(0, |behind| behind.generation.count);
        let generation = Generation {
            count: self.held_generation()?.count.max(later) + 1,
            at_ms: now_ms,
            id: id.to_owned(),
        };
        let text = written(&generation)?;
        self.with(|connection| {
            immediate(connection, |connection| {
                write(connection, RESTORING, &text)?;
                forget(connection, RESTORE_FAILED)
            })
        })
    }

    /// The generation the unpacked backup becomes at the next start, if one waits.
    pub(crate) fn restoring(&self) -> Result<Option<Generation>, String> {
        self.kept(RESTORING)?
            .map(|text| parsed(Some(text)))
            .transpose()
    }

    /// Keeps that no unpacked backup waits any more, and that this PC's data stayed as it was.
    pub(crate) fn not_restored(&self) -> Result<(), String> {
        self.with(|connection| {
            immediate(connection, |connection| {
                forget(connection, RESTORING)?;
                write(connection, RESTORE_FAILED, "on")
            })
        })
    }

    /// Whether the last restore here left this PC's data as it was.
    #[cfg(any(feature = "window", test))]
    pub(crate) fn restore_failed(&self) -> bool {
        self.kept(RESTORE_FAILED).is_ok_and(|kept| kept.is_some())
    }

    /// Keeps that this PC holds the restored data as `generation`, and that what it held before is
    /// set aside. A PC that had not taken all its data yet held nothing worth going back to.
    pub(crate) fn restored(&self, generation: &Generation, now_ms: i64) -> Result<(), String> {
        let text = written(generation)?;
        self.with(|connection| {
            immediate(connection, |connection| {
                if read(connection, REFILLING)?.is_none() {
                    write(connection, RESTORED, "on")?;
                }
                write(connection, GENERATION, &text)?;
                write(connection, PUT_ASIDE, &now_ms.to_string())?;
                for key in [RESTORING, RESTORE_FAILED, REFILLING, BEHIND] {
                    forget(connection, key)?;
                }
                connection.execute("DELETE FROM footprints", [])?;
                connection.execute("DELETE FROM footprint_reads", [])?;
                Ok(())
            })
        })
    }

    /// When this PC set aside what it held before a backup was restored here, while it keeps that.
    #[cfg(any(feature = "window", test))]
    pub(crate) fn restored_at(&self) -> Option<i64> {
        self.kept(RESTORED).ok().flatten()?;
        self.put_aside_at().ok().flatten()
    }

    /// Since when the data this PC holds lives on, in milliseconds since the Unix epoch: when the
    /// backup it comes from was restored. What it says from before then is of the past.
    pub(crate) fn lives_since(&self) -> i64 {
        self.held_generation()
            .map_or(0, |generation| generation.at_ms)
    }

    /// Whether this PC has yet to take the data of its generation from the others. Until then it
    /// has nothing to go by, so it leaves the work to them.
    pub(crate) fn refilling(&self) -> bool {
        self.kept(REFILLING).is_ok_and(|kept| kept.is_some())
    }

    /// Keeps that this PC has the data of its generation.
    pub(crate) fn refilled(&self) -> Result<(), String> {
        self.with(|connection| forget(connection, REFILLING))
    }

    /// When this PC last set its data aside, in milliseconds since the Unix epoch, while it still
    /// keeps that.
    pub(crate) fn put_aside_at(&self) -> Result<Option<i64>, String> {
        Ok(self.kept(PUT_ASIDE)?.and_then(|at| at.parse().ok()))
    }

    /// Keeps that the data once set aside is gone.
    pub(crate) fn nothing_put_aside(&self) -> Result<(), String> {
        self.with(|connection| forget(connection, PUT_ASIDE))
    }
}
