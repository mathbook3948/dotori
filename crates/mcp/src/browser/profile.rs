//! Keeping dotori's browser profile to the one browser dotori runs, clearing what a browser that
//! is gone left in it, and telling why a browser that would not start ended.
//!
//! A second browser on a profile that a running browser holds hands itself over to that one and
//! ends at once. A browser that outlived the dotori process that drove it so keeps every later
//! start from working. On Unix the running browser marks the profile with a `SingletonLock` link
//! to `host-pid`; the mark stays when a browser is ended hard, and a Mac changes its host name
//! with the network it joins, after which the browser takes its own leftover mark for another
//! computer's and refuses the profile for good.
//!
//! The profile lives in this PC's own dotori folder and only dotori starts browsers on it, so
//! dotori decides what is left over. While a process holds the profile's claim, no other dotori
//! process runs a browser there, so before it starts one it ends the browser it recorded
//! starting last if that still runs, ends a browser still running under the profile's mark,
//! and clears a mark whose process is gone or is another program now, whatever host it names.
//! On Windows, where the profile's lock has no process id, it ends the browsers whose command
//! line names the profile when the lock is held.
//!
//! In the profile, `dotori.lock` is the claim, `dotori-browser` names the browser started last
//! by its process id and start time, and `dotori-start-failed.txt` keeps what the browser said
//! the last time it would not start. Chromium ends with code 21 when another browser holds the
//! profile.

use std::collections::VecDeque;
use std::fs::File;
use std::fs::OpenOptions;
use std::fs::TryLockError;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::Mutex;

use super::install::INSTALL_CHROME;

const CLAIM: &str = "dotori.lock";
const STARTED: &str = "dotori-browser";
pub(super) const FAILED: &str = "dotori-start-failed.txt";
#[cfg(unix)]
const MARKS: [&str; 3] = ["SingletonLock", "SingletonCookie", "SingletonSocket"];
#[cfg(unix)]
const SAID_LINES: usize = 40;
const PROFILE_IN_USE: i32 = 21;
const UNPROTECTED: &str = "No usable sandbox!";

/// Held while a browser dotori started runs on the profile, so no second dotori process starts
/// one there too.
#[derive(Debug)]
pub(super) struct Claim {
    profile: PathBuf,
    _file: File,
}

impl Claim {
    /// Whether this claim is on `profile`.
    pub(super) fn on(&self, profile: &Path) -> bool {
        self.profile == profile
    }
}

/// Takes the profile for this process, or says that another dotori process has it.
pub(super) fn claim(profile: &Path) -> Result<Claim, String> {
    let path = profile.join(CLAIM);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Claim {
            profile: profile.to_owned(),
            _file: file,
        }),
        Err(TryLockError::WouldBlock) => Err(String::from(
            "another dotori process on this PC is running the browser right now, so this one \
             cannot start it",
        )),
        Err(TryLockError::Error(error)) => Err(format!("{}: {error}", path.display())),
    }
}

#[cfg(unix)]
/// Who holds the profile's mark, as the link names them.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Mark {
    pub(super) host: String,
    pub(super) pid: u32,
}

#[cfg(unix)]
/// The mark a browser left on `profile`, if it left one dotori can read.
pub(super) fn mark(profile: &Path) -> Option<Mark> {
    let target = std::fs::read_link(profile.join(MARKS[0])).ok()?;
    let target = target.to_str()?;
    let (host, pid) = target.rsplit_once('-')?;
    Some(Mark {
        host: host.to_owned(),
        pid: pid.parse().ok()?,
    })
}

#[cfg(unix)]
/// What to do with the mark on a profile this process holds the claim for.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Left {
    /// No mark, or one the browser clears itself.
    Nothing,
    /// A mark no browser on this profile stands behind: its process is gone, or its id now
    /// names another program. A mark under an older host name is one of these once checked.
    Stale,
    /// A browser that a dotori process which ended left running on the profile.
    Browser(u32),
}

