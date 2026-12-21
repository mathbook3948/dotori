//! Publishes a dotori release from files a release run built and checked.
//!
//! The steps speak to GitHub's REST API through [`GitHub`], so the tests run them against a model
//! of that API, including what it hides: a draft release is not found by its tag.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;
use serde_json::json;
use sha2::Digest;
use sha2::Sha256;

const PAGE: usize = 100;
const RELEASE_WORKFLOW: &str = ".github/workflows/release.yml";
const REQUIRED_JOBS: [&str; 3] = ["tag", "advisories", "checksums"];
const CHECK_JOBS: &str = "check (";
const PUBLISH_JOBS: &str = "publish";

/// The calls the publish steps make, one per REST request.
pub trait GitHub {
    fn get(&mut self, path: &str) -> Result<Value, String>;
    fn download(&mut self, path: &str) -> Result<Vec<u8>, String>;
    fn send(&mut self, method: &str, path: &str, body: &Value) -> Result<Value, String>;
    fn delete(&mut self, path: &str) -> Result<(), String>;
    fn upload(&mut self, url: &str, file: &Path) -> Result<Value, String>;
}

/// A release to publish: its tag, the commit that tag must name, and the files that go in it.
#[derive(Debug)]
pub struct Release {
    pub repo: String,
    pub tag: String,
    pub commit: String,
    pub notes: String,
    pub dist: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Published {
    Now,
    Already,
}

pub fn publish(github: &mut impl GitHub, release: &Release) -> Result<Published, String> {
    check_tag(github, release)?;
    let built = built_sums(&release.dist)?;
    let mut found = releases_of_tag(github, release)?;
    if found.is_empty() {
        let made = github.send(
            "POST",
            &format!("repos/{}/releases", release.repo),
            &json!({
                "tag_name": release.tag,
                "name": format!("dotori {}", release.tag),
                "body": release.notes,
                "draft": true,
            }),
        )?;
        let id = made["id"]
            .as_u64()
            .ok_or_else(|| format!("GitHub made a release of {} with no id", release.tag))?;
        found = vec![(id, true)];
    }
    let [(id, draft)] = found[..] else {
        return Err(format!(
            "{} releases name {}, where one should",
            found.len(),
            release.tag
        ));
    };
    let outcome = if draft {
        for name in built.keys() {
            replace_asset(github, release, id, name)?;
        }
        holds(github, release, id, &built)?;
        github.send(
            "PATCH",
            &format!("repos/{}/releases/{id}", release.repo),
            &json!({ "draft": false }),
        )?;
        Published::Now
    } else {
        holds(github, release, id, &built)?;
        Published::Already
    };
    let now = github.get(&format!("repos/{}/releases/{id}", release.repo))?;
    if now["draft"] != Value::Bool(false) {
        return Err(format!("release {} is still a draft", release.tag));
    }
    check_tag(github, release)?;
    Ok(outcome)
}

/// Checks that run `run` is a release run of the commit `commit` at tag `tag` whose every job
/// before publishing succeeded, so its files may be published without building them again.
pub fn check_run(
    github: &mut impl GitHub,
    repo: &str,
    run: &str,
    tag: &str,
    commit: &str,
) -> Result<(), String> {
    let found = github.get(&format!("repos/{repo}/actions/runs/{run}"))?;
    let field = |name: &str| found[name].as_str().unwrap_or_default().to_owned();
    if field("path") != RELEASE_WORKFLOW {
        return Err(format!(
            "run {run} is {}, not {RELEASE_WORKFLOW}",
            field("path")
        ));
    }
    if field("head_branch") != tag {
        return Err(format!(
            "run {run} ran on {}, not {tag}",
            field("head_branch")
        ));
    }
    if field("head_sha") != commit {
        return Err(format!(
            "run {run} built {}, not {commit}",
            field("head_sha")
        ));
    }
    let jobs = list(
        github,
        &format!("repos/{repo}/actions/runs/{run}/jobs?filter=latest"),
        Some("jobs"),
    )?;
    let mut seen = Vec::new();
    for job in &jobs {
        let name = job["name"].as_str().unwrap_or_default();
        if name.starts_with(PUBLISH_JOBS) {
            continue;
        }
        if job["conclusion"].as_str() != Some("success") {
            return Err(format!("run {run} job {name} did not succeed"));
        }
        seen.push(name);
    }
    for needed in REQUIRED_JOBS {
        if !seen.contains(&needed) {
            return Err(format!("run {run} has no successful {needed} job"));
        }
    }
    if !seen.iter().any(|name| name.starts_with(CHECK_JOBS)) {
        return Err(format!("run {run} has no successful check job"));
    }
    Ok(())
}

fn tagged_commit(github: &mut impl GitHub, release: &Release) -> Result<String, String> {
    let reference = github.get(&format!(
        "repos/{}/git/ref/tags/{}",
        release.repo, release.tag
    ))?;
    let mut object = reference["object"].clone();
    while object["type"] == "tag" {
        let sha = object["sha"].as_str().unwrap_or_default();
        object = github.get(&format!("repos/{}/git/tags/{sha}", release.repo))?["object"].clone();
    }
    if object["type"] != "commit" {
        return Err(format!("tag {} names no commit", release.tag));
    }
    Ok(object["sha"].as_str().unwrap_or_default().to_owned())
}

fn check_tag(github: &mut impl GitHub, release: &Release) -> Result<(), String> {
    let tagged = tagged_commit(github, release)?;
    if tagged == release.commit {
        Ok(())
    } else {
        Err(format!(
            "tag {} names {tagged}, not the commit built here, {}",
            release.tag, release.commit
        ))
    }
}

fn query_value(text: &str) -> String {
    text.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
        encoded
    })
}

