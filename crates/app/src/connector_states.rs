//! How each relayed MCP server is doing, as the processes that relay them last saw it. The MCP
//! server writes the servers every session shares and the daemon those that ask the owner, each
//! to a file of its own, and the settings window reads both.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use dotori_mcp::relay::State;
use dotori_mcp::relay::States;
use serde_json::Value;
use serde_json::json;

use crate::home::Home;

/// Keeps `states` in `path`, replacing what was there.
pub(crate) fn write(path: &Path, states: &[(String, State)]) {
    let kept: serde_json::Map<String, Value> = states
        .iter()
        .map(|(name, state)| {
            let value = match state {
                State::Connected { tools } => json!({ "state": "connected", "tools": tools }),
                State::NeedsLogin => json!({ "state": "needs_login" }),
                State::Failed(why) => json!({ "state": "failed", "why": why }),
            };
            (name.clone(), value)
        })
        .collect();
    let text = Value::Object(kept).to_string();
    let fresh = path.with_extension("json.new");
    if let Err(error) = std::fs::write(&fresh, text).and_then(|()| std::fs::rename(&fresh, path)) {
        eprintln!("dotori: how the MCP servers are doing was not kept: {error}");
    }
}

/// Rewrites `path` whenever `states` change, so a login a server turns away during a tool call
/// shows in the settings window without waiting for the next connect.
pub(crate) fn follow(path: PathBuf, states: States) -> tokio::task::JoinHandle<()> {
    let mut changes = states.subscribe();
    tokio::spawn(async move {
        while changes.changed().await.is_ok() {
            write(&path, &states.get());
        }
    })
}

/// Every server's state the relaying processes wrote, by the server's name.
pub(crate) fn read(home: &Home) -> BTreeMap<String, State> {
    let mut states = BTreeMap::new();
    for asked in [false, true] {
        let Ok(text) = std::fs::read_to_string(home.connector_states(asked)) else {
            continue;
        };
        let Ok(Value::Object(kept)) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        for (name, value) in kept {
            let state = match value.get("state").and_then(Value::as_str) {
                Some("connected") => State::Connected {
                    tools: value
                        .get("tools")
                        .and_then(Value::as_u64)
                        .and_then(|tools| usize::try_from(tools).ok())
                        .unwrap_or(0),
                },
                Some("needs_login") => State::NeedsLogin,
                Some("failed") => State::Failed(
                    value
                        .get("why")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                ),
                _ => continue,
            };
            states.insert(name, state);
        }
    }
    states
}

#[cfg(test)]
#[path = "connector_states.test.rs"]
mod tests;
