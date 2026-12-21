//! Where dotori finds a program named without a folder, such as `claude`, `npx` or `kill`.
//!
//! A program the owner opens from the Dock, the Start menu or a desktop launcher gets the folders
//! the desktop searches, not the ones the owner's shell adds in its startup files. Coding agents
//! and package managers install into those added folders, so dotori looks in three places, in
//! order: the folders the owner's login shell searches, the folders this process was given, and
//! the folders the coding agents and package managers install into. Every program dotori starts
//! is found there and runs with them as its `PATH`, so what it starts in turn, such as `node`
//! under an npm script, is found the same way.
//!
//! The login shell is read once, in a session of its own so it cannot take the terminal dotori
//! may have been started from, and is ended after five seconds or once it has printed its
//! `PATH`, whichever comes first, since a program its startup files leave running may hold its
//! output open. The install folders are looked at each time, since an installer may make one
//! after dotori started.
//!
//! A program dotori starts is told the shell was read, so a dotori it starts, such as the window
//! process, takes the `PATH` it was given instead of opening the owner's shell again.
//!
//! A dotori that runs as root, as `dotori protect install` does, looks only in the folders it was
//! given, since the owner's folders are theirs to write and root must not run what is there.

use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
const SHELL_WAIT: Duration = Duration::from_secs(5);
#[cfg(unix)]
const MARK: &str = "__dotori_search_path__";

const WINDOWS_RUNNABLE: [&str; 4] = [".exe", ".cmd", ".bat", ".com"];
const READ_MARK: &str = "DOTORI_SEARCH_PATH_READ";

static SHELL_FOLDERS: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// Starts reading the folders the owner's login shell searches on a thread of its own, so the
/// first program dotori starts need not wait for the shell.
pub fn read_search_path_soon() {
    std::thread::spawn(|| {
        shell_folders();
    });
}

/// The folders dotori looks in for a program named without a folder, in the order it looks.
#[must_use]
pub fn search_folders() -> Vec<PathBuf> {
    let given = std::env::var_os("PATH")
        .map(|path| folders_of(&path))
        .unwrap_or_default();
    if as_root() {
        return given;
    }
    merged(shell_folders(), &given, &install_folders())
}

fn as_root() -> bool {
    #[cfg(unix)]
    {
        // ast-grep-ignore
        // SAFETY: geteuid takes nothing and cannot fail.
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// The program `name` names: `name` itself when it has a folder, otherwise the first file of
/// that name in [`search_folders`]. On Windows a name without an extension also matches the
/// `.exe`, `.cmd`, `.bat` and `.com` files npm and the installers write.
#[must_use]
pub fn find_program(name: impl AsRef<OsStr>) -> Option<PathBuf> {
    let name = Path::new(name.as_ref());
    if !bare(name) {
        return name.is_file().then(|| name.to_path_buf());
    }
    find_in(name, &search_folders())
}

/// What [`crate::command`] runs for `program`: the program [`find_program`] finds, or `program`
/// itself when it finds none, the `PATH` to run it with, and the variable that tells it the
/// shell was read.
pub(crate) fn placed(
    program: &OsStr,
) -> (OsString, Option<OsString>, (&'static str, &'static str)) {
    let folders = search_folders();
    let name = Path::new(program);
    let found = bare(name)
        .then(|| find_in(name, &folders))
        .flatten()
        .map_or_else(|| program.to_owned(), PathBuf::into_os_string);
    (found, std::env::join_paths(&folders).ok(), (READ_MARK, "1"))
}

fn bare(name: &Path) -> bool {
    let mut parts = name.components();
    matches!(parts.next(), Some(std::path::Component::Normal(_))) && parts.next().is_none()
}

fn find_in(name: &Path, folders: &[PathBuf]) -> Option<PathBuf> {
    let runnable = name.extension().is_some_and(|extension| {
        WINDOWS_RUNNABLE
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(&known[1..]))
    });
    let names: Vec<OsString> = if cfg!(windows) && !runnable {
        WINDOWS_RUNNABLE
            .iter()
            .map(|suffix| {
                let mut named = name.as_os_str().to_owned();
                named.push(suffix);
                named
            })
            .collect()
    } else {
        vec![name.as_os_str().to_owned()]
    };
    folders.iter().find_map(|folder| {
        names
            .iter()
            .map(|name| folder.join(name))
            .find(|candidate| runs(candidate))
    })
}

fn runs(candidate: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(candidate)
            .is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        candidate.is_file()
    }
}

