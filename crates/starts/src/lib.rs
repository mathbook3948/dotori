//! The lock every start of a program shares. It sits below `dotori-native` and `dotori-testing`,
//! which both start programs, so a process that holds the two has one lock.

use std::sync::PoisonError;
use std::sync::RwLock;
use std::sync::RwLockReadGuard;
use std::sync::RwLockWriteGuard;

static STARTS: RwLock<()> = RwLock::new(());

/// Held while a program starts, beside other starts.
pub fn shared() -> RwLockReadGuard<'static, ()> {
    STARTS.read().unwrap_or_else(PoisonError::into_inner)
}

/// Held while no program may start.
pub fn alone() -> RwLockWriteGuard<'static, ()> {
    STARTS.write().unwrap_or_else(PoisonError::into_inner)
}

/// Starts `command` and returns once the program runs. No program starts while [`writing`] runs.
/// `dotori_native::command` makes the command.
pub fn spawn(command: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    let _start = shared();
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that starts a program, so no program starts while writing runs"
    )]
    command.spawn()
}

/// Runs `write`, which opens a file, writes it, and closes it, while no program starts. Use it
/// for a file a program may run right after, and leave slow work such as syncing the file to
/// disk outside it. On Unix a program that starts while the file is open for writing keeps it
/// open in the child until that child runs, and running the file meanwhile fails with "Text
/// file busy". Windows gives a child only the handles marked for it, so there nothing waits.
/// `write` must not start a program itself, since that would wait for this forever.
pub fn writing<T>(write: impl FnOnce() -> T) -> T {
    let _written = cfg!(unix).then(alone);
    write()
}