fn releases_of_tag(
    github: &mut impl GitHub,
    release: &Release,
) -> Result<Vec<(u64, bool)>, String> {
    let all = list(github, &format!("repos/{}/releases", release.repo), None)?;
    Ok(all
        .iter()
        .filter(|found| found["tag_name"].as_str() == Some(release.tag.as_str()))
        .filter_map(|found| Some((found["id"].as_u64()?, found["draft"].as_bool()?)))
        .collect())
}

fn replace_asset(
    github: &mut impl GitHub,
    release: &Release,
    id: u64,
    name: &str,
) -> Result<(), String> {
    for stale in assets(github, release, id)? {
        if stale.name == name {
            github.delete(&format!(
                "repos/{}/releases/assets/{}",
                release.repo, stale.id
            ))?;
        }
    }
    github.upload(
        &format!(
            "https://uploads.github.com/repos/{}/releases/{id}/assets?name={}",
            release.repo,
            query_value(name)
        ),
        &release.dist.join(name),
    )?;
    Ok(())
}

fn holds(
    github: &mut impl GitHub,
    release: &Release,
    id: u64,
    built: &BTreeMap<String, String>,
) -> Result<(), String> {
    let mut released = BTreeMap::new();
    for asset in assets(github, release, id)? {
        let hash = match asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
        {
            Some(hash) => hash.to_owned(),
            None => sha256(&github.download(&format!(
                "repos/{}/releases/assets/{}",
                release.repo, asset.id
            ))?),
        };
        released.insert(asset.name, hash);
    }
    if &released == built {
        return Ok(());
    }
    let mut differences = String::new();
    for (name, hash) in built {
        if released.get(name) != Some(hash) {
            let _ = write!(
                differences,
                "\n  built {name} {hash}, released {:?}",
                released.get(name)
            );
        }
    }
    for name in released.keys().filter(|name| !built.contains_key(*name)) {
        let _ = write!(differences, "\n  released {name}, which was not built");
    }
    Err(format!(
        "release {} does not hold exactly the files built here:{differences}",
        release.tag
    ))
}

#[derive(Debug)]
struct Asset {
    id: u64,
    name: String,
    digest: Option<String>,
}

fn assets(github: &mut impl GitHub, release: &Release, id: u64) -> Result<Vec<Asset>, String> {
    let all = list(
        github,
        &format!("repos/{}/releases/{id}/assets", release.repo),
        None,
    )?;
    Ok(all
        .iter()
        .filter_map(|asset| {
            Some(Asset {
                id: asset["id"].as_u64()?,
                name: asset["name"].as_str()?.to_owned(),
                digest: asset["digest"].as_str().map(str::to_owned),
            })
        })
        .collect())
}

fn list(github: &mut impl GitHub, path: &str, key: Option<&str>) -> Result<Vec<Value>, String> {
    let joiner = if path.contains('?') { '&' } else { '?' };
    let mut all = Vec::new();
    for page in 1.. {
        let found = github.get(&format!("{path}{joiner}per_page={PAGE}&page={page}"))?;
        let found = match key {
            Some(key) => found[key].clone(),
            None => found,
        };
        let Value::Array(items) = found else {
            return Err(format!("{path} did not give a list"));
        };
        let last = items.len() < PAGE;
        all.extend(items);
        if last {
            break;
        }
    }
    Ok(all)
}

