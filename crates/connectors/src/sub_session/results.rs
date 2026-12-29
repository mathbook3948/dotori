//! The files a sub-session leaves as part of its result. Each run gets an empty folder of its
//! own and is told where it is; what it puts there is kept on this PC when it ends, and nothing
//! else it made or worked on is.

use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use dotori_core::message::Missed;
use dotori_core::sub_session::ResultFile;
use dotori_core::sub_session::ResultFiles;
use dotori_document::received;
use dotori_document::received::Partial;

use crate::channel::files::megabytes;

const FILES: usize = 100;
const MOST: u64 = 1 << 30;

static MADE: AtomicU64 = AtomicU64::new(0);

/// The folder a run puts its result files in, removed when dropped.
#[derive(Debug)]
pub(super) struct Outbox(PathBuf);

impl Outbox {
    pub(super) fn new() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "dotori-results-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
        ));
        create_private(&path)?;
        Ok(Self(path))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }

    /// What a run is told about this folder, after its brief.
    pub(super) fn told(&self) -> String {
        format!(
            "\n\nWhen the task makes files the owner should get, such as a picture, a document or \
             a build, copy each of them into this folder before you finish: {}\nOnly the files \
             directly in that folder go back with your answer. Say in the answer what each one is.",
            self.0.display()
        )
    }

    /// Keeps what the run `run` put here in the work folder `work`, up to [`FILES`] files and
    /// [`MOST`] bytes, and names what is not kept with the reason.
    pub(super) fn collect(&self, work: &Path, run: &str) -> ResultFiles {
        let mut files = ResultFiles::default();
        let Ok(entries) = std::fs::read_dir(&self.0) else {
            return files;
        };
        let mut entries: Vec<_> = entries
            .flatten()
            .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        let mut taken = HashSet::new();
        let mut room = MOST;
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let size = entry
                .metadata()
                .ok()
                .filter(|meta| meta.is_file())
                .map(|meta| meta.len());
            let kept = match size {
                None => Err(String::from("it is not a plain file")),
                Some(_) if files.kept.len() == FILES => {
                    Err(format!("a job gives back at most {FILES} files"))
                }
                Some(size) if size > room => Err(format!(
                    "a job gives back at most {} of files",
                    megabytes(MOST)
                )),
                Some(_) => keep(
                    &entry.path(),
                    work,
                    run,
                    &received::free_name(&name, &mut taken),
                    room,
                )
                .map_err(|error| format!("it could not be kept: {error}")),
            };
            match kept {
                Ok(file) => {
                    room = room.saturating_sub(file.size);
                    files.kept.push(file);
                }
                Err(reason) => files.missed.push(Missed { name, size, reason }),
            }
        }
        files
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn keep(from: &Path, work: &Path, run: &str, name: &str, room: u64) -> io::Result<ResultFile> {
    let from = plain(from)?;
    let modified = from.metadata()?.modified().ok();
    let mut partial = Partial::new(work, run, name)?;
    let size = io::copy(&mut from.take(room + 1), &mut partial)?;
    if size > room {
        return Err(io::Error::other("it grew while it was copied"));
    }
    partial.finish(modified)?;
    Ok(ResultFile {
        name: name.to_owned(),
        size,
    })
}

#[cfg(unix)]
fn create_private(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(not(unix))]
fn create_private(path: &Path) -> io::Result<()> {
    std::fs::create_dir(path)
}

#[cfg(unix)]
fn same_file(opened: &File, there: &std::fs::Metadata) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let held = opened.metadata()?;
    Ok(held.nlink() == 1 && (held.dev(), held.ino()) == (there.dev(), there.ino()))
}

#[cfg(not(unix))]
fn same_file(opened: &File, there: &std::fs::Metadata) -> io::Result<bool> {
    let held = opened.metadata()?;
    Ok(held.len() == there.len() && held.modified()? == there.modified()?)
}

fn plain(path: &Path) -> io::Result<File> {
    let opened = dotori_reach::installed()
        .open(path)
        .map_err(io::Error::other)?;
    let there = std::fs::symlink_metadata(path)?;
    if there.is_file() && same_file(&opened, &there)? {
        Ok(opened)
    } else {
        Err(io::Error::other("it is a link to another file"))
    }
}

#[cfg(test)]
#[path = "results.test.rs"]
mod tests;
