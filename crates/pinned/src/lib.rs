//! Files dotori downloads on first use, such as a model's weights, each pinned to the size and
//! SHA-256 it must have. A download is written beside its place and moved there only once it
//! matches, so a file in its place is whole unless the disk damaged it later.

use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use sha2::Digest;
use sha2::Sha256;

const WAIT: Duration = Duration::from_secs(1800);

/// The size and SHA-256 a downloaded file must have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pinned {
    /// The SHA-256 of the file, in lowercase hex.
    pub digest: &'static str,
    pub size: u64,
}

impl Pinned {
    /// Whether a file of the pinned size is at `path`. The digest is checked when it is read.
    pub fn present(&self, path: &Path) -> bool {
        size(path) == Some(self.size)
    }

    /// Reads the file at `path` through and removes it when it is not the pinned file, so the
    /// next download replaces it. `what` names the file in the error, such as "the embedding
    /// model".
    pub fn verify(&self, path: &Path, what: &str) -> Result<(), String> {
        let digest = file_digest(path)?;
        let length = size(path).unwrap_or_default();
        let checked = self.checked(length, &digest, what);
        if checked.is_err() {
            let _ = std::fs::remove_file(path);
        }
        checked
    }

    /// Downloads `url` to `path` unless a file of the pinned size is there. `what` names the
    /// file in errors.
    pub async fn fetch(&self, url: &str, path: &Path, what: &str) -> Result<(), String> {
        if self.present(path) {
            return Ok(());
        }
        let folder = path.parent().ok_or("a downloaded file has no folder")?;
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        let draft = path.with_extension(format!("part.{}", std::process::id()));
        drop_abandoned_drafts(path, WAIT);
        let fetched = self.download(url, &draft, what).await;
        let placed =
            fetched.and_then(|()| std::fs::rename(&draft, path).map_err(|error| error.to_string()));
        if placed.is_err() {
            let _ = std::fs::remove_file(&draft);
        }
        placed
    }

    async fn download(&self, url: &str, draft: &Path, what: &str) -> Result<(), String> {
        let client = dotori_http::credential_free(reqwest::redirect::Policy::limited(10))
            .timeout(WAIT)
            .build()
            .map_err(|error| error.to_string())?;
        let failed =
            |error: reqwest::Error| format!("cannot download {what}: {}", error.without_url());
        let mut response = client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(failed)?;
        let mut file = std::fs::File::create(draft).map_err(|error| error.to_string())?;
        let mut hasher = Sha256::new();
        let mut length = 0_u64;
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            length += chunk.len() as u64;
            if length > self.size {
                return Err(format!("the download of {what} is too large"));
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|error| error.to_string())?;
        }
        file.sync_all().map_err(|error| error.to_string())?;
        self.checked(length, &hasher.finalize(), what)
    }

    fn checked(&self, length: u64, digest: &[u8], what: &str) -> Result<(), String> {
        let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        if length != self.size || digest != self.digest {
            return Err(format!(
                "the download of {what} is damaged ({length} bytes, sha-256 {digest})"
            ));
        }
        Ok(())
    }
}

fn drop_abandoned_drafts(path: &Path, wait: Duration) {
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else {
        return;
    };
    let prefix = format!("{}.part.", stem.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let abandoned = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > wait);
        if abandoned && entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn file_digest(path: &Path) -> Result<Vec<u8>, String> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1 << 16];
    loop {
        let read = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().to_vec())
}

fn size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|metadata| metadata.len())
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
