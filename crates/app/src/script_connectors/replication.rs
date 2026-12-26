//! Per-connector LWW replication across linked PCs. File changes (`changed_ms`), runtime state
//! (`state_ms`), and ask policy (`ask_ms`) merge independently so state writes never overwrite
//! newer code edits or resurrect deletions, and a fresh PC with no connectors deletes nothing.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_core::clock::now_ms;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::connector_add;
use crate::lock::Turn;
use crate::replace::replace;
use crate::settings::Ask;

use super::FUTURE_TAKEN_MS;
use super::MAX_CONNECTORS;
use super::Row;
use super::ScriptConnectors;
use super::all_rows;
use super::clamp_ask;
use super::file;
use super::read_folder;
use super::row_of;
use super::upsert_row;

const TOPIC: &str = "script_connectors";
const LOOK_EVERY: Duration = Duration::from_secs(20);

/// One script connector record as sent between linked PCs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ConnectorCopy {
    pub(crate) name: String,
    pub(crate) changed_ms: i64,
    pub(crate) removed: bool,
    pub(crate) source: String,
    pub(crate) state: String,
    pub(crate) state_ms: i64,
    pub(crate) ask: String,
    pub(crate) ask_ms: i64,
}

/// Outcome of applying another PC's script connectors.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Taken {
    pub(crate) changed: bool,
    pub(crate) refused: Vec<String>,
}

impl ScriptConnectors {
    pub(crate) fn copies(&self) -> Result<Vec<ConnectorCopy>, String> {
        let now = now_ms();
        let _ = self.sync_disk(now);
        let rows = self.with(all_rows)?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let mut copies = Vec::with_capacity(rows.len());
        for (name, row) in rows {
            let source = if row.removed {
                String::new()
            } else {
                fs::read_to_string(self.file_path(&name)).unwrap_or_default()
            };
            copies.push(ConnectorCopy {
                name,
                changed_ms: row.changed_ms,
                removed: row.removed,
                source,
                state: row.state,
                state_ms: row.state_ms,
                ask: clamp_ask(row.ask).id().to_owned(),
                ask_ms: row.ask_ms,
            });
        }
        copies.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(copies)
    }

    pub(crate) fn take(&self, copies: &[ConnectorCopy], now: i64) -> Result<Taken, String> {
        const MAX_TOMBSTONES: usize = 200;
        if copies.is_empty() {
            return Ok(Taken::default());
        }
        let _turn = Turn::wait(&self.lock)?;
        let mut taken = Taken::default();
        let latest_allowed = now.saturating_add(FUTURE_TAKEN_MS);
        let active_count = read_folder(&self.folder)?.len();
        let mut added = 0usize;
        let existing_tombstones = if self.path.is_file() {
            self.with(all_rows)?
                .values()
                .filter(|row| row.removed)
                .count()
        } else {
            0
        };
        let mut added_tombstones = 0usize;
        for copy in copies {
            if !connector_add::script_name_fits(&copy.name) {
                taken
                    .refused
                    .push(format!("{}: invalid connector name", copy.name));
                continue;
            }
            if copy.changed_ms <= 0 {
                taken
                    .refused
                    .push(format!("{}: non-positive changed_ms", copy.name));
                continue;
            }
            if copy.changed_ms > latest_allowed
                || copy.state_ms > latest_allowed
                || copy.ask_ms > latest_allowed
            {
                taken
                    .refused
                    .push(format!("{}: timestamp too far in the future", copy.name));
                continue;
            }
            let Some(incoming_ask) = super::parse_ask_strict(&copy.ask) else {
                taken
                    .refused
                    .push(format!("{}: invalid ask policy `{}`", copy.name, copy.ask));
                continue;
            };
            if !copy.removed && copy.state.chars().count() > dotori_mcp::connector::LONGEST_STATE {
                taken
                    .refused
                    .push(format!("{}: state exceeds size limit", copy.name));
                continue;
            }
            if !copy.removed
                && let Err(error) = file::parse(&copy.source).and_then(|meta| {
                    if meta.name != copy.name {
                        Err(format!(
                            "name `{}` does not match `meta.name` (`{}`)",
                            copy.name, meta.name
                        ))
                    } else {
                        Ok(())
                    }
                })
            {
                taken.refused.push(format!("{}: {error}", copy.name));
                continue;
            }
            let existing = if self.path.is_file() {
                self.with(|conn| row_of(conn, &copy.name))?
            } else {
                None
            };
            if existing.is_none()
                && copy.removed
                && existing_tombstones + added_tombstones >= MAX_TOMBSTONES
            {
                taken
                    .refused
                    .push(format!("{}: tombstone limit reached", copy.name));
                continue;
            }
            if existing.as_ref().is_none_or(|row| row.removed)
                && !copy.removed
                && active_count + added >= MAX_CONNECTORS
            {
                taken.refused.push(format!(
                    "{}: connector limit ({MAX_CONNECTORS}) reached",
                    copy.name
                ));
                continue;
            }
            let incoming_hash = if copy.removed {
                String::new()
            } else {
                file::fingerprint(&copy.source)
            };
            let mut next = match existing.clone() {
                Some(row) => row,
                None => Row {
                    hash: String::new(),
                    changed_ms: 0,
                    removed: true,
                    state: String::from("{}"),
                    state_ms: 0,
                    ask: Ask::Changes,
                    ask_ms: 0,
                },
            };
            let mut row_changed = false;
            if copy.changed_ms > next.changed_ms {
                if copy.removed {
                    let path = self.file_path(&copy.name);
                    if path.exists() {
                        fs::remove_file(&path).map_err(|error| error.to_string())?;
                    }
                    if existing.is_none() {
                        added_tombstones += 1;
                    }
                    next.hash = String::new();
                    next.removed = true;
                    next.changed_ms = copy.changed_ms;
                    next.state = String::from("{}");
                    next.state_ms = 0;
                    self.set_error(&copy.name, None);
                    row_changed = true;
                } else {
                    fs::create_dir_all(&self.folder).map_err(|error| error.to_string())?;
                    replace(
                        &self.file_path(&copy.name),
                        copy.source.as_bytes(),
                        fs::OpenOptions::new(),
                    )?;
                    if existing.as_ref().is_none_or(|row| row.removed) {
                        added += 1;
                    }
                    next.hash = incoming_hash.clone();
                    next.removed = false;
                    next.changed_ms = copy.changed_ms;
                    self.set_error(&copy.name, None);
                    row_changed = true;
                }
            }
            if !next.removed
                && !copy.removed
                && next.hash == incoming_hash
                && copy.state_ms > next.state_ms
                && serde_json::from_str::<Value>(&copy.state)
                    .ok()
                    .is_some_and(|v| v.is_object())
            {
                next.state = copy.state.clone();
                next.state_ms = copy.state_ms;
                row_changed = true;
            }
            if copy.ask_ms > next.ask_ms {
                next.ask = clamp_ask(incoming_ask);
                next.ask_ms = copy.ask_ms;
                row_changed = true;
            }
            if row_changed {
                self.with(|conn| {
                    upsert_row(conn, &copy.name, &next)?;
                    dotori_connectors::versioned::bump(conn)
                })?;
                taken.changed = true;
            }
        }
        if taken.changed {
            self.bump_notify();
        }
        Ok(taken)
    }
}

