//! Files dotori keeps for the model in the work folder, each under a name no other file there
//! has: the documents fetch_url saves for `read_document` in `downloads`, and in `attachments`
//! the pictures the owner pastes in a window and the ones tools take for the model.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::SystemTime;

use dotori_document::Format;
use reqwest::Url;

const FOLDER: &str = "downloads";
/// The folder in the work folder that keeps the pictures the owner pastes and the ones tools
/// take.
pub const ATTACHMENTS_FOLDER: &str = "attachments";
const PASTED: &str = "pasted";
const WINDOW: &str = "window";
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
const NAME: usize = 80;
const TRIES: usize = 1000;
const FALLBACK: &str = "document";
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Saves `body`, a `format` document fetched from `url`, in the downloads folder of `work`, and
/// drops the files there that have not been used for a month. The work folder must be a plain
/// folder and the downloads folder a plain folder inside it, so a link cannot send the file
/// elsewhere.
pub(crate) fn save(work: &Path, url: &Url, format: Format, body: &[u8]) -> Result<PathBuf, String> {
    keep(work, FOLDER, &stem(url), format.extension(), body)
        .map_err(|error| format!("could not save the document: {error}"))
}

/// Saves a picture the owner pasted, `body` written as `extension`, in the attachments folder
/// of `work`, under the same rules as [`save`].
pub fn pasted(work: &Path, extension: &str, body: &[u8]) -> Result<PathBuf, String> {
    keep(work, ATTACHMENTS_FOLDER, PASTED, extension, body)
        .map_err(|error| format!("could not save the picture: {error}"))
}

/// Saves a picture of a window, `body` written as `extension`, in the attachments folder of
/// `work`, under the same rules as [`save`].
pub fn window_picture(work: &Path, extension: &str, body: &[u8]) -> Result<PathBuf, String> {
    keep(work, ATTACHMENTS_FOLDER, WINDOW, extension, body)
        .map_err(|error| format!("could not save the picture: {error}"))
}

fn keep(
    work: &Path,
    under: &str,
    stem: &str,
    extension: &str,
    body: &[u8],
) -> Result<PathBuf, String> {
    let fail = |error: std::io::Error| error.to_string();
    std::fs::create_dir_all(work.join(under)).map_err(fail)?;
    let folder = work.join(under);
    let plain =
        |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_dir());
    let inside = match (folder.canonicalize(), work.canonicalize()) {
        (Ok(folder), Ok(work)) => folder.parent() == Some(work.as_path()),
        _ => false,
    };
    if !(plain(work) && plain(&folder) && inside) {
        return Err(format!(
            "{} is not a plain folder in the work folder",
            folder.display()
        ));
    }
    tidy(&folder, SystemTime::now());
    for n in 1..=TRIES {
        let name = if n == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem}-{n}.{extension}")
        };
        let path = folder.join(name);
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(fail(error)),
        };
        if let Err(error) = file.write_all(body).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(fail(error));
        }
        return Ok(path);
    }
    Err(format!("{TRIES} files named {stem} are already there"))
}

/// Drops the files in `folder` last changed or read more than `KEPT_FOR` before `now`.
pub(crate) fn tidy(folder: &Path, now: SystemTime) {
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

/// A file name for what `url` points at, without its extension: the last part of its path in
/// letters, digits, `-` and `_`, or `document` when nothing is left.
pub(crate) fn stem(url: &Url) -> String {
    let last = url
        .path_segments()
        .and_then(|mut segments| segments.rfind(|segment| !segment.is_empty()))
        .map(decoded)
        .unwrap_or_default();
    let bare = match last.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && extension.chars().count() <= 5 => {
            stem.to_owned()
        }
        _ => last,
    };
    let mut name = String::new();
    for c in bare.chars() {
        let kept = if c.is_alphanumeric() || c == '-' || c == '_' {
            c
        } else {
            '_'
        };
        if !(kept == '_' && name.ends_with('_')) {
            name.push(kept);
        }
    }
    let name: String = name
        .trim_matches(|c| c == '_' || c == '-')
        .chars()
        .take(NAME)
        .collect();
    if name.is_empty() || RESERVED.contains(&name.to_ascii_uppercase().as_str()) {
        FALLBACK.to_owned()
    } else {
        name
    }
}

fn decoded(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
#[path = "downloads.test.rs"]
mod tests;
