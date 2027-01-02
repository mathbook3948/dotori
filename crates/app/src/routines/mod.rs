//! What the owner asks dotori to do at set times, such as a briefing every weekday morning or a
//! look at a price every five minutes. Each routine is a file in the routines folder: its `meta`
//! says when it runs, what the model then does and where the result goes, and an optional
//! `check` script looks first and wakes the model only when it returns something. The PC that
//! runs the main session runs each routine when its time comes, once, and dotori says the
//! result in the routine's own thread, which the chat window shows and which also goes to the
//! channel the routine names.
//!
//! What happens while routines run, such as the last time one ran and what its check kept, is
//! kept apart from the files in a SQLite file, so the owner's files change only when the owner
//! or the model changes them.

mod channel;
pub(crate) mod describing;
mod elsewhere;
pub(crate) mod file;
pub(crate) mod schedule;
mod state;
mod watching;

use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use rusqlite::Connection;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use tokio::sync::Notify;

use crate::home::Home;
use crate::replace::replace;
pub(crate) use crate::routines::file::Deliver;
pub(crate) use crate::routines::file::Meta;
use dotori_connectors::versioned;
use dotori_core::clock::now_ms;
use dotori_core::lock::locked;
use state::keep_in_step;

pub(crate) use channel::KnownRuns;
pub(crate) use channel::NoWeb;
pub(crate) use channel::Ran;
pub(crate) use channel::RoutineChannel;
pub(crate) use channel::RunRecord;
pub(crate) use channel::delivered_to;
pub(crate) use channel::delivery;
pub(crate) use channel::ran;
pub(crate) use channel::reaches;
pub(crate) use channel::try_check;
pub(crate) use channel::try_watch;
pub(crate) use elsewhere::Elsewhere;
pub(crate) use elsewhere::OtherPcs;
pub(crate) use file::task_from;
pub(crate) use state::hear;
pub(crate) use state::share;

/// The channel routines speak on.
pub(crate) const ROUTINE: &str = dotori_core::message::ROUTINE;
/// The one tool the model sees for [`ADD`] and [`EDIT`].
pub(crate) const SAVE: &str = "save_routine";
pub(crate) const ADD: &str = "add_routine";
pub(crate) const EDIT: &str = "edit_routine";
pub(crate) const REMOVE: &str = "remove_routine";
const MAX_ROUTINES: usize = 30;
/// What a routine's description is, as the model is told it.
pub(crate) const ABOUT_DESCRIPTION: &str = "What the routine does, on one short line in the \
    owner's language, for the owner to read under its name on the routines page: what it looks at \
    or does and what the owner hears from it, such as \"오늘 일정과 날씨를 정리해 알려 줘요\". \
    No code, ids or addresses.";
const DESCRIPTION_NEEDED: &str = "`description` is required: one short line, in the owner's \
    language, that tells the owner what the routine does, which the routines page shows under its \
    name";
pub(crate) const LOOK_EVERY: Duration = Duration::from_secs(20);
pub(crate) const LATE_MS: i64 = 30 * 60 * 1000;
pub(crate) const LAST_CALL_MS: i64 = 60 * 1000;
const TOLD_LATE_MS: i64 = 5 * 60 * 1000;
const WATCH_DAYS: i32 = 14;
const EXTENSION: &str = "js";
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS runs (\
    key TEXT PRIMARY KEY, fingerprint TEXT NOT NULL, since_ms INTEGER NOT NULL, \
    fired_ms INTEGER NOT NULL, checked_ms INTEGER NOT NULL, failures INTEGER NOT NULL, \
    error TEXT, state TEXT NOT NULL); \
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL); \
    CREATE TABLE IF NOT EXISTS options (key TEXT PRIMARY KEY, value TEXT NOT NULL)";

