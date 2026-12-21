use std::path::PathBuf;
use std::time::Duration;

use dotori_secret::Secret;

pub(crate) use dotori_link::door::Door;
pub(crate) use dotori_link::door::Name;

use crate::home::Home;
use crate::lock::Exclusive;
use crate::pc_store::PcStore;

/// A process that opens doors other processes find in this PC's store, and holds a lock while it
/// runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opener {
    /// The daemon, with the doors of the app channel and the browser's screen.
    Daemon,
    /// The process that holds the windows, with the door another launch asks for a window at.
    Windows,
}

impl Opener {
    fn doors(self) -> &'static [Name] {
        match self {
            Self::Daemon => &[Name::Daemon, Name::Screen],
            Self::Windows => &[Name::Windows],
        }
    }

    pub(crate) fn lock(self, home: &Home) -> PathBuf {
        match self {
            Self::Daemon => home.lock(),
            Self::Windows => home.windows_lock(),
        }
    }

    /// Takes the lock when it is free, trying again until `within` passes, and at once forgets
    /// the doors a process of this kind left, before anything else: a process that held the lock
    /// before is gone, so a door it left would only lead to whatever took its port since.
    pub(crate) fn take_within(
        self,
        home: &Home,
        within: Duration,
    ) -> Result<Option<Exclusive>, String> {
        let Some(lock) = Exclusive::try_take_within(&self.lock(home), within)? else {
            return Ok(None);
        };
        PcStore::new(home).forget_doors(self.doors())?;
        Ok(Some(lock))
    }

    /// Takes the lock like [`Opener::take_within`] without waiting, and fails when another
    /// process holds it.
    pub(crate) fn take(self, home: &Home) -> Result<Exclusive, String> {
        self.take_within(home, Duration::ZERO)?
            .ok_or_else(|| String::from("dotori is already running"))
    }
}

/// The door `name` in `store`, or why it cannot be reached.
pub(crate) fn read(store: &PcStore, name: Name) -> Result<Door, String> {
    store
        .door(name)?
        .ok_or_else(|| format!("dotori is not running (no {} door)", name.code()))
}

/// 128 bits from the operating system's random source, as hex.
pub(crate) fn random_hex() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| format!("no random source: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A new token for an MCP server or a window, which must never be printed.
pub(crate) fn token() -> Result<Secret<String>, String> {
    random_hex().map(Secret::new)
}

#[cfg(test)]
#[path = "door.test.rs"]
mod tests;
