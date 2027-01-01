//! Saving the files dotori keeps for the model in the work folder: the documents fetch_url saves
//! for `read_document` in `downloads`, and in `attachments` the pictures the owner pastes in a
//! window and the ones tools take for the model.

use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

use dotori_document::Format;
use dotori_document::kept;
use reqwest::Url;

/// The folder in the work folder that keeps the pictures the owner pastes and the ones tools
/// take.
pub const ATTACHMENTS_FOLDER: &str = kept::ATTACHMENTS;
const PASTED: &str = "pasted";
const WINDOW: &str = "window";
const PAGE: &str = "page";
const CONNECTOR: &str = "connector";
const FALLBACK: &str = "document";

/// The folder in `work` that takes what the browser's pages download, the same one that keeps the
/// documents fetch_url saves.
pub(crate) fn folder(work: &Path) -> std::io::Result<PathBuf> {
    kept::folder(work, kept::DOWNLOADS)
}

/// Saves `body`, a `format` document fetched from `url`, in the downloads folder of `work`, under
/// the rules of [`kept::create`].
pub(crate) fn save(work: &Path, url: &Url, format: Format, body: &[u8]) -> Result<PathBuf, String> {
    keep(work, kept::DOWNLOADS, &stem(url), format.extension(), body)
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

/// Saves a picture of a page, `body` written as `extension`, in the attachments folder of
/// `work`, under the same rules as [`save`].
pub(crate) fn page_picture(work: &Path, extension: &str, body: &[u8]) -> Result<PathBuf, String> {
    keep(work, ATTACHMENTS_FOLDER, PAGE, extension, body)
        .map_err(|error| format!("could not save the picture: {error}"))
}

/// Saves a picture a connector gave, `body` written as `extension`, in the attachments folder of
/// `work`, under the same rules as [`save`].
pub(crate) fn connector_picture(
    work: &Path,
    extension: &str,
    body: &[u8],
) -> Result<PathBuf, String> {
    keep(work, ATTACHMENTS_FOLDER, CONNECTOR, extension, body)
        .map_err(|error| format!("could not save the picture: {error}"))
}

fn keep(
    work: &Path,
    under: &str,
    stem: &str,
    extension: &str,
    body: &[u8],
) -> std::io::Result<PathBuf> {
    let (path, written) = dotori_native::writing(|| {
        kept::create(work, under, stem, extension)
            .map(|(path, mut file)| (path, file.write_all(body)))
    })?;
    if let Err(error) = written.and_then(|()| dotori_native::sync_written(&path)) {
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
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
    kept::stem(&bare, FALLBACK)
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
