//! Script connectors kept as JavaScript files under `data/connectors/*.js`, with separate
//! SQLite storage (`data/connectors.sqlite3`) for hashes, runtime state, per-connector ask
//! policy, and replication tombstones.

pub(crate) mod file;
pub(crate) mod replication;
pub(crate) mod tool;

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_connectors::versioned;
use dotori_core::clock::now_ms;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde_json::Map;
use serde_json::Value;
use tokio::sync::watch;
use tokio::time;

use crate::home::Home;
use crate::lock::Turn;
use crate::replace::replace;
use crate::settings::Ask;

pub(crate) use file::Broken;
pub(crate) use file::ConnectorMeta;
pub(crate) use file::Draft;

pub(crate) const MAX_CONNECTORS: usize = 30;
pub(crate) const FUTURE_TAKEN_MS: i64 = 24 * 60 * 60 * 1000;
const EXTENSION: &str = "js";
const WATCH_EVERY: Duration = Duration::from_secs(2);
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS connectors (\
    name TEXT PRIMARY KEY, hash TEXT NOT NULL, changed_ms INTEGER NOT NULL, \
    removed INTEGER NOT NULL, state TEXT NOT NULL, state_ms INTEGER NOT NULL, \
    ask TEXT NOT NULL, ask_ms INTEGER NOT NULL); \
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)";
const UPGRADES: &[versioned::Upgrade<'static>] = &[];

/// Clamps script connector ask policy: `Ask::Never` is never allowed for script connectors.
pub(crate) fn clamp_ask(ask: Ask) -> Ask {
    match ask {
        Ask::Never => Ask::Changes,
        other => other,
    }
}

pub(crate) fn parse_ask(text: &str) -> Ask {
    parse_ask_strict(text).unwrap_or(Ask::Changes)
}

pub(crate) fn parse_ask_strict(text: &str) -> Option<Ask> {
    match text {
        "auto" => Some(Ask::Auto),
        "changes" => Some(Ask::Changes),
        "every" => Some(Ask::Every),
        _ => None,
    }
}

/// One script connector loaded from disk and its SQLite row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScriptConnector {
    pub(crate) name: String,
    pub(crate) meta: ConnectorMeta,
    pub(crate) source: String,
    pub(crate) hash: String,
    pub(crate) grant_name: String,
    pub(crate) ask: Ask,
    pub(crate) last_error: Option<String>,
}

/// Every script connector in the folder, plus files that could not be parsed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    pub(crate) connectors: Vec<ScriptConnector>,
    pub(crate) broken: Vec<Broken>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) hash: String,
    pub(super) changed_ms: i64,
    pub(super) removed: bool,
    pub(super) state: String,
    pub(super) state_ms: i64,
    pub(super) ask: Ask,
    pub(super) ask_ms: i64,
}

/// Owns `data/connectors/*.js` and `data/connectors.sqlite3`.
#[derive(Debug)]
pub(crate) struct ScriptConnectors {
    path: PathBuf,
    folder: PathBuf,
    lock: PathBuf,
    connection: Mutex<Option<Connection>>,
    changes: watch::Sender<u64>,
    call_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    errors: Mutex<HashMap<String, String>>,
}

impl ScriptConnectors {
    pub(crate) fn new(path: PathBuf, folder: PathBuf, lock: PathBuf) -> Arc<Self> {
        let (changes, _) = watch::channel(0_u64);
        Arc::new(Self {
            path,
            folder,
            lock,
            connection: Mutex::new(None),
            changes,
            call_locks: Mutex::new(HashMap::new()),
            errors: Mutex::new(HashMap::new()),
        })
    }

    pub(crate) fn of(home: &Home) -> Arc<Self> {
        Self::new(
            home.connectors(),
            home.connector_files(),
            home.connectors_lock(),
        )
    }

    #[cfg(test)]
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    pub(super) fn bump_notify(&self) {
        self.changes.send_modify(|seq| *seq = seq.wrapping_add(1));
    }

    pub(crate) fn db_changes(&self) -> Result<i64, String> {
        if !self.path.is_file() {
            return Ok(0);
        }
        self.with(versioned::changes)
    }