fn merged(shell: &[PathBuf], given: &[PathBuf], installs: &[PathBuf]) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in shell.iter().chain(given).chain(installs) {
        if !folder.as_os_str().is_empty() && !folders.contains(folder) {
            folders.push(folder.clone());
        }
    }
    folders
}

fn install_folders() -> Vec<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let mut folders = Vec::new();
    if let Some(home) = &home {
        for inside in [".local/bin", ".bun/bin"] {
            folders.push(home.join(inside));
        }
        if cfg!(unix) {
            for inside in [
                ".claude/local",
                ".npm-global/bin",
                ".volta/bin",
                ".opencode/bin",
                ".cargo/bin",
            ] {
                folders.push(home.join(inside));
            }
        }
    }
    if cfg!(windows) {
        for (variable, inside) in [("APPDATA", "npm"), ("ProgramFiles", "nodejs")] {
            if let Some(root) = std::env::var_os(variable).filter(|root| !root.is_empty()) {
                folders.push(PathBuf::from(root).join(inside));
            }
        }
    } else {
        folders.extend(
            [
                "/opt/homebrew/bin",
                "/usr/local/bin",
                "/home/linuxbrew/.linuxbrew/bin",
                "/snap/bin",
            ]
            .map(PathBuf::from),
        );
    }
    folders.retain(|folder| folder.is_dir());
    folders
}

fn shell_folders() -> &'static [PathBuf] {
    SHELL_FOLDERS.get_or_init(|| {
        if std::env::var_os(READ_MARK).is_some() {
            return Vec::new();
        }
        #[cfg(unix)]
        {
            let shell = std::env::var_os("SHELL")
                .filter(|shell| !shell.is_empty())
                .map_or_else(
                    || {
                        PathBuf::from(if cfg!(target_os = "macos") {
                            "/bin/zsh"
                        } else {
                            "/bin/sh"
                        })
                    },
                    PathBuf::from,
                );
            read_shell(&shell, SHELL_WAIT).unwrap_or_else(|error| {
                eprintln!(
                    "dotori: cannot read the folders {} searches: {error}",
                    shell.display()
                );
                Vec::new()
            })
        }
        #[cfg(not(unix))]
        {
            Vec::new()
        }
    })
}

#[cfg(unix)]
fn read_shell(shell: &Path, wait: Duration) -> Result<Vec<PathBuf>, String> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    #[expect(
        clippy::disallowed_methods,
        reason = "the shell is what finds programs, so it cannot be found the way they are"
    )]
    let mut command = std::process::Command::new(shell);
    command
        .args(["-l", "-i", "-c", &format!("echo {MARK}; printenv PATH")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // ast-grep-ignore
    // SAFETY: setsid is async-signal-safe and touches no memory of this process.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = crate::spawn(&mut command).map_err(|error| error.to_string())?;
    let group = child.id();
    let out = child.stdout.take().ok_or("the shell has no output")?;
    let (send, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(path_after_mark(std::io::BufReader::new(out)));
    });
    let said = read.recv_timeout(wait);
    if let Ok(group) = i32::try_from(group) {
        // ast-grep-ignore
        // SAFETY: kill takes no pointers, and the negative id names only the shell's own group.
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
    }
    let _ = child.wait();
    said.map_err(|_| format!("it did not answer in {} seconds", wait.as_secs()))?
        .ok_or_else(|| String::from("it printed no PATH"))
}

#[cfg(unix)]
fn path_after_mark(said: impl std::io::BufRead) -> Option<Vec<PathBuf>> {
    let mut lines = said.lines().map_while(Result::ok);
    lines.find(|line| line.trim() == MARK)?;
    let line = lines.next()?;
    let line = line.trim();
    (!line.is_empty()).then(|| folders_of(OsStr::new(line)))
}

fn folders_of(path: &OsStr) -> Vec<PathBuf> {
    #[expect(
        clippy::disallowed_methods,
        reason = "the one place that reads a PATH, for find_program"
    )]
    std::env::split_paths(path).collect()
}

#[cfg(test)]
#[path = "programs.test.rs"]
mod tests;