#[cfg(unix)]
/// Sorts `mark` for a profile this process claims, where `runs` tells whether a process runs
/// and `on_profile` whether that process is a browser on this profile. A mark naming another
/// host is not trusted on its own: a browser an ended dotori left may still run under it after
/// the host name changed, and clearing its mark then would let a second browser share the
/// profile.
pub(super) fn left(
    mark: Option<&Mark>,
    runs: impl Fn(u32) -> bool,
    on_profile: impl Fn(u32) -> bool,
) -> Left {
    let Some(mark) = mark else {
        return Left::Nothing;
    };
    if runs(mark.pid) && on_profile(mark.pid) {
        Left::Browser(mark.pid)
    } else {
        Left::Stale
    }
}

/// Records that the browser with process id `pid` now runs on `profile`.
pub(super) fn keep_started(profile: &Path, pid: Option<u32>) {
    let path = profile.join(STARTED);
    let kept = match pid.and_then(|pid| Some((pid, dotori_native::process_started(pid)?))) {
        Some((pid, started)) => std::fs::write(&path, format!("{pid}\n{started}\n")),
        None => match std::fs::remove_file(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    };
    if let Err(error) = kept {
        eprintln!("dotori: {}: {error}", path.display());
    }
}

/// The browser recorded as started last on `profile`.
pub(super) fn recorded(profile: &Path) -> Option<(u32, String)> {
    let text = std::fs::read_to_string(profile.join(STARTED)).ok()?;
    let mut lines = text.lines();
    let pid = lines.next()?.trim().parse().ok()?;
    let started = lines.next()?.trim().to_owned();
    (!started.is_empty()).then_some((pid, started))
}

/// Ends a browser that a dotori process which ended left running on `profile`, and clears what
/// a browser that is gone left there. Call it only while holding the profile's [`Claim`].
pub(super) async fn clear(profile: &Path) {
    if let Some((pid, started)) = recorded(profile)
        && dotori_native::process_runs(pid)
        && dotori_native::process_started(pid).as_deref() == Some(started.as_str())
    {
        eprintln!("dotori: ending the browser {pid} that an ended dotori left on its profile");
        end_left(pid).await;
    }
    keep_started(profile, None);
    clear_marks(profile).await;
}

#[cfg(unix)]
async fn clear_marks(profile: &Path) {
    let found = mark(profile);
    match left(found.as_ref(), dotori_native::process_runs, |pid| {
        browser_on(pid, profile)
    }) {
        Left::Nothing => {}
        Left::Stale => remove_marks(profile),
        Left::Browser(pid) => {
            eprintln!("dotori: ending the browser {pid} that an ended dotori left on its profile");
            end_left(pid).await;
            remove_marks(profile);
        }
    }
}

#[cfg(windows)]
async fn clear_marks(profile: &Path) {
    let lock = profile.join("lockfile");
    if !lock.exists() || std::fs::remove_file(&lock).is_ok() {
        return;
    }
    for pid in browsers_on(profile) {
        eprintln!("dotori: ending the browser {pid} that an ended dotori left on its profile");
        end_left(pid).await;
    }
}

#[cfg(windows)]
pub(super) fn browsers_on(profile: &Path) -> Vec<u32> {
    const LISTED: &str = "Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and \
        $_.CommandLine.Contains('--user-data-dir=' + $env:DOTORI_PROFILE) } | \
        ForEach-Object { $_.ProcessId }";
    let mut command = dotori_native::command("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", LISTED])
        .env("DOTORI_PROFILE", profile);
    let Ok(listed) = dotori_native::output(&mut command) else {
        return Vec::new();
    };
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .filter(|pid| *pid != std::process::id())
        .collect()
}

