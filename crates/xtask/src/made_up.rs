//! Keeps real people and companies out of samples, tests and documents.
//!
//! The rules look at the shape of a value, so no real value is written down here. An account name
//! or a street address has no such shape, and a review has to catch it. A PC name that Windows
//! made of letters alone passes, because it reads like a word such as `desktop-outline`.

use std::error::Error;
use std::path::Path;
use std::process::Command;

const VENDORED: [&str; 2] = [".agents/skills/", "vendor/"];

const RESERVED_DOMAINS: [&str; 3] = ["example.com", "example.net", "example.org"];
const RESERVED_ENDINGS: [&str; 4] = ["example", "test", "invalid", "localhost"];
const KEPT_DOMAINS: [&str; 1] = ["users.noreply.github.com"];

const FILE_ENDINGS: [&str; 6] = ["png", "jpg", "jpeg", "svg", "webp", "gif"];
const GIT_USER: &str = "git";

const SLACK: &str = ".slack.com";
const SLACK_SERVICES: [&str; 4] = ["api", "files", "app", "www"];

const MADE_UP: &str = "example";

const MAC_NAME: &str = "-macbook";

const WINDOWS_NAMES: [&str; 2] = ["desktop-", "laptop-"];
const WINDOWS_NAME_TAIL: usize = 7;

#[derive(Debug, PartialEq, Eq)]
pub struct RealLooking {
    pub line: usize,
    pub why: &'static str,
}

fn in_host(candidate: char) -> bool {
    candidate.is_ascii_alphanumeric() || matches!(candidate, '-' | '.')
}

fn is_reserved(domain: &str) -> bool {
    let ending = domain.rsplit('.').next().unwrap_or_default();
    KEPT_DOMAINS.contains(&domain)
        || RESERVED_ENDINGS.contains(&ending)
        || RESERVED_DOMAINS.iter().any(|reserved| {
            domain
                .strip_suffix(reserved)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
}

fn has_real_email(line: &str) -> bool {
    line.match_indices('@').any(|(at, _)| {
        let name = line[..at]
            .rsplit(|before: char| !in_host(before) && !matches!(before, '_' | '+' | '%'))
            .next()
            .unwrap_or_default();
        let after = &line[at + 1..];
        let end = after
            .find(|next: char| !in_host(next))
            .unwrap_or(after.len());
        let domain = after[..end].trim_end_matches(['.', '-']);
        let is_domain = domain.rsplit_once('.').is_some_and(|(_, ending)| {
            ending.len() >= 2
                && ending.chars().all(|letter| letter.is_ascii_alphabetic())
                && !FILE_ENDINGS.contains(&ending)
        });
        !name.is_empty() && name != GIT_USER && is_domain && !is_reserved(domain)
    })
}

fn has_real_slack(line: &str) -> bool {
    line.match_indices(SLACK).any(|(at, _)| {
        let workspace = line[..at]
            .rsplit(|before: char| !in_host(before))
            .next()
            .unwrap_or_default();
        !workspace.is_empty()
            && workspace.split('-').next() != Some(MADE_UP)
            && !SLACK_SERVICES.contains(&workspace)
    })
}

fn has_real_windows_name(line: &str) -> bool {
    WINDOWS_NAMES.iter().any(|start| {
        line.match_indices(start).any(|(at, _)| {
            let tail: String = line[at + start.len()..]
                .chars()
                .take_while(|next| next.is_ascii_alphanumeric() || *next == '-')
                .collect();
            tail.len() == WINDOWS_NAME_TAIL
                && tail.chars().all(|next| next.is_ascii_alphanumeric())
                && tail.chars().any(|next| next.is_ascii_digit())
        })
    })
}

fn has_real_mac_name(line: &str) -> bool {
    line.match_indices(MAC_NAME).any(|(at, _)| {
        let owner = line[..at]
            .rsplit(|before: char| !before.is_alphanumeric() && before != '-')
            .next()
            .unwrap_or_default();
        !owner.is_empty() && owner.split('-').next() != Some(MADE_UP)
    })
}

pub fn real_looking_in(text: &str) -> Vec<RealLooking> {
    text.lines()
        .enumerate()
        .flat_map(|(index, line)| {
            let line = line.to_ascii_lowercase();
            [
                (
                    has_real_email(&line),
                    "an email address outside the reserved example domains",
                ),
                (
                    has_real_slack(&line),
                    "a Slack workspace whose name does not start with example-",
                ),
                (
                    has_real_windows_name(&line),
                    "a PC name in the form Windows gives out",
                ),
                (
                    has_real_mac_name(&line),
                    "a Mac name that does not start with example",
                ),
            ]
            .into_iter()
            .filter(|(found, _)| *found)
            .map(move |(_, why)| RealLooking {
                line: index + 1,
                why,
            })
        })
        .collect()
}

pub fn run(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let listing = Command::new("git")
        .current_dir(workspace_root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()?;
    if !listing.status.success() {
        return Err("git ls-files failed".into());
    }

    let mut violations = Vec::new();
    let project_files = String::from_utf8(listing.stdout)?;
    for path in project_files.split('\0').filter(|path| {
        !path.is_empty() && !VENDORED.iter().any(|vendored| path.starts_with(vendored))
    }) {
        let Ok(bytes) = std::fs::read(workspace_root.join(path)) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        violations.extend(
            real_looking_in(&text)
                .into_iter()
                .map(|found| format!("{path}:{}: {}", found.line, found.why)),
        );
    }
    Ok(violations)
}

#[cfg(test)]
#[path = "made_up.test.rs"]
mod tests;
