//! The settings file: one SQLite database of parts, each kept as JSON with the time it last
//! changed, opened once per file and process for reading and once for writing.

use std::collections::BTreeMap;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_connectors::versioned;
use dotori_connectors::versioned::bump;
use dotori_connectors::versioned::immediate;
use dotori_core::clock::now_ms;
use dotori_core::lock::locked;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::TransactionBehavior;
use rusqlite::params;
use serde_json::Map;
use serde_json::Value;

use super::Changed;
use super::RelaySettings;
use super::Settings;
use super::UNCHOSEN_MS;
use super::connector_of_time;
use super::connector_time;
use crate::settings_copies::SHARED_PARTS;

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS parts (\
    name TEXT PRIMARY KEY, \
    value TEXT NOT NULL\
);\
CREATE TABLE IF NOT EXISTS part_times (\
    name TEXT PRIMARY KEY, \
    changed_ms INTEGER NOT NULL\
);\
CREATE TABLE IF NOT EXISTS meta (\
    key TEXT PRIMARY KEY, \
    value INTEGER NOT NULL\
);";
const LANGUAGE: &str = "language";
const SUB_SESSIONS: &str = "sub_sessions";
const CHAT_AGENT: &str = "chat_agent";
const CONNECTORS: &str = "mcp";

/// Keeps at `path` the settings `parts` describes, each part as the JSON it is kept as.
#[cfg(test)]
pub(crate) fn kept_at(path: &Path, parts: Value) {
    serde_json::from_value::<Settings>(parts)
        .expect("settings")
        .save(path)
        .expect("saved");
    let_go(path);
}

/// A number that changes whenever the settings at `path` change, 0 before any were kept, or
/// `None` while they cannot be read. It is cheap enough to look at every second, because it reads
/// on the connection this process keeps open for reading the file.
pub(crate) fn changes(path: &Path) -> Option<i64> {
    if !path.exists() {
        return Some(0);
    }
    with(path, Use::Reading, |connection| {
        versioned::changes(connection).map_err(|error| error.to_string())
    })
    .ok()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Reading,
    Writing,
}

struct Opened {
    connection: Connection,
    file: Option<FileId>,
}

#[cfg(unix)]
type FileId = (u64, u64);

#[cfg(not(unix))]
type FileId = ();

#[cfg(unix)]
fn file_id(path: &Path) -> Option<FileId> {
    let found = std::fs::metadata(path).ok()?;
    Some((found.dev(), found.ino()))
}

#[cfg(not(unix))]
fn file_id(path: &Path) -> Option<FileId> {
    path.exists().then_some(())
}

type Held = Arc<Mutex<Option<Opened>>>;

static HELD: Mutex<BTreeMap<(PathBuf, Use), Held>> = Mutex::new(BTreeMap::new());

/// Closes the settings file at `path` as this process holds it open, so the file can be moved:
/// Windows moves no file that is open.
pub(crate) fn let_go(path: &Path) {
    locked(&HELD).retain(|(held, _), _| held != path);
}

fn with<T>(
    path: &Path,
    purpose: Use,
    work: impl FnOnce(&mut Connection) -> Result<T, String>,
) -> Result<T, String> {
    let held = Arc::clone(locked(&HELD).entry((path.to_owned(), purpose)).or_default());
    let mut connection = held.lock().unwrap_or_else(|poisoned| {
        held.clear_poison();
        let mut connection = poisoned.into_inner();
        *connection = None;
        connection
    });
    let file = file_id(path);
    if file.is_none()
        || connection
            .as_ref()
            .is_some_and(|opened| opened.file != file)
    {
        *connection = None;
    }
    if connection.is_none() {
        let opened = open(path)?;
        *connection = Some(Opened {
            connection: opened,
            file: file.or_else(|| file_id(path)),
        });
    }
    let done = work(&mut connection.as_mut().expect("opened").connection);
    if done.is_err() {
        *connection = None;
    }
    done.map_err(|error| format!("{}: {error}", path.display()))
}

