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
    /// holds a shared lock for a moment, so one refusal does not mean another process keeps it,
    /// and the tries go on at least as long as such a check can last.
    pub(crate) fn try_take_within(path: &Path, within: Duration) -> Result<Option<Self>, String> {
        let until = Instant::now() + within.max(CHECK);
        let mut wait = Duration::ZERO;
        loop {
            if let Some(lock) = Self::try_take(path)? {
                return Ok(Some(lock));
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            if wait.is_zero() {
                thread::yield_now();
                wait = Duration::from_millis(1);
            } else {
                thread::sleep(wait);
                wait = (wait * 2).min(RETRY);
            }
        }
    }

    /// Whether a process holds the lock right now. The check itself holds a shared lock while it
    /// looks, so concurrent checks do not mistake each other for a holder and stay far shorter
    /// than the time `try_take_within` keeps trying for.
    pub(crate) fn held(path: &Path) -> Result<bool, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(format!("{}: {error}", path.display())),
        };
        match file.try_lock_shared() {
            Ok(()) => {
                let _ = file.unlock();
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(error)) => Err(format!("{}: {error}", path.display())),
        }
    }
}

/// A turn at what several processes change, held until it is dropped. Each process that asks
/// waits in line at the operating system for as long as the ones before it take, so none is
/// turned away for having waited too long.
#[derive(Debug)]
pub(crate) struct Turn {
    _file: File,
}

impl Turn {
    /// Waits for the turn `path` gives out, and takes it.
    pub(crate) fn wait(path: &Path) -> Result<Self, String> {
        let file = open(path)?;
        file.lock()
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Ok(Self { _file: file })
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
