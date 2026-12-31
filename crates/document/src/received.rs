//! Files that came from a sub-session or from another PC, in the `received` folder of the work
//! folder. Those that came together share a folder there, and each keeps its own name. A folder
//! goes after a month without use, and earlier, the longest unused first, when all of them
//! together outgrow [`MOST`]. One with nothing in it yet counts as used when it was made, since a
//! file is about to come into it.

use std::collections::HashSet;
use std::fs::File;
use std::fs::FileTimes;
use std::fs::OpenOptions;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::kept;

/// The folder in the work folder that keeps these files.
pub const RECEIVED: &str = "received";
/// The largest the received files get together, in bytes.
pub const MOST: u64 = 5 << 30;
const NAME: usize = 200;
const SET: usize = 100;
const PARTIAL: &str = ".part";
const FALLBACK: &str = "file";

/// Where the file `name` of the files that came together as `set` is kept, whether or not it is
/// there, or nothing when either could name a place outside its folder.
pub fn path(work: &Path, set: &str, name: &str) -> Option<PathBuf> {
    (is_set(set) && is_name(name)).then(|| work.join(RECEIVED).join(set).join(name))
}

/// The set and the name of the file whose place [`path`] gives as `file`, or nothing for a path
/// of any other place.
pub fn parts(work: &Path, file: &Path) -> Option<(String, String)> {
    let mut parts = file.strip_prefix(work.join(RECEIVED)).ok()?.iter();
    let (set, name) = (parts.next()?.to_str()?, parts.next()?.to_str()?);
    (path(work, set, name)? == file).then(|| (set.to_owned(), name.to_owned()))
}

/// The files kept here under the name `name`, whichever they came with, the last changed first.
pub fn called(work: &Path, name: &str) -> Vec<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(work.join(RECEIVED))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|set| {
            let file = path(work, set.file_name().to_str()?, name)?;
            let meta = file.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), file))
        })
        .collect();
    found.sort();
    found.into_iter().rev().map(|(_, file)| file).collect()
}

/// `name` as every system takes it for a file name: itself when it is one already.
pub fn safe_name(name: &str) -> String {
    if is_name(name) {
        return name.to_owned();
    }
    let (stem, extension) = kept::split(name, FALLBACK);
    if extension.is_empty() {
        stem
    } else {
        format!("{stem}.{extension}")
    }
}

/// `name` made safe and unlike every name in `taken`, on a system that tells no case apart too,
/// and added to them.
pub fn free_name(name: &str, taken: &mut HashSet<String>) -> String {
    let name = safe_name(name);
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_owned(), format!(".{extension}")),
        _ => (name.clone(), String::new()),
    };
    let mut free = name;
    let mut n = 1;
    while !taken.insert(free.to_lowercase()) {
        n += 1;
        free = format!("{stem}-{n}{extension}");
    }
    free
}

/// A file being written, which takes its name only once it is whole.
#[derive(Debug)]
pub struct Partial {
    file: File,
    at: PathBuf,
    to: PathBuf,
    whole: bool,
}

impl Partial {
    /// Starts the file `name` of `set`, after dropping what has gone unused. The work folder and
    /// the folders in it must be plain ones, so a link cannot send the file elsewhere.
    pub fn new(work: &Path, set: &str, name: &str) -> io::Result<Self> {
        let to = path(work, set, name).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a name to keep a file under",
            )
        })?;
        let received = kept::folder(work, RECEIVED)?;
        let folder = kept::folder(&received, set)?;
        tidy(&received, SystemTime::now(), MOST, set);
        let at = folder.join(format!("{name}{PARTIAL}"));
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&at)?;
        Ok(Self {
            file,
            at,
            to,
            whole: false,
        })
    }

    /// Gives the file its name, with `modified` as when it was last changed, and says where it is.
    pub fn finish(mut self, modified: Option<SystemTime>) -> io::Result<PathBuf> {
        let times = FileTimes::new().set_accessed(SystemTime::now());
        self.file.set_times(match modified {
            Some(modified) => times.set_modified(modified),
            None => times,
        })?;
        self.file.sync_all()?;
        std::fs::rename(&self.at, &self.to)?;
        self.whole = true;
        Ok(self.to.clone())
    }
}

impl io::Write for Partial {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.whole {
            let _ = std::fs::remove_file(&self.at);
        }
    }
}

/// Counts the file at `path` as used now.
pub fn used(path: &Path) {
    if let Ok(file) = OpenOptions::new().write(true).open(path) {
        let _ = file.set_times(FileTimes::new().set_accessed(SystemTime::now()));
    }
}

fn tidy(received: &Path, now: SystemTime, most: u64, newest: &str) {
    let Ok(entries) = std::fs::read_dir(received) else {
        return;
    };
    let mut sets: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| {
            let (used, size) = use_of(&entry.path());
            (used, size, entry.path())
        })
        .collect();
    sets.sort_by_key(|(used, ..)| *used);
    let mut total: u64 = sets.iter().map(|(_, size, _)| size).sum();
    for (used, size, path) in sets {
        let old = now
            .duration_since(used)
            .is_ok_and(|age| age > kept::KEPT_FOR);
        if (old || total > most) && path.file_name().is_none_or(|name| name != newest) {
            let _ = std::fs::remove_dir_all(&path);
            total = total.saturating_sub(size);
        }
    }
}

fn use_of(set: &Path) -> (SystemTime, u64) {
    let made = set
        .metadata()
        .and_then(|meta| meta.modified())
        .unwrap_or_else(|_| SystemTime::now());
    let mut used = None;
    let mut size = 0_u64;
    for entry in std::fs::read_dir(set).into_iter().flatten().flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        size = size.saturating_add(meta.len());
        used = [meta.modified().ok(), meta.accessed().ok()]
            .into_iter()
            .flatten()
            .fold(used, |used, time| used.max(Some(time)));
    }
    (used.unwrap_or(made), size)
}

fn is_set(set: &str) -> bool {
    !set.is_empty()
        && set.len() <= SET
        && set
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn is_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default();
    !name.is_empty()
        && name.len() <= NAME
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        && !kept::reserved(base.trim_end())
}

#[cfg(test)]
#[path = "received.test.rs"]
mod tests;
