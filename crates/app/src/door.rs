use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use crate::pc_store::PcStore;

/// The door of the daemon, which every window and the MCP server reach it at.
pub(crate) const DAEMON: &str = "daemon";
/// The door of the process that holds the windows, which another launch asks for a window at.
pub(crate) const WINDOWS: &str = "windows";
/// The door of the browser's screen, which the daemon opens for the chat window and the room
/// cards, wherever the browser is.
pub(crate) const SCREEN: &str = "screen";
/// The door of this PC's own browser screen, which the MCP server opens for the daemon.
pub(crate) const BROWSER_SCREEN: &str = "browser_screen";

/// Where a running process is reached on this PC: a port on 127.0.0.1 and the token it asks
/// for. The process keeps it in this PC's store while it runs, where only the user can read it,
/// because the token lets the caller speak as the owner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Door {
    pub(crate) port: u16,
    pub(crate) token: Secret<String>,
}

impl Door {
    /// The door of the process `name`, or why it cannot be reached.
    pub(crate) fn read(store: &PcStore, name: &str) -> Result<Self, String> {
        store
            .door(name)?
            .ok_or_else(|| format!("dotori is not running (no {name} door)"))
    }
}

/// 128 bits from the operating system's random source, as hex.
pub(crate) fn random_hex() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| format!("no random source: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A new token for a door, an MCP server or a window, which must never be printed.
pub(crate) fn token() -> Result<Secret<String>, String> {
    random_hex().map(Secret::new)
}

#[cfg(test)]
#[path = "door.test.rs"]
mod tests;
