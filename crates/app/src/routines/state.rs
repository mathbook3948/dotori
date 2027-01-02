//! What happens while routines run, kept in SQLite apart from the files: when each routine last
//! fired and what its check kept, the time zone, and the copy kept in step with the owner's
//! other PCs.

use std::collections::HashMap;
use std::sync::Arc;

use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::versioned;
use dotori_core::clock::now_ms;
use dotori_core::lock::locked;
use jiff::tz::TimeZone;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::replace::replace;

use super::FileCopy;
use super::LOOK_EVERY;
use super::MAX_ROUTINES;
use super::Routine;
use super::Routines;
use super::RoutinesCopy;
use super::Run;
use super::file;

const ZONE: &str = "zone";
const DEFINED: &str = "defined_ms";
const FILES: &str = "files";
const CHECK_IN: &str = "check_in";
const OFF: &str = "off";
const CHECKED_IN: &str = "checked_in_ms";

pub(super) fn join(ours: Option<&Run>, theirs: &Run, newer: bool) -> Run {
    let Some(ours) = ours else {
        return theirs.clone();
    };
    let mut joined = if theirs.checked_ms > ours.checked_ms {
        theirs.clone()
    } else {
        ours.clone()
    };
    joined.fired_ms = ours.fired_ms.max(theirs.fired_ms);
    joined.since_ms = if newer {
        theirs.since_ms
    } else {
        ours.since_ms
    };
    joined
}

pub(super) fn keep_in_step(
    connection: &Connection,
    files: &[FileCopy],
    now_ms: i64,
) -> rusqlite::Result<(HashMap<String, Run>, bool)> {
    let mut runs = all_runs(connection)?;
    let prints: Vec<(String, String)> = files
        .iter()
        .map(|found| (found.stem.clone(), fingerprint(&found.source)))
        .collect();
    let kept: HashMap<String, String> = connection
        .prepare("SELECT key, fingerprint FROM runs")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (key, print) in &prints {
        if kept.get(key) == Some(print) {
            continue;
        }
        let run = match runs.get(key) {
            Some(run) => Run {
                since_ms: now_ms,
                ..run.clone()
            },
            None => Run {
                since_ms: now_ms,
                state: String::from("{}"),
                ..Run::default()
            },
        };
        put_run(connection, key, print, &run)?;
        runs.insert(key.clone(), run);
    }
    let gone: Vec<String> = kept
        .keys()
        .filter(|key| !prints.iter().any(|(mine, _)| mine == *key))
        .cloned()
        .collect();
    for key in &gone {
        connection.execute("DELETE FROM runs WHERE key = ?1", [key])?;
        runs.remove(key);
    }
    let print = folder_print(files);
    let before: Option<String> = connection
        .query_row("SELECT value FROM options WHERE key = ?1", [FILES], |row| {
            row.get(0)
        })
        .optional()?;
    let changed = before.as_deref() != Some(print.as_str());
    if changed {
        connection.execute(
            "INSERT OR REPLACE INTO options (key, value) VALUES (?1, ?2)",
            params![FILES, print],
        )?;
    }
    let made = changed && (before.is_some() || !files.is_empty());
    if made {
        stamp(connection, now_ms)?;
    }
    Ok((runs, made))
}

fn all_runs(connection: &Connection) -> rusqlite::Result<HashMap<String, Run>> {
    connection
        .prepare("SELECT key, since_ms, fired_ms, checked_ms, failures, error, state FROM runs")?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                Run {
                    since_ms: row.get(1)?,
                    fired_ms: row.get(2)?,
                    checked_ms: row.get(3)?,
                    failures: row.get(4)?,
                    error: row.get(5)?,
                    state: row.get(6)?,
                },
            ))
        })?
        .collect()
}

fn put_run(connection: &Connection, key: &str, print: &str, run: &Run) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO runs \
         (key, fingerprint, since_ms, fired_ms, checked_ms, failures, error, state) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            key,
            print,
            run.since_ms,
            run.fired_ms,
            run.checked_ms,
            run.failures,
            run.error,
            run.state
        ],
    )?;
    Ok(())
}

