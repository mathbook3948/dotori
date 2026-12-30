//! What a call to put files into the page asks for: files of the PC whose browser has the page, the
//! site the owner allowed them for, and where on the page they go. Every file is checked before
//! the browser is touched, so a call that names something else than a readable file does nothing.

use std::path::Path;

use dotori_reach::Reach;
use reqwest::Url;
use serde_json::Value;

const MAX_FILES: usize = 50;

/// An upload as the model asked for it, with its files checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Upload {
    /// Each file's full path, with links followed.
    pub(crate) files: Vec<String>,
    /// The host the page must be on, as the owner read it on the card, with `http://` before it
    /// when they allowed a page that is not on https.
    pub(crate) site: String,
    /// The element of the page the files go to, by its number in the last read.
    pub(crate) at: Option<u64>,
    /// Whether the files are dropped on that element instead of chosen through it.
    pub(crate) drop: bool,
}

impl Upload {
    /// The upload `arguments` ask for, with each file checked where `reach` lets the model take
    /// files from.
    pub(crate) fn parse(arguments: &Value, reach: &Reach) -> Result<Self, String> {
        let site = arguments
            .get("site")
            .and_then(Value::as_str)
            .map(shown_site)
            .filter(|site| !site.is_empty())
            .ok_or("`site` is required: the host of the page the files go to")?;
        let at = match arguments.get("ref") {
            None | Some(Value::Null) => None,
            Some(at) => Some(
                at.as_u64()
                    .ok_or("`ref` is an element's [n] in read_page")?,
            ),
        };
        let drop = arguments
            .get("drop")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if drop && at.is_none() {
            return Err(String::from(
                "`drop` needs `ref`: the area to drop the files on",
            ));
        }
        let named = arguments
            .get("files")
            .and_then(Value::as_array)
            .filter(|files| !files.is_empty())
            .ok_or("`files` is required: the full paths of the files to put in")?;
        if named.len() > MAX_FILES {
            return Err(format!("at most {MAX_FILES} files go in at once"));
        }
        let files = named
            .iter()
            .map(|file| {
                file.as_str()
                    .ok_or("each file is a path")
                    .map_err(String::from)
                    .and_then(|file| checked(file, reach))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            files,
            site,
            at,
            drop,
        })
    }

    /// Refuses a document at `href` that is not on the site the owner allowed.
    pub(crate) fn on_site(&self, href: &str) -> Result<(), String> {
        if !["https://", "http://"]
            .iter()
            .any(|web| href.starts_with(web))
        {
            return Err(format!(
                "the files would go to {href}, which is not a website, so dotori put no file in"
            ));
        }
        let site = shown_site(href);
        if site != self.site {
            return Err(format!(
                "the files would go to {site}, not to {} that the owner allowed, so dotori put no \
                 file in. Give `site` as {site} if that is where the owner wants them",
                self.site
            ));
        }
        Ok(())
    }

    /// The files' names, as the model is told what went in.
    pub(crate) fn names(&self) -> String {
        self.files
            .iter()
            .map(|file| {
                Path::new(file)
                    .file_name()
                    .map_or_else(|| file.clone(), |name| name.to_string_lossy().into_owned())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn shown_site(site: &str) -> String {
    let host = host_of(site);
    match Url::parse(site.trim()) {
        Ok(url) if url.scheme() == "http" => format!("http://{host}"),
        _ => host,
    }
}

/// The host of `site`, which is a host or an address, in lower case.
pub(crate) fn host_of(site: &str) -> String {
    let site = site.trim();
    if site.contains("://")
        && let Ok(url) = Url::parse(site)
        && let Some(host) = url.host_str()
    {
        return match url.port() {
            Some(port) => format!("{host}:{port}").to_lowercase(),
            None => host.to_lowercase(),
        };
    }
    site.trim_end_matches('/').to_lowercase()
}

fn checked(file: &str, reach: &Reach) -> Result<String, String> {
    let path = Path::new(file);
    if !path.is_absolute() {
        return Err(format!(
            "{file} is not a full path; give the file's full path"
        ));
    }
    let found = std::fs::metadata(path)
        .map_err(|_| format!("{file} is not on the PC whose browser has the page"))?;
    if std::fs::symlink_metadata(path).is_ok_and(|link| link.file_type().is_symlink()) {
        return Err(format!(
            "{file} is a link to another file; give the path of the file itself"
        ));
    }
    if found.is_dir() {
        return Err(format!("{file} is a folder; name the files in it"));
    }
    reach.open(path)?;
    let real = reach.file(path)?;
    Ok(real.to_string_lossy().into_owned())
}

#[cfg(test)]
#[path = "upload.test.rs"]
mod tests;
