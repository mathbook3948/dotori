//! Keeps the repository's Actions cache to the entries a later run can still restore.
//!
//! A cache entry cannot be overwritten, so a job whose inputs moved saves a new entry beside the
//! old one. GitHub frees space only once the whole repository passes its limit, and then drops
//! whichever entries were read longest ago, which says nothing about which entry replaced which.
//! This step drops the replaced ones itself, right after the runs that save.
//!
//! An entry is replaced only where a restore without an exact match takes the newest entry of
//! the same family: the name without its last `-` part, which is a lockfile's hash or a commit.

use serde_json::Value;

use crate::publish::Gh;
use crate::publish::GitHub;

const PAGE: usize = 100;
const SAVING_REF: &str = "refs/heads/main";

const REPLACED_BY_NEWER: [&str; 5] = ["v0-rust-", "ccache-", "cocoapods-", "gradle-home-", "ubrn-"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub name: String,
    /// GitHub's hash of the saved paths and compression, which sets apart entries that share a
    /// name but cannot stand in for each other.
    pub version: String,
    pub created_at: String,
}

fn family(name: &str) -> Option<&str> {
    REPLACED_BY_NEWER
        .iter()
        .any(|prefix| name.starts_with(prefix))
        .then(|| name.rsplit_once('-'))
        .flatten()
        .map(|(family, _)| family)
}

/// The entries that a newer entry of the same family and version has replaced.
pub fn replaced(entries: &[Entry]) -> Vec<&Entry> {
    let newest_of = |entry: &Entry| {
        let family = family(&entry.name)?;
        entries
            .iter()
            .filter(|other| {
                other.version == entry.version && self::family(&other.name) == Some(family)
            })
            .max_by_key(|other| (other.created_at.as_str(), other.id))
    };
    entries
        .iter()
        .filter(|entry| newest_of(entry).is_some_and(|newest| newest.id != entry.id))
        .collect()
}

fn entry(value: &Value) -> Result<Entry, String> {
    let text = |name: &str| {
        value[name]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("a cache entry has no {name}: {value}"))
    };
    Ok(Entry {
        id: value["id"]
            .as_u64()
            .ok_or_else(|| format!("a cache entry has no id: {value}"))?,
        name: text("key")?,
        version: text("version")?,
        created_at: text("created_at")?,
    })
}

fn saved_on_main(github: &mut impl GitHub, repo: &str) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    for page in 1.. {
        let listed = github.get(&format!(
            "repos/{repo}/actions/caches?ref={SAVING_REF}&per_page={PAGE}&page={page}"
        ))?;
        let listed = listed["actions_caches"]
            .as_array()
            .ok_or_else(|| format!("the cache list has no entries: {listed}"))?;
        for value in listed {
            entries.push(entry(value)?);
        }
        if listed.len() < PAGE {
            break;
        }
    }
    Ok(entries)
}

/// Deletes every replaced entry saved on main and returns their names.
pub fn prune(github: &mut impl GitHub, repo: &str) -> Result<Vec<String>, String> {
    let entries = saved_on_main(github, repo)?;
    let mut deleted = Vec::new();
    for entry in replaced(&entries) {
        github.delete(&format!("repos/{repo}/actions/caches/{}", entry.id))?;
        deleted.push(entry.name.clone());
    }
    Ok(deleted)
}

/// `xtask caches`: deletes the cache entries on main that a newer entry has replaced.
pub fn run() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let repo = std::env::var("GITHUB_REPOSITORY").map_err(|_| "GITHUB_REPOSITORY is not set")?;
    let deleted = prune(&mut Gh, &repo)?;
    for name in &deleted {
        println!("deleted {name}");
    }
    println!("{} replaced cache entries deleted", deleted.len());
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "caches.test.rs"]
mod tests;