/// Takes what another PC says about script connectors. Says whether it was about them.
pub(crate) fn hear(connectors: &Arc<ScriptConnectors>, hub: &Arc<Hub>, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            let (connectors, hub, key) = (
                Arc::clone(connectors),
                Arc::clone(hub),
                heard.public_key.clone(),
            );
            tokio::task::spawn_blocking(move || {
                if let Ok(copies) = connectors.copies()
                    && !copies.is_empty()
                {
                    hub.send(&key, json!({ "kind": TOPIC, "connectors": copies }));
                }
            });
            false
        }
        Some(TOPIC) => {
            let copies = heard
                .message
                .get("connectors")
                .and_then(|value| serde_json::from_value::<Vec<ConnectorCopy>>(value.clone()).ok());
            let (connectors, device) = (Arc::clone(connectors), heard.device.clone());
            if let Some(copies) = copies {
                tokio::task::spawn_blocking(move || match connectors.take(&copies, now_ms()) {
                    Ok(taken) => {
                        for refused in taken.refused {
                            eprintln!(
                                "dotori: a script connector from {device} was left out: {refused}"
                            );
                        }
                    }
                    Err(error) => {
                        eprintln!("dotori: script connectors from {device} were not kept: {error}");
                    }
                });
            }
            true
        }
        _ => false,
    }
}

/// Broadcasts this PC's script connectors when they change or on periodic scan.
pub(crate) async fn share(connectors: Arc<ScriptConnectors>, hub: Arc<Hub>) {
    let mut sent: Option<Vec<ConnectorCopy>> = {
        let store = Arc::clone(&connectors);
        tokio::task::spawn_blocking(move || store.copies())
            .await
            .ok()
            .and_then(Result::ok)
    };
    let mut changes = connectors.subscribe();
    let mut every = time::interval(LOOK_EVERY);
    loop {
        tokio::select! {
            _ = every.tick() => {}
            res = changes.changed() => {
                if res.is_err() {
                    return;
                }
            }
        }
        let store = Arc::clone(&connectors);
        let Some(copies) = tokio::task::spawn_blocking(move || store.copies())
            .await
            .ok()
            .and_then(Result::ok)
        else {
            continue;
        };
        if !copies.is_empty() && sent.as_ref() != Some(&copies) {
            hub.broadcast(&json!({ "kind": TOPIC, "connectors": copies }));
            sent = Some(copies);
        }
    }
}
