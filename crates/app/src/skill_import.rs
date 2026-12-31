//! Fetches a skill from the internet for `fetch_skill`: one `SKILL.md` at an address, or a skill's
//! folder on GitHub. Every request goes through the web the routines' scripts use, which reaches
//! public addresses only, so an address cannot steer it into this PC or the local network.

use std::time::Duration;

use dotori_mcp::fetch;
use dotori_mcp::fetch::Url;
use dotori_mcp::fetch::WebRequest;
use dotori_mcp::routine::Web;
use dotori_mcp::skills;
use dotori_mcp::skills::Entry;
use dotori_mcp::skills::MAIN;
use serde_json::Value;

const GITHUB: [&str; 2] = ["github.com", "www.github.com"];
const API: &str = "https://api.github.com/";
const RAW: &str = "https://raw.githubusercontent.com/";
const FOLDERS: [&str; 3] = ["references", "scripts", "assets"];
const FETCH_FOR: Duration = Duration::from_secs(90);

/// Where a skill comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// A `SKILL.md` at this address, alone.
    File(Url),
    /// A skill's folder in a GitHub repository, at a branch, tag or commit.
    Folder {
        owner: String,
        repo: String,
        reference: String,
        path: Vec<String>,
    },
}

/// What was fetched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub(crate) files: Vec<Entry>,
    /// What the folder holds that a skill has no place for, and so was left out.
    pub(crate) skipped: Vec<String>,
}

fn plain(segment: &str) -> bool {
    !segment.is_empty() && segment != "." && segment != ".." && !segment.contains(['%', '\\'])
}

impl Source {
    /// The address the source is fetched from, as the skill keeps it in `dotori-source`.
    pub(crate) fn address(&self) -> String {
        match self {
            Self::File(url) => url.to_string(),
            Self::Folder {
                owner,
                repo,
                reference,
                path,
            } => {
                let mut address = format!("https://github.com/{owner}/{repo}/tree/{reference}");
                for part in path {
                    address.push('/');
                    address.push_str(part);
                }
                address
            }
        }
    }

    /// The source an address names: the address of a `SKILL.md` file, or a GitHub folder as
    /// `https://github.com/<owner>/<repo>/tree/<ref>/<path>`, or a GitHub `SKILL.md` page, which
    /// stands for its folder. The address must be one dotori fetches, a public http or https one.
    pub(crate) fn parse(address: &str) -> Result<Self, String> {
        let mut url = Url::parse(address.trim()).map_err(|error| format!("not a URL: {error}"))?;
        fetch::allowed(&url)?;
        url.set_fragment(None);
        let segments: Vec<String> = url
            .path_segments()
            .map(|segments| segments.map(str::to_owned).collect())
            .unwrap_or_default();
        if !url.host_str().is_some_and(|host| GITHUB.contains(&host)) {
            return if segments.last().map(String::as_str) == Some(MAIN) {
                Ok(Self::File(url))
            } else {
                Err(format!(
                    "give the address of a {MAIN} file, or of a skill's folder on GitHub: \
                     https://github.com/<owner>/<repo>/tree/<ref>/<path>"
                ))
            };
        }
        let [owner, repo, kind, reference, path @ ..] = segments.as_slice() else {
            return Err(String::from(
                "a GitHub address must be a skill's folder, \
                 https://github.com/<owner>/<repo>/tree/<ref>/<path>",
            ));
        };
        let mut path = path.to_vec();
        if path.last().is_some_and(String::is_empty) {
            path.pop();
        }
        match kind.as_str() {
            "tree" => {}
            "blob" if path.last().map(String::as_str) == Some(MAIN) => {
                path.pop();
            }
            _ => {
                return Err(String::from(
                    "a GitHub address must be a skill's folder, \
                     https://github.com/<owner>/<repo>/tree/<ref>/<path>",
                ));
            }
        }
        if ![owner, repo, reference]
            .into_iter()
            .chain(&path)
            .all(|part| plain(part))
        {
            return Err(String::from(
                "the address has a name dotori does not fetch: only plain folder and branch names",
            ));
        }
        Ok(Self::Folder {
            owner: owner.clone(),
            repo: repo.clone(),
            reference: reference.clone(),
            path,
        })
    }
}

fn under(base: &str, parts: &[&str]) -> Result<Url, String> {
    let mut url = Url::parse(base).map_err(|error| error.to_string())?;
    url.path_segments_mut()
        .map_err(|()| String::from("not a base address"))?
        .pop_if_empty()
        .extend(parts);
    Ok(url)
}