    pub(crate) fn call_lock(&self, name: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self
            .call_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            locks
                .entry(name.to_owned())
                .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
        )
    }

    pub(crate) fn set_error(&self, name: &str, error: Option<String>) {
        let mut errors = self
            .errors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match error {
            Some(error) => {
                errors.insert(name.to_owned(), error);
            }
            None => {
                errors.remove(name);
            }
        }
    }

    pub(crate) fn last_error(&self, name: &str) -> Option<String> {
        self.errors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(name)
            .cloned()
    }

    fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let mut held = self
            .connection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if held.is_none() {
            *held = Some(versioned::open(&self.path, "", SCHEMA, UPGRADES)?);
        }
        let opened = held.as_ref().ok_or("no connection")?;
        work(opened).map_err(|error| error.to_string())
    }

    pub(crate) fn read_file_checked(&self, name: &str) -> Result<Option<String>, String> {
        if !crate::connector_add::script_name_fits(name) {
            return Err(format!("`{name}` is not a valid script connector name"));
        }
        let path = self.file_path(name);
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(format!(
                "connector `{name}` must be a regular file, not a symbolic link or directory"
            ));
        }
        if meta.len() > file::MAX_FILE as u64 {
            return Err(format!(
                "the connector file is larger than {} KiB",
                file::MAX_FILE / 1024
            ));
        }
        let bytes = fs::read(&path).map_err(|error| error.to_string())?;
        if bytes.len() > file::MAX_FILE {
            return Err(format!(
                "the connector file is larger than {} KiB",
                file::MAX_FILE / 1024
            ));
        }
        String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| String::from("the connector file is not valid UTF-8"))
    }

    pub(crate) fn list(&self) -> Result<Listing, String> {
        let entries = read_folder(&self.folder)?;
        if entries.is_empty() {
            return Ok(Listing::default());
        }
        let rows = if self.path.is_file() {
            self.with(all_rows)?
        } else {
            HashMap::new()
        };
        let mut listing = Listing::default();
        for (stem, read) in entries {
            let source = match read {
                Ok(source) => source,
                Err(error) => {
                    listing.broken.push(Broken { name: stem, error });
                    continue;
                }
            };
            match file::parse(&source) {
                Ok(meta) => {
                    if meta.name != stem {
                        listing.broken.push(Broken {
                            name: stem,
                            error: format!(
                                "file name does not match `meta.name` (`{}`)",
                                meta.name
                            ),
                        });
                        continue;
                    }
                    let hash = file::fingerprint(&source);
                    let grant_name = file::grant_name(&meta, &source);
                    let ask = rows
                        .get(&meta.name)
                        .map_or(Ask::Changes, |row| clamp_ask(row.ask));
                    let last_error = self.last_error(&meta.name);
                    listing.connectors.push(ScriptConnector {
                        name: meta.name.clone(),
                        meta,
                        source,
                        hash,
                        grant_name,
                        ask,
                        last_error,
                    });
                }
                Err(error) => {
                    listing.broken.push(Broken { name: stem, error });
                }
            }
        }
        listing
            .connectors
            .sort_by(|left, right| left.name.cmp(&right.name));
        listing
            .broken
            .sort_by(|left, right| left.name.cmp(&right.name));
        Ok(listing)
    }

    /// Reads and parses only `const meta` from `<name>.js` without opening SQLite.
    pub(crate) fn meta_only(&self, name: &str) -> Result<Option<ConnectorMeta>, String> {
        let Some(source) = self.read_file_checked(name)? else {
            return Ok(None);
        };
        let (meta, _) = file::parse_meta_only(&source)?;
        if meta.name != name {
            return Err(format!(
                "file name `{name}` does not match `meta.name` (`{}`)",
                meta.name
            ));
        }
        Ok(Some(meta))
    }

    pub(crate) fn get(&self, name: &str) -> Result<Option<ScriptConnector>, String> {
        let Some(source) = self.read_file_checked(name)? else {
            return Ok(None);
        };
        let meta = file::parse(&source)?;
        if meta.name != name {
            return Err(format!(
                "file name `{name}` does not match `meta.name` (`{}`)",
                meta.name
            ));
        }
        let hash = file::fingerprint(&source);
        let grant_name = file::grant_name(&meta, &source);
        let row = if self.path.is_file() {
            self.with(|conn| row_of(conn, name))?
        } else {
            None
        };
        let ask = row.map_or(Ask::Changes, |row| clamp_ask(row.ask));
        Ok(Some(ScriptConnector {
            name: meta.name.clone(),
            meta,
            source,
            hash,
            grant_name,
            ask,
            last_error: self.last_error(name),
        }))
    }

    #[cfg(test)]
    pub(crate) fn save(&self, draft: &Draft, now: i64) -> Result<(), String> {
        self.save_inner(draft, None, now)
    }

    pub(crate) fn save_checked(&self, draft: &Draft, adding: bool, now: i64) -> Result<(), String> {
        self.save_inner(draft, Some(adding), now)
    }

    fn save_inner(
        &self,
        draft: &Draft,
        checked_adding: Option<bool>,
        now: i64,
    ) -> Result<(), String> {
        if !crate::connector_add::script_name_fits(&draft.name) {
            return Err(format!(
                "`{}` is not a valid script connector name",
                draft.name
            ));
        }
        let _turn = Turn::wait(&self.lock)?;
        let entries = read_folder(&self.folder)?;
        let exists = entries.iter().any(|(stem, _)| stem == &draft.name);
        let current = self.read_file_checked(&draft.name)?;
        if let Some(adding) = checked_adding {
            if adding && (exists || current.is_some()) {
                return Err(format!(
                    "a script connector named `{}` was created while the card was open; ask again",
                    draft.name
                ));
            }
            if !adding {
                let current_hash = current.as_deref().map(file::fingerprint);
                if current_hash != draft.base_hash {
                    return Err(String::from(
                        "the connector changed since the card was shown, so nothing was saved; ask again",
                    ));
                }
            }
        }
        if !exists && entries.len() >= MAX_CONNECTORS {
            return Err(format!(
                "dotori keeps at most {MAX_CONNECTORS} script connectors; remove one first"
            ));
        }
        fs::create_dir_all(&self.folder).map_err(|error| error.to_string())?;
        replace(
            &self.file_path(&draft.name),
            draft.source.as_bytes(),
            fs::OpenOptions::new(),
        )?;
        let hash = file::fingerprint(&draft.source);
        self.with(|conn| {
            let prev = row_of(conn, &draft.name)?;
            let changed_ms = prev.as_ref().map_or(now, |row| now.max(row.changed_ms + 1));
            let (state, state_ms, ask, ask_ms) = match prev {
                Some(row) if !row.removed => {
                    (row.state, row.state_ms, clamp_ask(row.ask), row.ask_ms)
                }
                Some(row) => (String::from("{}"), 0, Ask::Changes, now.max(row.ask_ms + 1)),
                None => (String::from("{}"), 0, Ask::Changes, now),
            };
            upsert_row(
                conn,
                &draft.name,
                &Row {
                    hash,
                    changed_ms,
                    removed: false,
                    state,
                    state_ms,
                    ask,
                    ask_ms,
                },
            )?;
            versioned::bump(conn)
        })?;
        self.set_error(&draft.name, None);
        self.bump_notify();
        Ok(())
    }

    pub(crate) fn remove(&self, name: &str, now: i64) -> Result<Option<String>, String> {
        if !crate::connector_add::script_name_fits(name) {
            return Err(format!("`{name}` is not a valid script connector name"));
        }
        let _turn = Turn::wait(&self.lock)?;
        let path = self.file_path(name);
        let prior_grant = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() || !meta.file_type().is_file() => {
                return Err(format!(
                    "connector `{name}` must be a regular file, not a symbolic link or directory"
                ));
            }
            Ok(_) => self
                .read_file_checked(name)
                .ok()
                .flatten()
                .and_then(|source| {
                    file::parse_meta_only(&source)
                        .ok()
                        .map(|(meta, _)| file::grant_name(&meta, &source))
                }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.to_string()),
        };
        remove_regular_file(&path)?;
        self.with(|conn| {
            let prev = row_of(conn, name)?;
            let changed_ms = prev.as_ref().map_or(now, |row| now.max(row.changed_ms + 1));
            let ask_ms = prev.as_ref().map_or(now, |row| now.max(row.ask_ms + 1));
            upsert_row(
                conn,
                name,
                &Row {
                    hash: String::new(),
                    changed_ms,
                    removed: true,
                    state: String::from("{}"),
                    state_ms: 0,
                    ask: Ask::Changes,
                    ask_ms,
                },
            )?;
            versioned::bump(conn)
        })?;
        self.set_error(name, None);
        self.bump_notify();
        Ok(prior_grant)
    }

    pub(crate) fn set_ask(&self, name: &str, ask: Ask, now: i64) -> Result<Ask, String> {
        let _turn = Turn::wait(&self.lock)?;
        let ask = clamp_ask(ask);
        let Some(source) = self.read_file_checked(name)? else {
            return Err(format!("no script connector named `{name}`"));
        };
        let hash = file::fingerprint(&source);
        self.with(|conn| {
            let prev = row_of(conn, name)?;
            let ask_ms = prev.as_ref().map_or(now, |row| now.max(row.ask_ms + 1));
            let row = match prev {
                Some(mut row) if !row.removed => {
                    row.ask = ask;
                    row.ask_ms = ask_ms;
                    row
                }
                _ => Row {
                    hash,
                    changed_ms: now,
                    removed: false,
                    state: String::from("{}"),
                    state_ms: 0,
                    ask,
                    ask_ms,
                },
            };
            upsert_row(conn, name, &row)?;
            versioned::bump(conn)
        })?;
        self.bump_notify();
        Ok(ask)
    }

    pub(crate) fn state(&self, name: &str) -> Result<Map<String, Value>, String> {
        if !self.path.is_file() {
            return Ok(Map::new());
        }
        let row = self.with(|conn| row_of(conn, name))?;
        let Some(row) = row else {
            return Ok(Map::new());
        };
        if row.removed {
            return Ok(Map::new());
        }
        Ok(serde_json::from_str::<Value>(&row.state)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default())
    }

    pub(crate) fn save_state(
        &self,
        name: &str,
        state: &Map<String, Value>,
        now: i64,
    ) -> Result<(), String> {
        let _turn = Turn::wait(&self.lock)?;
        let serialized = serde_json::to_string(&Value::Object(state.clone()))
            .map_err(|error| error.to_string())?;
        self.with(|conn| {
            let Some(mut row) = row_of(conn, name)? else {
                return Ok(());
            };
            if row.removed {
                return Ok(());
            }
            row.state = serialized;
            row.state_ms = now.max(row.state_ms + 1);
            upsert_row(conn, name, &row)?;
            versioned::bump(conn)
        })
    }

    pub(crate) fn sync_disk(&self, now: i64) -> Result<bool, String> {
        let _turn = Turn::wait(&self.lock)?;
        let entries = read_folder(&self.folder)?;
        if entries.is_empty() && !self.path.is_file() {
            return Ok(false);
        }
        let mut changed = false;
        self.with(|conn| {
            let kept = all_rows(conn)?;
            let mut present = HashMap::new();
            for (name, read) in &entries {
                if !crate::connector_add::script_name_fits(name) {
                    continue;
                }
                if let Ok(source) = read {
                    present.insert(name.as_str(), file::fingerprint(source));
                }
            }
            for (name, hash) in &present {
                match kept.get(*name) {
                    Some(row) if !row.removed && row.hash == *hash => {}
                    Some(row) => {
                        let mut next = row.clone();
                        next.hash = hash.clone();
                        next.removed = false;
                        next.changed_ms = now.max(row.changed_ms + 1);
                        upsert_row(conn, name, &next)?;
                        changed = true;
                    }
                    None => {
                        upsert_row(
                            conn,
                            name,
                            &Row {
                                hash: hash.clone(),
                                changed_ms: now,
                                removed: false,
                                state: String::from("{}"),
                                state_ms: 0,
                                ask: Ask::Changes,
                                ask_ms: now,
                            },
                        )?;
                        changed = true;
                    }
                }
            }
            for (name, row) in &kept {
                if !row.removed && !present.contains_key(name.as_str()) {
                    let mut next = row.clone();
                    next.hash = String::new();
                    next.removed = true;
                    next.changed_ms = now.max(row.changed_ms + 1);
                    upsert_row(conn, name, &next)?;
                    changed = true;
                }
            }
            if changed {
                versioned::bump(conn)?;
            }
            Ok(())
        })?;
        if changed {
            self.bump_notify();
        }
        Ok(changed)
    }

    pub(crate) fn watch(self: Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut seen_db = {
                let store = Arc::clone(&self);
                tokio::task::spawn_blocking(move || store.db_changes().unwrap_or(0))
                    .await
                    .unwrap_or(0)
            };
            loop {
                time::sleep(WATCH_EVERY).await;
                let store = Arc::clone(&self);
                let result = tokio::task::spawn_blocking(move || {
                    let disk_changed = store.sync_disk(now_ms()).unwrap_or(false);
                    let db_now = store.db_changes().unwrap_or(0);
                    (disk_changed, db_now)
                })
                .await;
                if let Ok((disk_changed, db_now)) = result {
                    let db_changed = db_now != seen_db;
                    seen_db = db_now;
                    if !disk_changed && db_changed {
                        self.bump_notify();
                    }
                }
            }
        })
    }

    pub(super) fn file_path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.{EXTENSION}"))
    }
}

