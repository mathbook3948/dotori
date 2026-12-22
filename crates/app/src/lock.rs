use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::fs::TryLockError;
use std::path::Path;
use std::thread;
use std::time::Duration;
use std::time::Instant;

const RETRY: Duration = Duration::from_millis(10);
const CHECK: Duration = Duration::from_millis(200);

/// Held for as long as the process that took it runs, so a second process cannot share what it
/// guards.
#[derive(Debug)]
pub(crate) struct Exclusive {
    _file: File,
}

impl Exclusive {
    /// Takes the lock when it is free, and gives `None` when another process holds it.
    pub(crate) fn try_take(path: &Path) -> Result<Option<Self>, String> {
        let file = open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(format!("{}: {error}", path.display())),
        }
    }

    /// Takes the lock like `try_take`, trying again until `within` passes. A check with `held`
    /// holds the lock for a moment, so one refusal does not mean another process keeps it, and
    /// the tries go on at least as long as such a check can last.
    pub(crate) fn try_take_within(path: &Path, within: Duration) -> Result<Option<Self>, String> {
        let until = Instant::now() + within.max(CHECK);
        loop {
            if let Some(lock) = Self::try_take(path)? {
                return Ok(Some(lock));
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            thread::sleep(RETRY);
        }
    }

    /// Whether a process holds the lock right now. The check itself holds the lock while it
    /// looks, far shorter than the time `try_take_within` keeps trying for.
    pub(crate) fn held(path: &Path) -> Result<bool, String> {
        if !path.exists() {
            return Ok(false);
        }
        let file = open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(format!("{}: {error}", path.display())),
        }
    }
}

fn open(path: &Path) -> Result<File, String> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
#[path = "lock.test.rs"]
mod tests;
