//! Files dotori keeps in its work folder for the model to read, each under a name no other file
//! there has, dropped after a month without use: the documents `fetch_url` saves in `downloads`,
//! and in `attachments` the pictures the owner pastes, the ones tools take, and the files the
//! owner sends on a chat channel.

use std::fs::File;
use std::fs::OpenOptions;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::SystemTime;

/// The folder in the work folder that keeps the documents `fetch_url` saves.
pub const DOWNLOADS: &str = "downloads";
/// The folder in the work folder that keeps the pictures the owner pastes, the ones tools take,
/// and the files the owner sends on a chat channel.
pub const ATTACHMENTS: &str = "attachments";
/// How long a kept file stays after it was last changed or read.
pub const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const NAME: usize = 80;
const EXTENSION: usize = 10;
const TRIES: usize = 1000;
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Makes a new empty file named `stem` and `extension` in the folder `under` of `work`, or
/// `stem-2`, `stem-3` and so on when that name is taken, after dropping the files there that have
/// not been used for [`KEPT_FOR`]. `stem` must be one [`stem`] made; `extension` may be empty.
/// The work folder must be a plain folder and `under` a plain folder inside it, so a link cannot
/// send the file elsewhere.
pub fn create(
    work: &Path,
    under: &str,
    stem: &str,
    extension: &str,
) -> io::Result<(PathBuf, File)> {
    let folder = folder(work, under)?;
    let dot = if extension.is_empty() { "" } else { "." };
    for n in 1..=TRIES {
        let name = if n == 1 {
            format!("{stem}{dot}{extension}")
        } else {
            format!("{stem}-{n}{dot}{extension}")
        };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other(format!(
        "{TRIES} files named {stem} are already there"
    )))
}

/// The folder `under` of `work`, made when missing, after dropping the files there that have not
/// been used for [`KEPT_FOR`]. The work folder must be a plain folder and `under` a plain folder
/// inside it, so a link cannot send what is written there elsewhere.
pub fn folder(work: &Path, under: &str) -> io::Result<PathBuf> {
    let folder = work.join(under);
    std::fs::create_dir_all(&folder)?;
    let plain =
        |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir());
    let inside = match (folder.canonicalize(), work.canonicalize()) {
        (Ok(folder), Ok(work)) => folder.parent() == Some(work.as_path()),
        _ => false,
    };
    if !(plain(work) && plain(&folder) && inside) {
        return Err(io::Error::other(format!(
            "{} is not a plain folder in the work folder",
            folder.display()
        )));
    }
    tidy(&folder, SystemTime::now());
    Ok(folder)
}

/// Drops the files in `folder` last changed or read more than [`KEPT_FOR`] before `now`.
pub fn tidy(folder: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let used = [meta.modified().ok(), meta.accessed().ok()]
            .into_iter()
            .flatten()
            .max();
        let old = used
            .and_then(|used| now.duration_since(used).ok())
            .is_some_and(|age| age > KEPT_FOR);
        if meta.is_file() && old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// A file name safe on every system for something called `name`, without an extension: its
/// letters, digits, `-` and `_`, with every other run of characters made one `_`, cut to 80
/// characters, or `fallback` when nothing is left or the name is one Windows reserves.
pub fn stem(name: &str, fallback: &str) -> String {
    let mut kept = String::new();
    for c in name.chars() {
        let c = if c.is_alphanumeric() || c == '-' || c == '_' {
            c
        } else {
            '_'
        };
        if !(c == '_' && kept.ends_with('_')) {
            kept.push(c);
        }
    }
    let kept: String = kept
        .trim_matches(|c| c == '_' || c == '-')
        .chars()
        .take(NAME)
        .collect();
    if kept.is_empty() || reserved(&kept) {
        fallback.to_owned()
    } else {
        kept
    }
}

pub(crate) fn reserved(name: &str) -> bool {
    RESERVED.contains(&name.to_ascii_uppercase().as_str())
}

/// `name` split into a [`stem`] and an extension of up to ten ASCII letters and digits, made
/// lowercase. A name whose ending is not such an extension keeps it in the stem and gets none.
pub fn split(name: &str, fallback: &str) -> (String, String) {
    match name.rsplit_once('.') {
        Some((base, extension))
            if !base.is_empty()
                && !extension.is_empty()
                && extension.len() <= EXTENSION
                && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
        {
            (stem(base, fallback), extension.to_ascii_lowercase())
        }
        _ => (stem(name, fallback), String::new()),
    }
}

#[cfg(test)]
#[path = "kept.test.rs"]
mod tests;