const UPGRADES: &[versioned::Upgrade<'static>] = &[&chosen_asks, &shared_chat_agent];

/// The latest format of the file of settings this dotori reads.
#[cfg(feature = "window")]
pub(crate) fn format() -> i64 {
    versioned::format(UPGRADES)
}

fn open(path: &Path) -> Result<Connection, String> {
    versioned::open(path, "", SCHEMA, UPGRADES)
}

fn chosen_asks(connection: &Connection) -> rusqlite::Result<()> {
    let found: Option<String> = connection
        .query_row(
            "SELECT value FROM parts WHERE name = ?1",
            [CONNECTORS],
            |row| row.get(0),
        )
        .optional()?;
    let Some(mut connectors) = found.and_then(|found| serde_json::from_str::<Value>(&found).ok())
    else {
        return Ok(());
    };
    for connector in connectors.as_array_mut().into_iter().flatten() {
        if let Some(ask) = connector.get_mut("ask")
            && let Some(every) = ask.as_bool()
        {
            *ask = Value::from(if every { "every" } else { "never" });
        }
    }
    connection.execute(
        "UPDATE parts SET value = ?2 WHERE name = ?1",
        params![CONNECTORS, connectors.to_string()],
    )?;
    Ok(())
}

fn read_timed(connection: &Connection) -> Result<(Settings, BTreeMap<String, i64>), String> {
    let rows: Vec<(String, String)> = connection
        .prepare("SELECT name, value FROM parts")
        .and_then(|mut found| {
            found
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(|error| error.to_string())?;
    let times: BTreeMap<String, i64> = connection
        .prepare("SELECT name, changed_ms FROM part_times")
        .and_then(|mut found| {
            found
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(|error| error.to_string())?;
    let mut parts = Map::new();
    for (name, value) in rows {
        let value = serde_json::from_str(&value).map_err(|error| format!("{name}: {error}"))?;
        parts.insert(name, value);
    }
    let parts = without_old_sub_sessions(parts);
    let settings =
        serde_json::from_value(Value::Object(parts)).map_err(|error| error.to_string())?;
    Ok((settings, times))
}

fn shared_chat_agent(connection: &Connection) -> rusqlite::Result<()> {
    let found: Option<String> = connection
        .query_row(
            "SELECT value FROM parts WHERE name = ?1",
            [SUB_SESSIONS],
            |row| row.get(0),
        )
        .optional()?;
    let Some(mut sessions) = found.and_then(|found| serde_json::from_str::<Value>(&found).ok())
    else {
        return Ok(());
    };
    let Some(chosen) = sessions
        .as_object_mut()
        .and_then(|sessions| sessions.remove("chat"))
    else {
        return Ok(());
    };
    let kind = sessions
        .get("providers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|provider| provider.get("id") == Some(&chosen))
        .and_then(|provider| provider.get("kind"))
        .cloned();
    connection.execute(
        "UPDATE parts SET value = ?2 WHERE name = ?1",
        params![SUB_SESSIONS, sessions.to_string()],
    )?;
    let Some(kind) = kind else {
        eprintln!("dotori: the provider chosen to carry the conversation is gone, so none is");
        return Ok(());
    };
    let chosen_at: Option<i64> = connection
        .query_row(
            "SELECT changed_ms FROM part_times WHERE name = ?1",
            [SUB_SESSIONS],
            |row| row.get(0),
        )
        .optional()?;
    connection.execute(
        "INSERT OR REPLACE INTO parts (name, value) VALUES (?1, ?2)",
        params![CHAT_AGENT, kind.to_string()],
    )?;
    keep_time(connection, CHAT_AGENT, chosen_at.unwrap_or_else(now_ms))?;
    Ok(())
}

pub(super) fn without_old_sub_sessions(mut parts: Map<String, Value>) -> Map<String, Value> {
    parts.remove("dictation");
    let Some(sessions) = parts.get_mut("sub_sessions").and_then(Value::as_object_mut) else {
        return parts;
    };
    sessions.remove("default");
    let Some(providers) = sessions.get_mut("providers").and_then(Value::as_array_mut) else {
        return parts;
    };
    providers.retain(|provider| provider.get("kind").and_then(Value::as_str) != Some("llm"));
    parts
}

pub(super) fn write(
    path: &Path,
    work: impl FnOnce(&Connection) -> rusqlite::Result<usize>,
) -> Result<(), String> {
    with(path, Use::Writing, |connection| {
        immediate(connection, |connection| {
            if work(connection)? > 0 {
                bump(connection)?;
            }
            Ok(())
        })
        .map_err(|error| error.to_string())
    })
}

pub(super) fn put(
    connection: &Connection,
    name: &str,
    value: Option<&Value>,
    changed: Changed,
) -> rusqlite::Result<usize> {
    let old: Option<String> = connection
        .query_row("SELECT value FROM parts WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()?;
    let had = old.is_some();
    let count = match value {
        Some(value) => connection.execute(
            "INSERT INTO parts (name, value) VALUES (?1, ?2) \
             ON CONFLICT (name) DO UPDATE SET value = excluded.value \
             WHERE parts.value != excluded.value",
            params![name, value.to_string()],
        )?,
        None => connection.execute("DELETE FROM parts WHERE name = ?1", [name])?,
    };
    if count == 0 {
        return Ok(0);
    }
    let before: i64 = connection
        .query_row(
            "SELECT changed_ms FROM part_times WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let time = match changed {
        Changed::At(time) => time,
        Changed::Here if name == LANGUAGE && value.is_none() => before,
        Changed::Here if !had && unchosen(name, value) => before.max(UNCHOSEN_MS),
        Changed::Here => now_ms().max(before.saturating_add(1)),
    };
    if time != before {
        keep_time(connection, name, time)?;
    }
    if name == CONNECTORS && changed == Changed::Here {
        stamp_connectors(connection, old.as_deref(), value)?;
    }
    Ok(count)
}

fn keep_time(connection: &Connection, key: &str, time: i64) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO part_times (name, changed_ms) VALUES (?1, ?2) \
         ON CONFLICT (name) DO UPDATE SET changed_ms = excluded.changed_ms",
        params![key, time],
    )
}

fn stamp_connectors(
    connection: &Connection,
    old: Option<&str>,
    new: Option<&Value>,
) -> rusqlite::Result<()> {
    let listed = |value: Option<Value>| -> BTreeMap<String, RelaySettings> {
        value
            .and_then(|value| serde_json::from_value::<Vec<RelaySettings>>(value).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|connector| (connector.name.clone(), connector))
            .collect()
    };
    let old = listed(old.and_then(|old| serde_json::from_str(old).ok()));
    let new = listed(new.cloned());
    let names: std::collections::BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    for name in names {
        let (before, after) = (old.get(name), new.get(name));
        if before == after || !before.into_iter().chain(after).any(RelaySettings::shared) {
            continue;
        }
        let key = connector_time(name);
        let stamped: i64 = connection
            .query_row(
                "SELECT changed_ms FROM part_times WHERE name = ?1",
                [&key],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        keep_time(connection, &key, now_ms().max(stamped.saturating_add(1)))?;
    }
    Ok(())
}

/// Takes everything that belongs to this PC alone out of the settings file at `path`, which
/// should be a copy: the parts the PCs do not share, and the connectors that stay on one PC.
pub(crate) fn leave_only_shared(path: &Path) -> Result<(), String> {
    leave_only(path, true)
}

/// Takes everything the PCs share out of the settings file at `path`, with when it changed, so a
/// PC that links next gives its own.
pub(crate) fn leave_only_own(path: &Path) -> Result<(), String> {
    leave_only(path, false)
}

fn leave_only(path: &Path, shared: bool) -> Result<(), String> {
    let connection = open(path)?;
    immediate(&connection, |connection| {
        let found: Option<String> = connection
            .query_row(
                "SELECT value FROM parts WHERE name = ?1",
                [CONNECTORS],
                |row| row.get(0),
            )
            .optional()?;
        let found: Vec<RelaySettings> = found
            .map(|found| serde_json::from_str(&found))
            .transpose()
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?
            .unwrap_or_default();
        let (stays, goes): (Vec<_>, Vec<_>) = found
            .into_iter()
            .partition(|connector| connector.shared() == shared);
        connection.execute(
            "UPDATE parts SET value = ?2 WHERE name = ?1",
            params![CONNECTORS, serde_json::json!(stays).to_string()],
        )?;
        let named = |list: &[RelaySettings], name: &str| list.iter().any(|one| one.name == name);
        for table in ["parts", "part_times"] {
            let names: Vec<String> = connection
                .prepare(&format!("SELECT name FROM {table}"))?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for name in names {
                let kept = match connector_of_time(&name) {
                    Some(connector) if shared => !named(&goes, connector),
                    Some(connector) => named(&stays, connector),
                    None => name == CONNECTORS || SHARED_PARTS.contains(&name.as_str()) == shared,
                };
                if !kept {
                    connection.execute(&format!("DELETE FROM {table} WHERE name = ?1"), [name])?;
                }
            }
        }
        Ok(())
    })
    .and_then(|()| connection.execute_batch("PRAGMA journal_mode = DELETE; VACUUM"))
    .map_err(|error| format!("{}: {error}", path.display()))
}

/// Makes the settings file at `path` hold what the PCs share as it holds it now, and what belongs
/// to one PC alone as the file at `own` holds it.
pub(crate) fn take_own_of(path: &Path, own: &Path) -> Result<(), String> {
    leave_only(path, true)?;
    let (parts, times) = {
        let connection = open(own)?;
        rows::<String>(&connection, "parts", "value")
            .and_then(|parts| Ok((parts, rows::<i64>(&connection, "part_times", "changed_ms")?)))
            .map_err(|error| format!("{}: {error}", own.display()))?
    };
    let listed = |value: Option<&String>| -> Result<Vec<RelaySettings>, String> {
        value.map_or_else(
            || Ok(Vec::new()),
            |value| serde_json::from_str(value).map_err(|error| error.to_string()),
        )
    };
    let owned: Vec<RelaySettings> = listed(parts.get(CONNECTORS))?
        .into_iter()
        .filter(|connector| !connector.shared())
        .collect();
    change_closed(path, |connection| {
        let ours = rows::<String>(connection, "parts", "value")?;
        let mut connectors = listed(ours.get(CONNECTORS)).map_err(unreadable)?;
        connectors.retain(|shared| !owned.iter().any(|own| own.name == shared.name));
        connectors.extend(owned);
        connection.execute(
            "INSERT OR REPLACE INTO parts (name, value) VALUES (?1, ?2)",
            params![CONNECTORS, serde_json::json!(connectors).to_string()],
        )?;
        for (name, value) in &parts {
            if name != CONNECTORS && !SHARED_PARTS.contains(&name.as_str()) {
                connection.execute(
                    "INSERT OR REPLACE INTO parts (name, value) VALUES (?1, ?2)",
                    params![name, value],
                )?;
            }
        }
        for (name, time) in &times {
            if connector_of_time(name).is_none() && !SHARED_PARTS.contains(&name.as_str()) {
                keep_time(connection, name, *time)?;
            }
        }
        Ok(())
    })
}

/// Gives every part the PCs share that the settings file at `path` holds with no time the time
/// `at`, as a PC takes only what has one.
#[cfg(feature = "window")]
pub(crate) fn time_shared(path: &Path, at: i64) -> Result<(), String> {
    change_closed(path, |connection| {
        let parts = rows::<String>(connection, "parts", "value")?;
        let times = rows::<i64>(connection, "part_times", "changed_ms")?;
        let connectors: Vec<RelaySettings> = parts
            .get(CONNECTORS)
            .map(|found| serde_json::from_str(found))
            .transpose()
            .map_err(|error| unreadable(error.to_string()))?
            .unwrap_or_default();
        let named = parts
            .keys()
            .filter(|name| SHARED_PARTS.contains(&name.as_str()))
            .cloned()
            .chain(
                connectors
                    .iter()
                    .filter(|connector| connector.shared())
                    .map(|connector| connector_time(&connector.name)),
            );
        for name in named {
            if times.get(&name).is_none_or(|time| *time <= 0) {
                keep_time(connection, &name, at)?;
            }
        }
        Ok(())
    })
}

fn change_closed(
    path: &Path,
    work: impl FnOnce(&Connection) -> rusqlite::Result<()>,
) -> Result<(), String> {
    immediate(&open(path)?, |connection| work(connection))
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn unreadable(error: String) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(error.into())
}

fn rows<T: rusqlite::types::FromSql>(
    connection: &Connection,
    table: &str,
    column: &str,
) -> rusqlite::Result<BTreeMap<String, T>> {
    connection
        .prepare(&format!("SELECT name, {column} FROM {table}"))?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

fn unchosen(name: &str, value: Option<&Value>) -> bool {
    name == LANGUAGE
        || Settings::default()
            .parts()
            .is_ok_and(|defaults| defaults.get(name) == value)
}

impl Settings {
    /// The settings kept at `path`. Without the file, every default.
    pub(crate) fn load(path: &Path) -> Result<Self, String> {
        Ok(Self::load_timed(path)?.0)
    }

    /// The settings kept at `path` with the time each part last changed, in milliseconds since
    /// the Unix epoch, both read as of one moment. A part never changed has no time.
    pub(crate) fn load_timed(path: &Path) -> Result<(Self, BTreeMap<String, i64>), String> {
        if !path.exists() {
            return Ok((Self::default(), BTreeMap::new()));
        }
        with(path, Use::Reading, |connection| {
            let snapshot = connection
                .unchecked_transaction()
                .map_err(|error| error.to_string())?;
            read_timed(&snapshot)
        })
    }

    /// Takes parts from another PC into the settings at `path`, deciding and keeping them in one
    /// write that keeps every other writer out, so a change saved here meanwhile is never lost.
    /// `choose` gets the settings with each part's time as they stand and changes the parts it
    /// takes, naming each with the time the other PC changed it. It may also change the times of
    /// the connectors it takes, which are kept as it leaves them. Says whether any was taken.
    pub(crate) fn take_parts(
        path: &Path,
        choose: impl FnOnce(&mut Self, &mut BTreeMap<String, i64>) -> Vec<(&'static str, i64)>,
    ) -> Result<bool, String> {
        with(path, Use::Writing, |connection| {
            let held = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|error| error.to_string())?;
            let (mut settings, before) = read_timed(&held)?;
            let mut times = before.clone();
            let taken = choose(&mut settings, &mut times);
            let fresh = settings.parts()?;
            let mut changed = 0;
            for (name, time) in &taken {
                changed += put(&held, name, fresh.get(*name), Changed::At(*time))
                    .map_err(|error| error.to_string())?;
            }
            for (key, time) in &times {
                if connector_of_time(key).is_some() && before.get(key) != Some(time) {
                    changed += keep_time(&held, key, *time).map_err(|error| error.to_string())?;
                }
            }
            if changed == 0 {
                return Ok(false);
            }
            bump(&held)
                .and_then(|()| held.commit())
                .map_err(|error| error.to_string())?;
            Ok(true)
        })
    }

    /// Changes the settings at `path` as `change` says and keeps the part `name`, reading and
    /// keeping it in one write that keeps every other writer out, so a change another process
    /// saved meanwhile is never lost. Gives what `change` gave.
    pub(crate) fn change_part<T>(
        path: &Path,
        name: &str,
        change: impl FnOnce(&mut Self) -> T,
    ) -> Result<T, String> {
        with(path, Use::Writing, |connection| {
            let held = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|error| error.to_string())?;
            let (mut settings, _) = read_timed(&held)?;
            let changed = change(&mut settings);
            let fresh = settings.parts()?;
            if put(&held, name, fresh.get(name), Changed::Here)
                .map_err(|error| error.to_string())?
                > 0
            {
                bump(&held).map_err(|error| error.to_string())?;
            }
            held.commit().map_err(|error| error.to_string())?;
            Ok(changed)
        })
    }

    /// Keeps every part of these settings at `path`, in place of what was there.
    #[cfg(test)]
    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let fresh = self.parts()?;
        write(path, |connection| {
            let mut names: Vec<String> = connection
                .prepare("SELECT name FROM parts")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            names.extend(fresh.keys().cloned());
            names.sort();
            names.dedup();
            let mut changed = 0;
            for name in &names {
                changed += put(connection, name, fresh.get(name), Changed::Here)?;
            }
            Ok(changed)
        })
    }

    /// Keeps only the parts named in `parts` from these settings at `path`, leaving the others
    /// as they are. A part these settings leave out is taken away. Each part that changes is
    /// kept with the time it changed, in the same write as its value.
    pub(crate) fn save_parts(&self, path: &Path, parts: &[&str]) -> Result<(), String> {
        let fresh = self.parts()?;
        write(path, |connection| {
            let mut changed = 0;
            for name in parts {
                changed += put(connection, name, fresh.get(*name), Changed::Here)?;
            }
            Ok(changed)
        })
    }

    fn parts(&self) -> Result<Map<String, Value>, String> {
        match serde_json::to_value(self).map_err(|error| error.to_string())? {
            Value::Object(parts) => Ok(parts),
            _ => Err(String::from("the settings are not made of parts")),
        }
    }
}

#[cfg(test)]
#[path = "store.test.rs"]
mod tests;