fn meta_value(connection: &Connection, key: &str) -> rusqlite::Result<Option<i64>> {
    connection
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
}

fn stamp(connection: &Connection, now_ms: i64) -> rusqlite::Result<()> {
    let defined = meta_value(connection, DEFINED)?.unwrap_or(0);
    connection.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
        params![DEFINED, now_ms.max(defined + 1)],
    )?;
    Ok(())
}

pub(super) fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn folder_print(files: &[FileCopy]) -> String {
    let joined: Vec<String> = files
        .iter()
        .map(|found| format!("{}\u{0}{}", found.stem, fingerprint(&found.source)))
        .collect();
    fingerprint(&joined.join("\u{1}"))
}

fn sane_key(key: &str) -> bool {
    !key.is_empty()
        && key.chars().count() <= 80
        && !key.starts_with('.')
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Takes what another PC says about the routines. Says whether it was about them.
pub(crate) fn hear(routines: &Routines, hub: &Hub, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            if let Ok(copy) = routines.copy() {
                hub.send(
                    &heard.public_key,
                    json!({ "kind": "routine_files", "copy": copy }),
                );
            }
            false
        }
        Some("routines") => true,
        Some("routine_files") => {
            let taken = heard
                .message
                .get("copy")
                .and_then(|copy| serde_json::from_value::<RoutinesCopy>(copy.clone()).ok())
                .map(|copy| routines.take(&copy));
            match taken {
                Some(Ok(_)) if hub.from_ended_line(heard) => {}
                Some(Ok(_)) => routines.told_by(&heard.public_key, now_ms()),
                Some(Err(error)) => eprintln!(
                    "dotori: routines from {} were not kept: {error}",
                    heard.device
                ),
                None => {}
            }
            true
        }
        _ => false,
    }
}

/// Sends the routines to every linked PC whenever they or their runs change here.
pub(crate) async fn share(routines: Arc<Routines>, hub: Arc<Hub>) {
    let mut sent = routines.copy().ok();
    let mut every = time::interval(LOOK_EVERY);
    loop {
        tokio::select! {
            _ = every.tick() => {}
            () = routines.changes.notified() => {}
        }
        let _ = routines.list();
        let Ok(copy) = routines.copy() else {
            continue;
        };
        if sent.as_ref() != Some(&copy) {
            hub.broadcast(&json!({ "kind": "routine_files", "copy": copy }));
            sent = Some(copy);
        }
    }
}

fn canonical(name: &str) -> Option<String> {
    let zone = TimeZone::get(name.trim()).ok()?;
    zone.iana_name().map(str::to_owned)
}

fn write_zone(connection: &Connection, name: Option<&str>) -> rusqlite::Result<()> {
    match name {
        Some(name) => connection.execute(
            "INSERT OR REPLACE INTO options (key, value) VALUES (?1, ?2)",
            params![ZONE, name],
        )?,
        None => connection.execute("DELETE FROM options WHERE key = ?1", [ZONE])?,
    };
    Ok(())
}

fn write_checks_in(connection: &Connection, on: bool) -> rusqlite::Result<()> {
    if on {
        connection.execute("DELETE FROM options WHERE key = ?1", [CHECK_IN])?;
    } else {
        connection.execute(
            "INSERT OR REPLACE INTO options (key, value) VALUES (?1, ?2)",
            params![CHECK_IN, OFF],
        )?;
    }
    Ok(())
}

fn write_checked_in(connection: &Connection, at_ms: i64) -> rusqlite::Result<bool> {
    if meta_value(connection, CHECKED_IN)?.unwrap_or(0) >= at_ms {
        return Ok(false);
    }
    connection.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
        params![CHECKED_IN, at_ms],
    )?;
    Ok(true)
}

