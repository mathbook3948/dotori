//! How every program starts: under one lock, and able to hear signals. It sits below
//! `dotori-native` and `dotori-testing`, which both start programs, so a process that holds the
//! two has one lock.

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

/// Has this thread, and the threads and programs it starts from now on, hear every signal. On Unix
/// a program starts with the signals held back that the thread starting it held back. A program
/// that does not hear SIGCHLD never learns that one it started has ended, and one that does not
/// hear SIGTERM does not end when asked. Call it first in `main`, since whatever started this
/// process may have held signals back.
pub fn hear_signals() {
    #[cfg(unix)]
    if let Err(error) = nix::sys::signal::SigSet::empty().thread_set_mask() {
        eprintln!("dotori: signals stay held back: {error}");
    }
}

/// Runs `start`, which starts a program, while this thread hears every signal, so the program does
/// too. macOS holds signals back on the threads it lends for background work, which is where the
/// windows start programs from.
pub fn hearing_signals<T>(start: impl FnOnce() -> T) -> T {
    #[cfg(unix)]
    {
        use nix::sys::signal::SigSet;
        use nix::sys::signal::SigmaskHow;
        let held = SigSet::empty().thread_swap_mask(SigmaskHow::SIG_SETMASK);
        let started = start();
        if let Ok(held) = held {
            let _ = held.thread_set_mask();
        }
        started
    }
    #[cfg(not(unix))]
    start()
}

/// Starts `command` and returns once the program runs. No program starts while [`writing`] runs.
/// The program hears every signal, as [`hearing_signals`] says.
/// `dotori_native::command` makes the command.
pub fn spawn(command: &mut std::process::Command) -> std::io::Result<std::process::Child> {
    let _start = shared();
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that starts a program, so no program starts while writing runs"
    )]
    hearing_signals(|| command.spawn())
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
