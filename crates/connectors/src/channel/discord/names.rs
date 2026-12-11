//! The names Discord shows for servers, channels and threads. Each is looked up when first asked
//! for, kept a while, and replaced at once when the gateway says it changed.

use std::time::Duration;

use serde_json::Value;

use crate::channel::room::Kept;
use crate::channel::room::Room;

const FRESH: Duration = Duration::from_secs(10 * 60);
const VOICE: u64 = 2;
const STAGE: u64 = 13;
const THREADS: [u64; 3] = [10, 11, 12];

/// What Discord has said about the servers and channels asked for so far.
#[derive(Debug)]
pub(crate) struct Names {
    servers: Kept<String, String>,
    channels: Kept<String, Known>,
}

#[derive(Clone, Debug)]
struct Known {
    name: String,
    kind: u64,
    server: Option<String>,
    parent: Option<String>,
}

/// A channel's room, or what must be looked up before it can be named.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Named {
    Room(Room),
    Channel(String),
    Server(String),
}

impl Names {
    pub(crate) fn new() -> Self {
        Self {
            servers: Kept::new(FRESH),
            channels: Kept::new(FRESH),
        }
    }

    /// Takes the name a gateway event or an answer of the HTTP API carries about a server or
    /// a channel, if it carries one.
    pub(crate) fn heard(&mut self, kind: &str, data: &Value) {
        match kind {
            "GUILD_CREATE" | "GUILD_UPDATE" => self.server(data),
            "CHANNEL_CREATE" | "CHANNEL_UPDATE" | "THREAD_CREATE" | "THREAD_UPDATE" => {
                self.channel(data);
            }
            _ => {}
        }
    }

    pub(crate) fn server(&mut self, server: &Value) {
        let text = |key: &str| server.get(key).and_then(Value::as_str);
        if let (Some(id), Some(name)) = (text("id"), text("name")) {
            self.servers.put(id.to_owned(), name.to_owned());
        }
    }

    pub(crate) fn channel(&mut self, channel: &Value) {
        let text = |key: &str| {
            channel
                .get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let (Some(id), Some(name)) = (text("id"), text("name")) else {
            return;
        };
        self.channels.put(
            id,
            Known {
                name,
                kind: channel.get("type").and_then(Value::as_u64).unwrap_or(0),
                server: text("guild_id"),
                parent: text("parent_id"),
            },
        );
    }

    /// The room of the server channel `channel`, or the first thing still to look up.
    pub(crate) fn named(&self, channel: &str) -> Named {
        let Some(known) = self.channels.get(&channel.to_owned()) else {
            return Named::Channel(channel.to_owned());
        };
        let (room, thread) = match &known.parent {
            Some(parent) if THREADS.contains(&known.kind) => {
                let Some(outer) = self.channels.get(parent) else {
                    return Named::Channel(parent.clone());
                };
                (outer, Some(known.name.clone()))
            }
            _ => (known.clone(), None),
        };
        let group = match &known.server {
            Some(server) => match self.servers.get(server) {
                Some(name) => Some(name),
                None => return Named::Server(server.clone()),
            },
            None => None,
        };
        let name = if matches!(room.kind, VOICE | STAGE) {
            room.name
        } else {
            format!("#{}", room.name)
        };
        Named::Room(Room::Shared {
            group,
            name,
            thread,
        })
    }
}

#[cfg(test)]
#[path = "names.test.rs"]
mod tests;