fn built_sums(dist: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut sums = BTreeMap::new();
    let entries =
        std::fs::read_dir(dist).map_err(|error| format!("{}: {error}", dist.display()))?;
    for entry in entries {
        let path = entry.map_err(|error| error.to_string())?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("{} has no name", path.display()))?
            .to_owned();
        let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        sums.insert(name, sha256(&bytes));
    }
    if sums.is_empty() {
        return Err(format!("{} holds no files", dist.display()));
    }
    Ok(sums)
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// GitHub through the `gh` command line, which carries `GH_TOKEN`.
#[derive(Debug)]
pub struct Gh;

impl Gh {
    fn run(args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let mut command = Command::new("gh");
        command.arg("api").args(args);
        let output = match input {
            None => command.output(),
            Some(input) => {
                let mut child = command
                    .arg("--input")
                    .arg("-")
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .map_err(|error| format!("gh: {error}"))?;
                std::io::Write::write_all(
                    &mut child.stdin.take().ok_or("gh took no input")?,
                    input,
                )
                .map_err(|error| format!("gh: {error}"))?;
                child.wait_with_output()
            }
        }
        .map_err(|error| format!("gh: {error}"))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(format!(
                "gh api {}: {}{}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim(),
                String::from_utf8_lossy(&output.stdout).trim()
            ))
        }
    }

    fn json(bytes: &[u8]) -> Result<Value, String> {
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
        serde_json::from_slice(bytes).map_err(|error| format!("gh gave no JSON: {error}"))
    }
}

impl GitHub for Gh {
    fn get(&mut self, path: &str) -> Result<Value, String> {
        Self::json(&Self::run(&[path], None)?)
    }

    fn download(&mut self, path: &str) -> Result<Vec<u8>, String> {
        Self::run(&["-H", "Accept: application/octet-stream", path], None)
    }

    fn send(&mut self, method: &str, path: &str, body: &Value) -> Result<Value, String> {
        Self::json(&Self::run(
            &["-X", method, path],
            Some(body.to_string().as_bytes()),
        )?)
    }

    fn delete(&mut self, path: &str) -> Result<(), String> {
        Self::run(&["-X", "DELETE", path], None).map(drop)
    }

    fn upload(&mut self, url: &str, file: &Path) -> Result<Value, String> {
        let file = file
            .to_str()
            .ok_or_else(|| format!("{} is not UTF-8", file.display()))?;
        Self::json(&Self::run(
            &[
                "-X",
                "POST",
                "-H",
                "Content-Type: application/octet-stream",
                "--input",
                file,
                url,
            ],
            None,
        )?)
    }
}

fn variable(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("{name} is not set"))
}

fn tag_of_this_run() -> Result<String, String> {
    let tag = variable("TAG")?;
    let reference = variable("GITHUB_REF")?;
    if reference == format!("refs/tags/{tag}") && tag.starts_with('v') {
        Ok(tag)
    } else {
        Err(format!("this run is on {reference}, not on the tag {tag}"))
    }
}

/// `xtask publish`: publishes the files in `dist` with the notes in `notes.md` as the release of
/// `TAG`, which must be the tag this run is on.
pub fn run(workspace_root: &Path) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let notes_path = workspace_root.join("notes.md");
    let release = Release {
        repo: variable("GITHUB_REPOSITORY")?,
        tag: tag_of_this_run()?,
        commit: variable("GITHUB_SHA")?,
        notes: std::fs::read_to_string(&notes_path)
            .map_err(|error| format!("{}: {error}", notes_path.display()))?,
        dist: workspace_root.join("dist"),
    };
    match publish(&mut Gh, &release)? {
        Published::Now => println!("published {}", release.tag),
        Published::Already => println!(
            "release {} is already published with exactly the files built here",
            release.tag
        ),
    }
    Ok(Vec::new())
}

/// `xtask release-run <id>`: checks that run `<id>` may lend its files to this run's publish.
pub fn check_source(run_id: Option<String>) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let run_id = run_id.ok_or("usage: xtask release-run <run id>")?;
    check_run(
        &mut Gh,
        &variable("GITHUB_REPOSITORY")?,
        &run_id,
        &tag_of_this_run()?,
        &variable("GITHUB_SHA")?,
    )?;
    println!("run {run_id} built and checked this commit at this tag");
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "publish.test.rs"]
mod tests;
