//! Each store keeps the schema of every format it shipped under its crate's `formats/` folder.
//! Files already in that format on the owner's disk never run its schema again, so a kept schema
//! must never change once it is on main: a change to the tables is a new format.

use std::error::Error;
use std::path::Path;
use std::process::Command;

/// Every kept schema of `base`, by path, with the text that path holds in `base` and now.
pub fn violations(kept: &[(String, String, Option<String>)]) -> Vec<String> {
    let mut found = Vec::new();
    for (path, then, now) in kept {
        match now {
            None => found.push(format!(
                "{path} was removed; a format files on disk are in keeps its schema"
            )),
            Some(now) if now != then => found.push(format!(
                "{path} changed; a shipped format keeps its schema, so add a new format with a step"
            )),
            Some(_) => {}
        }
    }
    found
}

fn git(workspace_root: &Path, args: &[&str]) -> Result<Option<Vec<u8>>, Box<dyn Error>> {
    let out = Command::new("git")
        .current_dir(workspace_root)
        .args(args)
        .output()?;
    Ok(out.status.success().then_some(out.stdout))
}

fn is_pull_request() -> bool {
    std::env::var("GITHUB_EVENT_NAME").is_ok_and(|event| event.starts_with("pull_request"))
}

/// The `git fetch` of main: a full clone fetches as usual, and a shallow one fetches main's
/// history only when the check needs to know whether HEAD is on main.
pub fn fetch_args(shallow: bool, history: bool) -> Vec<&'static str> {
    let mut fetch = vec!["fetch", "--quiet", "--no-tags"];
    match (shallow, history) {
        (true, true) => fetch.push("--unshallow"),
        (true, false) => fetch.push("--depth=1"),
        (false, _) => {}
    }
    fetch.extend(["origin", "main"]);
    fetch
}

fn main_ref(workspace_root: &Path, history: bool) -> Result<&'static str, Box<dyn Error>> {
    let shallow = git(workspace_root, &["rev-parse", "--is-shallow-repository"])?
        .is_some_and(|out| out.starts_with(b"true"));
    if git(workspace_root, &fetch_args(shallow, history))?.is_some() {
        return Ok("FETCH_HEAD");
    }
    const LOCAL_MAIN: &str = "origin/main";
    eprintln!("formats-kept: cannot fetch main, so it compares with the local {LOCAL_MAIN}");
    git(
        workspace_root,
        &["rev-parse", "--verify", "--quiet", LOCAL_MAIN],
    )?
    .map(|_| LOCAL_MAIN)
    .ok_or_else(|| "cannot fetch main to compare the kept schemas with".into())
}

pub fn run(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let pull_request = is_pull_request();
    let base = main_ref(workspace_root, !pull_request)?;
    let on_main = !pull_request
        && git(
            workspace_root,
            &["merge-base", "--is-ancestor", "HEAD", base],
        )?
        .is_some();
    if on_main {
        return Ok(Vec::new());
    }
    let listed = git(
        workspace_root,
        &["ls-tree", "-r", "--name-only", base, "--", "crates"],
    )?
    .ok_or("cannot list the kept schemas on main")?;
    let mut kept = Vec::new();
    for path in String::from_utf8(listed)?.lines() {
        if !path.contains("/formats/") || !path.ends_with(".sql") {
            continue;
        }
        let then = git(workspace_root, &["show", &format!("{base}:{path}")])?
            .ok_or_else(|| format!("cannot read {path} on main"))?;
        let now = std::fs::read(workspace_root.join(path)).ok();
        kept.push((
            path.to_owned(),
            String::from_utf8(then)?,
            now.map(String::from_utf8).transpose()?,
        ));
    }
    Ok(violations(&kept))
}

#[cfg(test)]
#[path = "formats_kept.test.rs"]
mod tests;