const UPGRADES: &[versioned::Upgrade<'static>] = &[];

/// The latest format of the file of what routines did this dotori reads.
#[cfg(feature = "window")]
pub(crate) fn format() -> i64 {
    versioned::format(UPGRADES)
}

/// What happened to a routine while it ran.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Run {
    /// When its file last changed. A time before it never runs.
    pub(crate) since_ms: i64,
    /// The time it last ran for.
    pub(crate) fired_ms: i64,
    /// When its check last ran.
    pub(crate) checked_ms: i64,
    /// How many times in a row its check failed.
    pub(crate) failures: i64,
    /// Why its check last failed.
    pub(crate) error: Option<String>,
    /// What its check keeps between runs, as JSON.
    pub(crate) state: String,
}

/// One routine as its file and its runs say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Routine {
    /// Its file's name without `.js`.
    pub(crate) stem: String,
    pub(crate) meta: Meta,
    /// Whether it has a check or a watch that looks before it wakes the model.
    pub(crate) checks: bool,
    pub(crate) run: Run,
}

impl Routine {
    /// The time to run now, if one came in the last half hour and has not run yet. The time of a
    /// routine that happens only once never goes by, since no later one makes up for it.
    pub(crate) fn due(&self, zone: &TimeZone, now: Timestamp) -> Option<i64> {
        if !self.meta.enabled {
            return None;
        }
        self.meta.schedule.last(zone, now).filter(|slot| {
            *slot > self.run.fired_ms
                && *slot >= self.run.since_ms
                && (self.meta.schedule.once() || now.as_millisecond() - *slot <= LATE_MS)
        })
    }

    /// Whether it happens only once and its time went by while it was paused or before its file
    /// was as it is now, so it never runs.
    pub(crate) fn over(&self, zone: &TimeZone, now: Timestamp) -> bool {
        self.meta.schedule.once()
            && self.meta.schedule.last(zone, now).is_some_and(|slot| {
                (!self.meta.enabled || slot < self.run.since_ms)
                    && now.as_millisecond() - slot > LATE_MS
            })
    }

    /// Its last time, when it waits for something and has no time left to look.
    pub(crate) fn last_look(&self, zone: &TimeZone, now: Timestamp) -> Option<i64> {
        (self.meta.watch.is_some() && self.meta.enabled && self.next(zone, now).is_none())
            .then(|| self.meta.schedule.last(zone, now))
            .flatten()
    }

    /// Its last time, when it is on and no later one comes.
    pub(crate) fn last_only(&self, zone: &TimeZone, now: Timestamp) -> Option<i64> {
        (self.meta.enabled && self.next(zone, now).is_none())
            .then(|| self.meta.schedule.last(zone, now))
            .flatten()
    }

    /// When it runs next, if it is on and runs again.
    pub(crate) fn next(&self, zone: &TimeZone, now: Timestamp) -> Option<i64> {
        self.meta
            .enabled
            .then(|| self.meta.schedule.next(zone, now))
            .flatten()
    }
}

/// A routine's file that cannot be read, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Broken {
    pub(crate) stem: String,
    pub(crate) error: String,
}

/// Every routine in the folder, and the files that are not routines yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    pub(crate) routines: Vec<Routine>,
    pub(crate) broken: Vec<Broken>,
}

/// One routine's file as another PC gets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FileCopy {
    #[serde(rename = "key")]
    pub(crate) stem: String,
    pub(crate) source: String,
}

/// Every routine as one PC holds it. The files changed last win as a whole; what happened while
/// they ran is joined routine by routine.
///
/// `zone` is the time zone the owner set, empty when they set none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RoutinesCopy {
    pub(crate) defined_ms: i64,
    pub(crate) files: Vec<FileCopy>,
    pub(crate) runs: Vec<(String, Run)>,
    pub(crate) zone: Option<String>,
    /// Whether dotori looks for something to bring up by itself. An older dotori does not say.
    #[serde(default)]
    pub(crate) checks_in: Option<bool>,
    /// When it last did, in Unix milliseconds.
    #[serde(default)]
    pub(crate) checked_in_ms: i64,
}

/// A routine the model asked for, checked and ready to save once its check, if any, ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Draft {
    pub(crate) stem: String,
    /// The stem it had, when an edit gives it a new name.
    pub(crate) was: Option<String>,
    pub(crate) meta: Meta,
    pub(crate) source: String,
}