async fn get(web: &dyn Web, url: Url, json: bool) -> Result<String, String> {
    let headers = if json {
        vec![(
            String::from("accept"),
            dotori_secret::Secret::new(String::from("application/vnd.github+json")),
        )]
    } else {
        Vec::new()
    };
    let shown = url.to_string();
    let answer = web
        .send(WebRequest {
            url: shown.clone(),
            method: String::from("GET"),
            headers,
            body: None,
            stay: false,
            inside: false,
        })
        .await?;
    match answer.status {
        200 => Ok(answer.body),
        404 => Err(format!(
            "{shown} was not found. It may be private, or the branch or path may be wrong. A \
             branch whose name has a slash cannot be named in the address: use a commit instead."
        )),
        403 | 429 => Err(format!(
            "GitHub refused {shown}, most likely because too many requests came from this \
             address. Try again later."
        )),
        status => Err(format!("{shown} answered {status}")),
    }
}

struct Listed {
    name: String,
    folder: bool,
    size: usize,
}

async fn list(
    web: &dyn Web,
    (owner, repo, reference): (&str, &str, &str),
    path: &[&str],
) -> Result<Vec<Listed>, String> {
    let mut parts = vec!["repos", owner, repo, "contents"];
    parts.extend(path);
    let mut url = under(API, &parts)?;
    url.query_pairs_mut().append_pair("ref", reference);
    let body = get(web, url, true).await?;
    let found: Value = serde_json::from_str(&body)
        .map_err(|error| format!("GitHub's answer is not a folder listing: {error}"))?;
    let Some(entries) = found.as_array() else {
        return Err(String::from(
            "that address is a file, not a skill's folder: give the folder",
        ));
    };
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let folder = match entry.get("type")?.as_str()? {
                "dir" => true,
                "file" => false,
                _ => return None,
            };
            let size = entry
                .get("size")
                .and_then(Value::as_u64)
                .map_or(0, |size| usize::try_from(size).unwrap_or(usize::MAX));
            Some(Listed {
                name: entry.get("name")?.as_str()?.to_owned(),
                folder,
                size,
            })
        })
        .collect())
}

fn text_of(path: &str, body: String) -> Result<Entry, String> {
    if body.contains('\u{FFFD}') {
        return Err(format!(
            "`{path}` is not UTF-8 text, and a skill's files are"
        ));
    }
    Ok(Entry {
        path: path.to_owned(),
        text: body,
    })
}

async fn folder(
    web: &dyn Web,
    (owner, repo, reference): (&str, &str, &str),
    path: &[String],
) -> Result<Fetched, String> {
    let at: Vec<&str> = path.iter().map(String::as_str).collect();
    let top = list(web, (owner, repo, reference), &at).await?;
    let mut wanted: Vec<(String, Vec<String>)> = Vec::new();
    let mut fetched = Fetched::default();
    let mut limits = Vec::new();
    for item in &top {
        if item.name.starts_with('.') {
            continue;
        }
        if !item.folder && item.name == MAIN {
            limits.push((MAIN.to_owned(), item.size, skills::MAX_SKILL_MD));
            wanted.push((MAIN.to_owned(), vec![MAIN.to_owned()]));
        } else if item.folder && FOLDERS.contains(&item.name.as_str()) {
            let mut deeper = at.clone();
            deeper.push(&item.name);
            for file in list(web, (owner, repo, reference), &deeper).await? {
                let shown = format!("{}/{}", item.name, file.name);
                if file.folder {
                    fetched.skipped.push(format!("{shown}/"));
                    continue;
                }
                if !skills::is_path(&shown) {
                    fetched.skipped.push(shown);
                    continue;
                }
                limits.push((shown.clone(), file.size, skills::MAX_FILE));
                wanted.push((shown, vec![item.name.clone(), file.name]));
            }
        } else {
            fetched.skipped.push(if item.folder {
                format!("{}/", item.name)
            } else {
                item.name.clone()
            });
        }
    }
    if wanted.is_empty() {
        return Err(format!("that folder has no {MAIN}"));
    }
    if wanted.len() > skills::MAX_FILES {
        return Err(format!(
            "the skill has more than {} files",
            skills::MAX_FILES
        ));
    }
    if let Some((shown, _, longest)) = limits.iter().find(|(_, size, longest)| size > longest) {
        return Err(format!("`{shown}` is longer than {} KiB", longest / 1024));
    }
    for (shown, parts) in wanted {
        let mut address = vec![owner, repo, reference];
        address.extend(&at);
        address.extend(parts.iter().map(String::as_str));
        let body = get(web, under(RAW, &address)?, false).await?;
        fetched.files.push(text_of(&shown, body)?);
    }
    Ok(fetched)
}

/// The files `source` names, as they stand there now, or why they could not be fetched.
pub(crate) async fn fetch(web: &dyn Web, source: &Source) -> Result<Fetched, String> {
    let work = async {
        match source {
            Source::File(url) => Ok(Fetched {
                files: vec![text_of(MAIN, get(web, url.clone(), false).await?)?],
                skipped: Vec::new(),
            }),
            Source::Folder {
                owner,
                repo,
                reference,
                path,
            } => folder(web, (owner, repo, reference), path).await,
        }
    };
    tokio::time::timeout(FETCH_FOR, work)
        .await
        .map_err(|_| String::from("the skill did not arrive in time"))?
}

#[cfg(test)]
#[path = "skill_import.test.rs"]
mod tests;