impl Routines {
    /// Whether dotori looks for something to bring up by itself, as the owner set it on any of
    /// their PCs.
    pub(crate) fn checks_in(&self) -> Result<bool, String> {
        self.with(|connection| {
            let set: Option<String> = connection
                .query_row(
                    "SELECT value FROM options WHERE key = ?1",
                    [CHECK_IN],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(set.as_deref() != Some(OFF))
        })
    }

    /// Sets on every PC whether dotori looks for something to bring up by itself.
    pub(crate) fn set_checks_in(&self, on: bool, now_ms: i64) -> Result<(), String> {
        self.with(|connection| {
            versioned::immediate(connection, |connection| {
                write_checks_in(connection, on)?;
                stamp(connection, now_ms)
            })
        })?;
        self.changes.notify_one();
        Ok(())
    }

    /// When dotori last looked for something to bring up, on whichever PC, or when it began to
    /// count. `None` before that.
    pub(crate) fn checked_in(&self) -> Result<Option<i64>, String> {
        self.with(|connection| meta_value(connection, CHECKED_IN))
    }

    pub(crate) fn set_checked_in(&self, at_ms: i64) -> Result<(), String> {
        self.with(|connection| write_checked_in(connection, at_ms))?;
        self.changes.notify_one();
        Ok(())
    }

    /// Notes that the PC `pc` told every run it knows of at `now_ms`.
    pub(super) fn told_by(&self, pc: &str, now_ms: i64) {
        locked(&self.told).insert(pc.to_owned(), now_ms);
    }

    pub(super) fn told_after(&self, pc: &str, slot: i64) -> bool {
        locked(&self.told).get(pc).is_some_and(|told| *told > slot)
    }

    pub(super) fn fired(&self, routine: &Routine, slot: i64, now_ms: i64) -> Result<(), String> {
        if routine.meta.schedule.once() {
            self.remove_key(&routine.stem, now_ms)?;
        } else {
            let key = routine.stem.clone();
            self.with(|connection| {
                connection.execute(
                    "UPDATE runs SET fired_ms = max(fired_ms, ?2) WHERE key = ?1",
                    params![key, slot],
                )
            })?;
        }
        self.changes.notify_one();
        Ok(())
    }

    pub(crate) fn checked(
        &self,
        key: &str,
        came: &Result<Map<String, Value>, String>,
        now_ms: i64,
    ) -> Result<i64, String> {
        let key = key.to_owned();
        let failures = self.with(|connection| match came {
            Ok(state) => {
                connection.execute(
                    "UPDATE runs SET checked_ms = ?2, failures = 0, error = NULL, state = ?3 \
                     WHERE key = ?1",
                    params![key, now_ms, Value::Object(state.clone()).to_string()],
                )?;
                Ok(0)
            }
            Err(error) => {
                connection.execute(
                    "UPDATE runs SET checked_ms = ?2, failures = failures + 1, error = ?3 \
                     WHERE key = ?1",
                    params![key, now_ms, error],
                )?;
                connection
                    .query_row("SELECT failures FROM runs WHERE key = ?1", [&key], |row| {
                        row.get(0)
                    })
                    .optional()
                    .map(Option::unwrap_or_default)
            }
        })?;
        self.changes.notify_one();
        Ok(failures)
    }

    /// The time zone every PC reads routine times in, as the owner set it, if they did.
    pub(crate) fn zone_name(&self) -> Result<Option<String>, String> {
        self.with(|connection| {
            connection
                .query_row("SELECT value FROM options WHERE key = ?1", [ZONE], |row| {
                    row.get(0)
                })
                .optional()
        })
    }

    /// The time zone routine times are read in: the one the owner set, or else this PC's.
    pub(crate) fn zone(&self) -> TimeZone {
        self.zone_name()
            .ok()
            .flatten()
            .and_then(|name| TimeZone::get(&name).ok())
            .unwrap_or_else(TimeZone::system)
    }

    /// Sets the time zone every PC reads routine times in, such as `Asia/Seoul`, or with `None`
    /// goes back to each PC's own. The other PCs get it with the routines.
    pub(crate) fn set_zone(&self, name: Option<&str>, now_ms: i64) -> Result<(), String> {
        let name = match name {
            Some(name) => {
                Some(canonical(name).ok_or_else(|| format!("`{name}` is not a time zone"))?)
            }
            None => None,
        };
        self.with(|connection| {
            versioned::immediate(connection, |connection| {
                write_zone(connection, name.as_deref())?;
                stamp(connection, now_ms)
            })
        })?;
        self.changes.notify_one();
        Ok(())
    }

    /// Every routine, for the other PCs.
    pub(crate) fn copy(&self) -> Result<RoutinesCopy, String> {
        let files = self.files()?;
        let (defined_ms, runs) = self.with(|connection| {
            let defined_ms = meta_value(connection, DEFINED)?.unwrap_or(0);
            let runs = all_runs(connection)?.into_iter().collect();
            Ok((defined_ms, runs))
        })?;
        Ok(RoutinesCopy {
            defined_ms,
            files,
            runs,
            zone: Some(self.zone_name()?.unwrap_or_default()),
            checks_in: Some(self.checks_in()?),
            checked_in_ms: self.checked_in()?.unwrap_or(0),
        })
    }

    /// Takes another PC's routines: its files in place of these if they changed later, and for
    /// each routine the later of what happened while it ran. Says whether anything changed.
    ///
    /// The files win as a whole, not change by change, on purpose. dotori serves one person, who
    /// changes routines from one PC at a time, so two PCs changing them in the same moment does
    /// not happen in practice.
    pub(crate) fn take(&self, copy: &RoutinesCopy) -> Result<bool, String> {
        let here = self.copy()?;
        let newer = copy.defined_ms > here.defined_ms;
        if newer {
            let kept: Vec<&FileCopy> = copy
                .files
                .iter()
                .filter(|found| sane_key(&found.stem) && found.source.len() <= file::MAX_FILE)
                .take(MAX_ROUTINES)
                .collect();
            for found in &kept {
                let same = here
                    .files
                    .iter()
                    .any(|mine| mine.stem == found.stem && mine.source == found.source);
                if !same {
                    replace(
                        &self.path_of(&found.stem),
                        found.source.as_bytes(),
                        std::fs::OpenOptions::new(),
                    )?;
                }
            }
            for mine in &here.files {
                if !kept.iter().any(|found| found.stem == mine.stem) {
                    let _ = std::fs::remove_file(self.path_of(&mine.stem));
                }
            }
        }
        let files = self.files()?;
        let changed = self.with(|connection| {
            versioned::immediate(connection, |connection| {
                let mine = all_runs(connection)?;
                let mut changed = newer;
                changed |= write_checked_in(connection, copy.checked_in_ms)?;
                for (key, theirs) in &copy.runs {
                    let Some(found) = files.iter().find(|found| &found.stem == key) else {
                        continue;
                    };
                    let ours = mine.get(key).cloned();
                    let joined = join(ours.as_ref(), theirs, newer);
                    if ours.as_ref() != Some(&joined) {
                        changed = true;
                        put_run(connection, key, &fingerprint(&found.source), &joined)?;
                    }
                }
                if newer {
                    connection.execute(
                        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
                        params![DEFINED, copy.defined_ms],
                    )?;
                    connection.execute(
                        "INSERT OR REPLACE INTO options (key, value) VALUES (?1, ?2)",
                        params![FILES, folder_print(&files)],
                    )?;
                    if let Some(on) = copy.checks_in {
                        write_checks_in(connection, on)?;
                    }
                    match copy.zone.as_deref() {
                        None => {}
                        Some("") => write_zone(connection, None)?,
                        Some(name) => {
                            if let Some(name) = canonical(name) {
                                write_zone(connection, Some(&name))?;
                            }
                        }
                    }
                }
                Ok(changed)
            })
        })?;
        Ok(changed)
    }
}
