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

const WARN_HELD_BYTES: u64 = 8_500_000_000;

const REPLACED_BY_NEWER: [&str; 8] = [
    "v0-rust-",
    "ccache-",
    "cocoapods-",
    "gradle-home-",
    "gradle-build-cache-",
    "ubrn-",
    "bun-",
    "playwright-",
];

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

/// What the repository's cache holds after pruning, by the place that saved it and by family.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub saved_by: String,
    pub family: String,
    pub entries: usize,
    pub bytes: u64,
    /// When any entry of the family was last restored, which is what GitHub evicts by.
    pub read_at: String,
}

/// Every entry the repository still holds, summed by saving place and family, largest first.
pub fn held(github: &mut impl GitHub, repo: &str) -> Result<Vec<Held>, String> {
    let mut held: Vec<Held> = Vec::new();
    for page in 1.. {
        let listed = github.get(&format!(
            "repos/{repo}/actions/caches?per_page={PAGE}&page={page}"
        ))?;
        let listed = listed["actions_caches"]
            .as_array()
            .ok_or_else(|| format!("the cache list has no entries: {listed}"))?;
        for value in listed {
            let name = entry(value)?.name;
            let text = |field: &str| value[field].as_str().unwrap_or_default().to_owned();
            let saved_by = text("ref");
            let family = family(&name).unwrap_or(&name).to_owned();
            let bytes = value["size_in_bytes"].as_u64().unwrap_or_default();
            let read_at = text("last_accessed_at");
            match held
                .iter_mut()
                .find(|sum| sum.saved_by == saved_by && sum.family == family)
            {
                Some(sum) => {
                    sum.entries += 1;
                    sum.bytes += bytes;
                    sum.read_at = sum.read_at.clone().max(read_at);
                }
                None => held.push(Held {
                    saved_by,
                    family,
                    entries: 1,
                    bytes,
                    read_at,
                }),
            }
        }
        if listed.len() < PAGE {
            break;
        }
    }
    held.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.family.cmp(&b.family)));
    Ok(held)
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

pub fn pressure_warning(held: &[Held]) -> Option<String> {
    let total: u64 = held.iter().map(|sum| sum.bytes).sum();
    (total >= WARN_HELD_BYTES).then(|| {
        format!(
            "Actions cache holds {} MB, near GitHub's 10000 MB limit (threshold {} MB)",
            total / 1_000_000,
            WARN_HELD_BYTES / 1_000_000
        )
    })
}

/// `xtask caches`: deletes the cache entries on main that a newer entry has replaced, then prints
/// what the repository still holds, so a family that crowds the others out shows in the log.
pub fn run() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let repo = std::env::var("GITHUB_REPOSITORY").map_err(|_| "GITHUB_REPOSITORY is not set")?;
    let deleted = prune(&mut Gh, &repo)?;
    for name in &deleted {
        println!("deleted {name}");
    }
    println!("{} replaced cache entries deleted", deleted.len());
    match held(&mut Gh, &repo) {
        Ok(held) => {
            for sum in &held {
                println!(
                    "held {:>6} MB {:>3} {} {} {}",
                    sum.bytes / 1_000_000,
                    sum.entries,
                    sum.read_at,
                    sum.saved_by,
                    sum.family
                );
            }
            println!(
                "{} MB held in all",
                held.iter().map(|sum| sum.bytes).sum::<u64>() / 1_000_000
            );
            if let Some(warning) = pressure_warning(&held) {
                println!("::warning::{warning}");
            }
        }
        Err(error) => println!("what the cache holds could not be listed: {error}"),
    }
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "caches.test.rs"]
mod tests;
