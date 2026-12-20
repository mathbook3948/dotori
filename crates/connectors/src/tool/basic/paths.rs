//! Where a path may lead: relative paths start in the tools' folder, and every file goes through
//! the gate that keeps dotori's own folder and the owner's credentials out of reach.

use std::io::Read;
use std::path::Path;
use std::path::PathBuf;

use dotori_core::tool::Told;
use dotori_document::Format;
use dotori_document::Kind;
use dotori_document::MAX_FILE;
use dotori_reach::Reach;

use crate::tool::document::Opened;
use crate::tool::document::READ_DOCUMENT;

use super::READ_FILE;

/// Where the file tools work: relative paths start in `folder`, and `reach` decides which files
/// they may touch.
#[derive(Clone, Debug)]
pub struct Files {
    pub folder: PathBuf,
    pub reach: Reach,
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
        let real = self.reach.file(&path)?;
        Ok((path, real))
    }

    pub(crate) fn open_document(&self, path: &str) -> Result<Opened, String> {
        let path = self.resolve(path)?;
        let shown = path.display().to_string();
        let fail = |error: std::io::Error| format!("{shown}: {error}");
        let mut file = self.reach.open(&path)?;
        let meta = file.metadata().map_err(fail)?;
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