impl Draft {
    /// The check to try before saving, when the draft brings a new one.
    pub(crate) fn check(&self) -> Option<&str> {
        file::has_check(&self.source).then_some(self.source.as_str())
    }
}

/// The routines: their files, and their runs in their own SQLite file.
#[derive(Debug)]
pub(crate) struct Routines {
    path: PathBuf,
    folder: PathBuf,
    connection: Mutex<Option<Connection>>,
    changes: Notify,
    told: Mutex<HashMap<String, i64>>,
}

fn copy_of(
    stem: String,
    path: &Path,
    read: std::io::Result<Vec<u8>>,
) -> Result<Option<FileCopy>, String> {
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let source = if bytes.len() > file::MAX_FILE {
        String::new()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Ok(Some(FileCopy { stem, source }))
}

impl Routines {
    pub(crate) fn new(path: PathBuf, folder: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            path,
            folder,
            connection: Mutex::new(None),
            changes: Notify::new(),
            told: Mutex::default(),
        })
    }

    pub(crate) fn of(home: &Home) -> Arc<Self> {
        Self::new(home.routines(), home.routine_files())
    }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let mut held = locked(&self.connection);
        if held.is_none() {
            *held = Some(versioned::open(&self.path, "", SCHEMA, UPGRADES)?);
        }
        let opened = held.as_ref().ok_or("no connection")?;
        let done = work(opened).map_err(|error| error.to_string());
        if done.is_err() {
            *held = None;
        }
        done
    }

    fn path_of(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.{EXTENSION}"))
    }

    fn files(&self) -> Result<Vec<FileCopy>, String> {
        self.with(|_| Ok(()))?;
        let entries = match std::fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("{}: {error}", self.folder.display())),
        };
        let mut keys: Vec<String> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension().and_then(|extension| extension.to_str()) != Some(EXTENSION)
                    || !entry.file_type().is_ok_and(|kind| kind.is_file())
                {
                    return None;
                }
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(str::to_owned)
            })
            .collect();
        keys.sort();
        keys.truncate(MAX_ROUTINES);
        let mut copies = Vec::new();
        for key in keys {
            let path = self.path_of(&key);
            if let Some(copy) = copy_of(key, &path, std::fs::read(&path))? {
                copies.push(copy);
            }
        }
        Ok(copies)
    }

    /// Every routine, by its file's name, with what happened while it ran. A file that changed
    /// since the last look starts counting its runs again from now.
    pub(crate) fn list(&self) -> Result<Listing, String> {
        self.listed_at(now_ms())
    }

    fn listed_at(&self, now_ms: i64) -> Result<Listing, String> {
        let files = self.files()?;
        let runs = self.with(|connection| {
            versioned::immediate(connection, |connection| {
                keep_in_step(connection, &files, now_ms)
            })
        })?;
        if runs.1 {
            self.changes.notify_one();
        }
        let mut listing = Listing::default();
        for found in files {
            let run = runs.0.get(&found.stem).cloned().unwrap_or_default();
            match file::parse(&found.source) {
                Ok(parsed) => listing.routines.push(Routine {
                    stem: found.stem,
                    meta: parsed.meta,
                    checks: parsed.checks,
                    run,
                }),
                Err(error) => listing.broken.push(Broken {
                    stem: found.stem,
                    error,
                }),
            }
        }
        Ok(listing)
    }

    /// The routine named `name`, or with that file name.
    pub(crate) fn find(&self, name: &str) -> Result<Routine, String> {
        let name = file::one_line(name);
        self.list()?
            .routines
            .into_iter()
            .find(|routine| routine.meta.name == name || routine.stem == name)
            .ok_or(format!(
                "there is no routine named \"{name}\"; list_routines lists them"
            ))
    }

    /// What the model is told about the routines.
    pub(crate) fn listed(&self) -> String {
        let listing = match self.list() {
            Ok(listing) => listing,
            Err(error) => return format!("The routines cannot be read: {error}"),
        };
        if listing.routines.is_empty() && listing.broken.is_empty() {
            return String::from("The owner has no routines.");
        }
        let zone = self.zone();
        let zone_name = zone.iana_name().unwrap_or("this PC's time zone");
        let mut lines = vec![format!(
            "Routines the owner set up, at times in {zone_name}:"
        )];
        for routine in &listing.routines {
            let mut line = format!(
                "- \"{}\": schedule {}, task: {}",
                routine.meta.name,
                routine.meta.schedule.to_json(),
                routine.meta.task
            );
            if !routine.meta.description.is_empty() {
                line.push_str(&format!("; description: {}", routine.meta.description));
            }
            if routine.meta.deliver_to != Deliver::Chat {
                line.push_str(&format!(
                    "; results also go to {}",
                    routine.meta.deliver_to.name()
                ));
            }
            if let Some(topic) = &routine.meta.topic {
                line.push_str(&format!("; topic: {topic}"));
            }
            if let Some(watch) = &routine.meta.watch {
                line.push_str(&format!(
                    "; repeats {} until this happens, then ends: {}",
                    watch.tool, watch.waits_for
                ));
            } else if routine.checks {
                line.push_str("; a check script runs first");
            }
            if !routine.meta.enabled {
                line.push_str("; paused");
            }
            if let Some(error) = &routine.run.error {
                line.push_str(&format!(
                    "; its check last failed: {}",
                    file::one_line(error)
                ));
            }
            lines.push(line);
        }
        for broken in &listing.broken {
            lines.push(format!(
                "- the file {}.js is not a routine: {}",
                broken.stem, broken.error
            ));
        }
        lines.join("\n")
    }

    /// The text of a routine's file.
    pub(crate) fn source(&self, key: &str) -> Result<String, String> {
        std::fs::read_to_string(self.path_of(key)).map_err(|error| format!("{key}.js: {error}"))
    }

    /// Checks a new routine the model asked for, as `add_routine` gets it.
    pub(crate) fn draft_add(&self, input: &Value, now_ms: i64) -> Result<Draft, String> {
        let mut fields = Map::new();
        for key in [
            "name",
            "description",
            "schedule",
            "task",
            "deliver_to",
            "topic",
            "secrets",
            "tools",
            "hosts",
            "watch",
        ] {
            if let Some(value) = input.get(key) {
                fields.insert(key.to_owned(), value.clone());
            }
        }
        let fields = self.watched(fields, now_ms);
        let mut meta = Meta::parse(&Value::Object(self.dated(fields, now_ms)))?;
        if meta.description.is_empty() {
            return Err(String::from(DESCRIPTION_NEEDED));
        }
        meta.enabled = true;
        let check = input.get("check").and_then(Value::as_str);
        let source = file::write(&meta, check);
        self.allowed(&source, check, now_ms)?;
        let listing = self.list()?;
        if listing.routines.len() + listing.broken.len() >= MAX_ROUTINES {
            return Err(format!(
                "there are already {MAX_ROUTINES} routines; ask the owner which to remove"
            ));
        }
        if listing
            .routines
            .iter()
            .any(|routine| routine.meta.name == meta.name)
        {
            return Err(format!(
                "there is already a routine named \"{}\"; pick another name, or give it as \
                 `edit` to change it",
                meta.name
            ));
        }
        Ok(Draft {
            stem: self.free_key(&meta.name, None)?,
            was: None,
            source,
            meta,
        })
    }

    /// Checks a change to a routine the model asked for, as `edit_routine` gets it.
    pub(crate) fn draft_edit(&self, input: &Value, now_ms: i64) -> Result<Draft, String> {
        let name = input
            .get("name")
            .and_then(Value::as_str)
            .ok_or("`name` is required: the routine's name now")?;
        let routine = self.find(name)?;
        if (routine.meta.watch.is_some() || input.get("watch").is_some())
            && let Some(fixed) = ["watch", "task", "check"]
                .iter()
                .find(|key| input.get(**key).is_some())
        {
            return Err(format!(
                "`{fixed}` of a routine that waits for something stays as it was set; remove the \
                 routine and add another"
            ));
        }
        let mut fields = match routine.meta.to_json() {
            Value::Object(fields) => fields,
            _ => Map::new(),
        };
        if let Some(new_name) = input.get("new_name") {
            fields.insert(String::from("name"), new_name.clone());
        }
        for key in [
            "description",
            "schedule",
            "task",
            "deliver_to",
            "topic",
            "enabled",
            "secrets",
            "tools",
            "hosts",
        ] {
            if let Some(value) = input.get(key) {
                fields.insert(key.to_owned(), value.clone());
            }
        }
        let fields = self.watched(fields, now_ms);
        let meta = Meta::parse(&Value::Object(self.dated(fields, now_ms)))?;
        let new_check = input.get("check").and_then(Value::as_str);
        let source = match new_check {
            Some(check) => file::write(&meta, Some(check)),
            None => file::with_meta(&self.source(&routine.stem)?, &meta)?,
        };
        self.allowed(&source, new_check, now_ms)?;
        if meta.name != routine.meta.name
            && self
                .list()?
                .routines
                .iter()
                .any(|other| other.meta.name == meta.name)
        {
            return Err(format!(
                "there is already a routine named \"{}\"; pick another name",
                meta.name
            ));
        }
        let key = if meta.name == routine.meta.name {
            routine.stem.clone()
        } else {
            self.free_key(&meta.name, Some(&routine.stem))?
        };
        Ok(Draft {
            was: (key != routine.stem).then(|| routine.stem.clone()),
            stem: key,
            meta,
            source,
        })
    }

    fn watched(&self, mut fields: Map<String, Value>, now_ms: i64) -> Map<String, Value> {
        if !fields.contains_key("watch") {
            return fields;
        }
        let schedule = fields
            .entry("schedule")
            .or_insert_with(|| json!({ "every_minutes": 30, "between": ["08:00", "23:00"] }));
        if let Value::Object(schedule) = schedule
            && !schedule.contains_key("date")
            && !schedule.contains_key("until")
            && let Ok(now) = Timestamp::from_millisecond(now_ms)
            && let Ok(last) = now
                .to_zoned_datetime(self.zone())
                .date()
                .checked_add(jiff::Span::new().days(WATCH_DAYS))
        {
            schedule.insert(String::from("until"), json!(last.to_string()));
        }
        fields
    }

    /// `fields` with today as the start of a schedule every two or more weeks that names none, so
    /// a routine drafted again later keeps the same weeks.
    pub(crate) fn dated(&self, mut fields: Map<String, Value>, now_ms: i64) -> Map<String, Value> {
        if let Some(Value::Object(schedule)) = fields.get_mut("schedule")
            && schedule
                .get("every_weeks")
                .and_then(Value::as_u64)
                .is_some_and(|weeks| weeks > 1)
            && !schedule.contains_key("from")
            && let Ok(now) = Timestamp::from_millisecond(now_ms)
        {
            let today = now.to_zoned_datetime(self.zone()).date();
            schedule.insert(String::from("from"), json!(today.to_string()));
        }
        fields
    }

    fn allowed(&self, source: &str, given: Option<&str>, now_ms: i64) -> Result<(), String> {
        if given.is_some_and(|check| !check.trim().is_empty()) && !file::has_check(source) {
            return Err(String::from(
                "`check` declares `async function check({ fetch, state, now })` at the start of a \
                 line; nothing was saved",
            ));
        }
        let meta = file::parse(source)?.meta;
        if meta.schedule.once()
            && let Ok(now) = Timestamp::from_millisecond(now_ms)
            && meta.schedule.last(&self.zone(), now).is_some()
        {
            return Err(String::from("that date and time has already passed"));
        }
        Ok(())
    }

    fn free_key(&self, name: &str, keep: Option<&str>) -> Result<String, String> {
        let taken: HashSet<String> = self
            .files()?
            .into_iter()
            .map(|found| found.stem.to_lowercase())
            .filter(|key| Some(key.as_str()) != keep.map(str::to_lowercase).as_deref())
            .collect();
        let base = file::key_for(name);
        if let Some(keep) = keep
            && keep.to_lowercase() == base
        {
            return Ok(keep.to_owned());
        }
        let mut key = base.clone();
        let mut n = 2;
        while taken.contains(&key.to_lowercase()) {
            key = format!("{base}-{n}");
            n += 1;
        }
        Ok(key)
    }

    /// Writes a routine the model asked for, which starts counting its runs from now.
    pub(crate) fn save(&self, draft: &Draft, now_ms: i64) -> Result<(), String> {
        replace(
            &self.path_of(&draft.stem),
            draft.source.as_bytes(),
            std::fs::OpenOptions::new(),
        )?;
        let key = draft.stem.clone();
        let was = draft.was.clone();
        if let Some(was) = &was {
            let _ = std::fs::remove_file(self.path_of(was));
        }
        self.with(|connection| {
            if let Some(was) = &was {
                connection.execute("UPDATE runs SET key = ?2 WHERE key = ?1", params![was, key])?;
            }
            connection.execute(
                "UPDATE runs SET failures = 0, error = NULL WHERE key = ?1",
                [&key],
            )
        })?;
        self.listed_at(now_ms)?;
        Ok(())
    }

    /// Gives the routine in the file `key` the description `description`, written for it as
    /// `seen`, when it still has none and is still as `seen`. Its runs stay as they were, since a
    /// description changes none of them.
    pub(crate) fn describe(
        &self,
        key: &str,
        seen: &Meta,
        description: &str,
        now_ms: i64,
    ) -> Result<(), String> {
        let source = self.source(key)?;
        let now = file::parse(&source)?.meta;
        if now != *seen || !now.description.is_empty() {
            return Ok(());
        }
        let mut fields = match now.to_json() {
            Value::Object(fields) => fields,
            _ => Map::new(),
        };
        fields.insert(String::from("description"), Value::from(description));
        let meta = Meta::parse(&Value::Object(fields))?;
        if meta.description.is_empty() {
            return Err(String::from(DESCRIPTION_NEEDED));
        }
        let described = file::with_meta(&source, &meta)?;
        replace(
            &self.path_of(key),
            described.as_bytes(),
            std::fs::OpenOptions::new(),
        )?;
        let (was, now) = (state::fingerprint(&source), state::fingerprint(&described));
        self.with(|connection| {
            connection.execute(
                "UPDATE runs SET fingerprint = ?3 WHERE key = ?1 AND fingerprint = ?2",
                params![key, was, now],
            )
        })?;
        self.listed_at(now_ms)?;
        Ok(())
    }

    /// Removes the routine named `name`, or with that file name.
    pub(crate) fn remove(&self, name: &str, now_ms: i64) -> Result<String, String> {
        let routine = self.find(name)?;
        self.remove_key(&routine.stem, now_ms)?;
        Ok(format!("Removed the routine \"{}\".", routine.meta.name))
    }

    /// Removes the routine in the file `key`.
    pub(crate) fn remove_key(&self, key: &str, now_ms: i64) -> Result<(), String> {
        match std::fs::remove_file(self.path_of(key)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{key}.js: {error}")),
        }
        self.listed_at(now_ms)?;
        Ok(())
    }

    /// Pauses the routine in the file `key`, or starts it again.
    pub(crate) fn set_enabled(&self, key: &str, enabled: bool, now_ms: i64) -> Result<(), String> {
        let source = self.source(key)?;
        let mut meta = file::parse(&source)?.meta;
        meta.enabled = enabled;
        replace(
            &self.path_of(key),
            file::with_meta(&source, &meta)?.as_bytes(),
            std::fs::OpenOptions::new(),
        )?;
        if enabled {
            let key = key.to_owned();
            self.with(|connection| {
                connection.execute("UPDATE runs SET failures = 0 WHERE key = ?1", [&key])
            })?;
        }
        self.listed_at(now_ms)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