pub(super) fn remove_regular_file(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.file_type().is_file() => Err(
            String::from("refusing to remove non-regular connector file"),
        ),
        Ok(_) => fs::remove_file(path).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) type FolderEntry = (String, Result<String, String>);

pub(super) fn read_folder(folder: &Path) -> Result<Vec<FolderEntry>, String> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", folder.display())),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        let Some(stem) = file_name.strip_suffix(&format!(".{EXTENSION}")) else {
            continue;
        };
        if meta.len() > file::MAX_FILE as u64 {
            found.push((
                stem.to_owned(),
                Err(format!(
                    "the connector file is larger than {} KiB",
                    file::MAX_FILE / 1024
                )),
            ));
            continue;
        }
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(_) => continue,
        };
        if bytes.len() > file::MAX_FILE {
            found.push((
                stem.to_owned(),
                Err(format!(
                    "the connector file is larger than {} KiB",
                    file::MAX_FILE / 1024
                )),
            ));
            continue;
        }
        found.push((
            stem.to_owned(),
            Ok(String::from_utf8_lossy(&bytes).into_owned()),
        ));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

pub(super) fn all_rows(conn: &Connection) -> rusqlite::Result<HashMap<String, Row>> {
    let mut stmt = conn.prepare(
        "SELECT name, hash, changed_ms, removed, state, state_ms, ask, ask_ms FROM connectors",
    )?;
    let mapped = stmt.query_map([], |row| {
        let ask_text: String = row.get(6)?;
        Ok((
            row.get::<_, String>(0)?,
            Row {
                hash: row.get(1)?,
                changed_ms: row.get(2)?,
                removed: row.get::<_, i64>(3)? != 0,
                state: row.get(4)?,
                state_ms: row.get(5)?,
                ask: clamp_ask(parse_ask(&ask_text)),
                ask_ms: row.get(7)?,
            },
        ))
    })?;
    mapped.collect()
}

