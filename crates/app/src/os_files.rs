//! The files dotori writes where the OS looks for them, such as an autostart entry or a service.

#[cfg(not(target_os = "windows"))]
use std::env;
#[cfg(not(target_os = "windows"))]
use std::fs;
#[cfg(not(target_os = "windows"))]
use std::io;
#[cfg(not(target_os = "windows"))]
use std::path::Path;
#[cfg(not(target_os = "windows"))]
use std::path::PathBuf;

/// Whether this build writes itself into the OS. A development build leaves the OS as it is, so
/// it never starts at login in place of the owner's dotori.
pub(crate) const REGISTERS: bool = !cfg!(debug_assertions);

/// Puts `text` in the file at `path`, or takes the file away when there is none. A file that
/// already holds it is left as it is.
#[cfg(not(target_os = "windows"))]
pub(crate) fn place(path: &Path, text: Option<&[u8]>) -> Result<(), String> {
    let done = match text {
        Some(text) if fs::read(path).is_ok_and(|old| old == text) => Ok(()),
        Some(text) => path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(path, text)),
        None => match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    };
    done.map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn user_folder() -> Result<PathBuf, String> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| String::from("HOME is not set"))
}

/// The folder this user's programs keep their settings in.
#[cfg(target_os = "linux")]
pub(crate) fn config_folder() -> Result<PathBuf, String> {
    match xdg("XDG_CONFIG_HOME") {
        Some(config) => Ok(config),
        None => Ok(user_folder()?.join(".config")),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn xdg(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
}

#[cfg(all(test, not(target_os = "windows")))]
#[path = "os_files.test.rs"]
mod tests;