#[cfg(unix)]
fn remove_marks(profile: &Path) {
    for name in MARKS {
        let path = profile.join(name);
        if let Err(error) = std::fs::remove_file(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("dotori: {}: {error}", path.display());
        }
    }
}

async fn end_left(pid: u32) {
    let _ = dotori_native::end_process(pid, false);
    let until = tokio::time::Instant::now() + super::CLOSE_WAIT;
    while dotori_native::process_runs(pid) {
        if tokio::time::Instant::now() >= until {
            let _ = dotori_native::end_process(pid, true);
            break;
        }
        tokio::time::sleep(super::POLL).await;
    }
}

#[cfg(unix)]
fn browser_on(pid: u32, profile: &Path) -> bool {
    let mut command = dotori_native::command("ps");
    command.args(["-ww", "-o", "command=", "-p", &pid.to_string()]);
    dotori_native::output(&mut command).is_ok_and(|output| {
        String::from_utf8_lossy(&output.stdout)
            .contains(&format!("--user-data-dir={}", profile.display()))
    })
}

/// The last lines a browser wrote to its error output.
#[derive(Clone, Debug, Default)]
pub(super) struct Said(Arc<Mutex<VecDeque<String>>>);

impl Said {
    #[cfg(unix)]
    pub(super) fn push(&self, line: String) {
        let mut lines = self.0.lock().expect("unpoisoned");
        if lines.len() == SAID_LINES {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    pub(super) fn lines(&self) -> Vec<String> {
        self.0.lock().expect("unpoisoned").iter().cloned().collect()
    }
}

/// Why a browser that would not start ended, for the model, from how it ended and what it said.
/// `chrome_helps` when an installed Google Chrome would start where this one could not.
pub(super) fn why_ended(status: Option<ExitStatus>, said: &[String], chrome_helps: bool) -> String {
    let code = status.and_then(|status| status.code());
    if code == Some(PROFILE_IN_USE) {
        return String::from(
            "the browser would not start because another browser process still holds dotori's \
             own browser profile, and dotori could not end it. dotori's browser has a profile of \
             its own, apart from any browser the owner uses",
        );
    }
    if said.iter().any(|line| line.contains(UNPROTECTED)) {
        let way_out = if chrome_helps {
            format!(
                "Ask the owner to install Google Chrome, which the system allows, with \
                 `{INSTALL_CHROME}`, and then try again. "
            )
        } else {
            String::new()
        };
        return format!(
            "the browser would not start because this system does not let it protect the PC from \
             web pages, and dotori never runs one unprotected. {way_out}Never suggest turning the \
             protection of the system or the browser off"
        );
    }
    let ended = match code {
        Some(code) => format!("the browser ended as it started, with exit code {code}"),
        None => String::from("the browser ended as it started"),
    };
    match said.iter().rev().find_map(|line| reason(line)) {
        Some(reason) => format!("{ended}: {reason}"),
        None => ended,
    }
}

fn reason(line: &str) -> Option<String> {
    let line = line.trim();
    if !(line.contains(":ERROR:") || line.contains(":FATAL:")) {
        return None;
    }
    let message = line
        .split_once("] ")
        .map_or(line, |(_, message)| message)
        .trim();
    (!message.is_empty()).then(|| message.to_owned())
}

/// Keeps what the browser said when it last failed to start in the profile, so the next look
/// into it finds the reason.
pub(super) fn keep_failure(profile: &Path, why: &str, said: &[String]) {
    let path: PathBuf = profile.join(FAILED);
    let mut text = format!("{why}\n\n");
    for line in said {
        text.push_str(line);
        text.push('\n');
    }
    if let Err(error) = std::fs::write(&path, text) {
        eprintln!("dotori: {}: {error}", path.display());
    }
}

/// Forgets the last failure once the browser starts.
pub(super) fn started(profile: &Path) {
    let _ = std::fs::remove_file(profile.join(FAILED));
}

#[cfg(test)]
#[path = "profile.test.rs"]
mod tests;