pub(super) fn row_of(conn: &Connection, name: &str) -> rusqlite::Result<Option<Row>> {
    conn.query_row(
        "SELECT hash, changed_ms, removed, state, state_ms, ask, ask_ms FROM connectors WHERE name = ?1",
        params![name],
        |row| {
            let ask_text: String = row.get(5)?;
            Ok(Row {
                hash: row.get(0)?,
                changed_ms: row.get(1)?,
                removed: row.get::<_, i64>(2)? != 0,
                state: row.get(3)?,
                state_ms: row.get(4)?,
                ask: clamp_ask(parse_ask(&ask_text)),
                ask_ms: row.get(6)?,
            })
        },
    )
    .optional()
}

pub(super) fn upsert_row(conn: &Connection, name: &str, row: &Row) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO connectors (name, hash, changed_ms, removed, state, state_ms, ask, ask_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT(name) DO UPDATE SET \
         hash = excluded.hash, changed_ms = excluded.changed_ms, removed = excluded.removed, \
         state = excluded.state, state_ms = excluded.state_ms, \
         ask = excluded.ask, ask_ms = excluded.ask_ms",
        params![
            name,
            row.hash,
            row.changed_ms,
            i64::from(row.removed),
            row.state,
            row.state_ms,
            clamp_ask(row.ask).id(),
            row.ask_ms,
        ],
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
