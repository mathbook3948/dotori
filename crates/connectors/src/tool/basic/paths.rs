//! Where a path may lead: the folders the tools reach, links followed, files opened as they are.

use std::fs::File;
use std::io::Read;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use dotori_core::tool::Told;
use dotori_document::Format;
use dotori_document::Kind;
use dotori_document::MAX_FILE;

use crate::tool::document::Opened;
use crate::tool::document::READ_DOCUMENT;

use super::Private;
use super::READ_FILE;

const HOPS: u8 = 40;

/// Where the file tools work: relative paths start in `folder`, and `private` is the folder they
/// leave alone apart from its work folder.
#[derive(Clone, Debug)]
pub struct Files {
    pub folder: PathBuf,
    pub private: Option<Private>,
}

impl Files {
    pub(crate) fn resolve(&self, path: &str) -> Result<PathBuf, String> {
        if path.trim().is_empty() {
            return Err(String::from("the path is empty"));
        }
        let path = Path::new(path);
        Ok(if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.folder.join(path)
        })
    }

    pub(crate) fn file(&self, path: &str) -> Result<(PathBuf, PathBuf), String> {
        let path = self.resolve(path)?;
        if let Some(private) = &self.private
            && !private.plain_work()
        {
            return Err(String::from(
                "dotori's work folder is not a plain folder inside dotori's folder, so these \
                 tools wait until it is one again",
            ));
        }
        let real = followed(&path, &mut HOPS.clone());
        self.allowed(&real, &path)?;
        Ok((path, real))
    }

    fn allowed(&self, real: &Path, shown: &Path) -> Result<(), String> {
        let Some(private) = &self.private else {
            return Ok(());
        };
        let open = followed(&private.open, &mut HOPS.clone());
        let folder = followed(&private.folder, &mut HOPS.clone());
        let inside = real.starts_with(&folder) || same_within(real, &folder);
        let work = real.starts_with(&open) || same_within(real, &open);
        if (inside && !work) || elsewhere_spelled(real) {
            return Err(format!(
                "{} is dotori's own; these tools work only in its work folder there",
                shown.display()
            ));
        }
        Ok(())
    }

    pub(crate) fn held(&self, opened: &File, real: &Path, shown: &Path) -> Result<(), String> {
        if self.private.is_none() {
            return Ok(());
        }
        let at =
            opened_at(opened, real).map_err(|error| format!("{}: {error}", shown.display()))?;
        self.allowed(&at, shown)
    }

    pub(crate) fn open_document(&self, path: &str) -> Result<Opened, String> {
        let (path, real) = self.file(path)?;
        let shown = path.display().to_string();
        let fail = |error: std::io::Error| format!("{shown}: {error}");
        if !std::fs::metadata(&real).map_err(fail)?.is_file() {
            return Err(format!("{shown} is not a file"));
        }
        let mut file = opening(&real).map_err(fail)?;
        self.held(&file, &real, &path)?;
        let meta = file.metadata().map_err(fail)?;
        if !meta.is_file() {
            return Err(format!("{shown} is not a file"));
        }
        let format = match dotori_document::sniff(&mut file).map_err(fail)? {
            Kind::Document(format) => format,
            Kind::Other(what) => {
                return Err(Told::happened(format!(
                    "{shown} is {what}, and only {} documents read this way",
                    Format::listed()
                ))
                .text());
            }
            Kind::Unknown => {
                return Err(Told::happened(format!(
                    "{shown} is not a {} document",
                    Format::listed()
                ))
                .next(format!("Read a text file with {READ_FILE}."))
                .text());
            }
        };
        if meta.len() > MAX_FILE {
            return Err(format!(
                "{shown} is larger than {} MiB, more than {READ_DOCUMENT} reads",
                MAX_FILE / 1024 / 1024
            ));
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .map_err(fail)?;
        if bytes.len() as u64 > MAX_FILE {
            return Err(format!(
                "{shown} is larger than {} MiB, more than {READ_DOCUMENT} reads",
                MAX_FILE / 1024 / 1024
            ));
        }
        Ok(Opened {
            shown,
            format,
            bytes,
        })
    }
}

fn followed(path: &Path, hops: &mut u8) -> PathBuf {
    let mut real = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                real.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir => real.push(part),
            Component::Normal(_) => {
                real.push(part);
                if let Ok(resolved) = real.canonicalize() {
                    real = resolved;
                } else if *hops > 0
                    && let Ok(target) = std::fs::read_link(&real)
                {
                    *hops -= 1;
                    real.pop();
                    real = followed(&real.join(target), hops);
                }
            }
        }
    }
    real
}

#[cfg(unix)]
fn same_within(path: &Path, folder: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(folder) = std::fs::metadata(folder) else {
        return false;
    };
    path.ancestors()
        .filter_map(|known| std::fs::metadata(known).ok())
        .any(|known| known.dev() == folder.dev() && known.ino() == folder.ino())
}

#[cfg(not(unix))]
fn same_within(_path: &Path, _folder: &Path) -> bool {
    false
}

fn elsewhere_spelled(path: &Path) -> bool {
    let text = path.to_string_lossy();
    cfg!(windows)
        && (text.starts_with(r"\\?\UNC\")
            || (text.starts_with(r"\\") && !text.starts_with(r"\\?\")))
}

#[cfg(unix)]
pub(super) fn opening(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
}

#[cfg(not(unix))]
pub(super) fn opening(path: &Path) -> std::io::Result<File> {
    File::open(path)
}

#[cfg(target_os = "linux")]
fn opened_at(opened: &File, _real: &Path) -> std::io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", opened.as_raw_fd()))
}

#[cfg(target_os = "macos")]
fn opened_at(opened: &File, _real: &Path) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let path = rustix::fs::getpath(opened)?;
    Ok(PathBuf::from(std::ffi::OsString::from_vec(
        path.into_bytes(),
    )))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn opened_at(_opened: &File, real: &Path) -> std::io::Result<PathBuf> {
    real.canonicalize()
}
