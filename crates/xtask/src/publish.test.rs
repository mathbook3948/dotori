use std::collections::BTreeMap;

use super::*;

const REPO: &str = "owner/app";
const TAG: &str = "v1.2.3";
const COMMIT: &str = "c0ffee";
const UPLOADS: &str = "https://uploads.github.com/";

#[derive(Clone, Debug)]
struct FakeAsset {
    id: u64,
    name: String,
    bytes: Vec<u8>,
    digested: bool,
}

#[derive(Clone, Debug)]
struct FakeRelease {
    id: u64,
    tag: String,
    draft: bool,
    assets: Vec<FakeAsset>,
}

#[derive(Debug, Default)]
struct Fake {
    tags: BTreeMap<String, String>,
    annotated: BTreeMap<String, String>,
    releases: Vec<FakeRelease>,
    next_id: u64,
    uploads_left: Option<usize>,
    unlisted: Vec<u64>,
    runs: BTreeMap<String, Value>,
    jobs: BTreeMap<String, Vec<Value>>,
    writes: Vec<String>,
}

fn not_found(path: &str) -> String {
    format!("{path}: Not Found (HTTP 404)")
}

fn page<T: Clone>(items: &[T], query: &BTreeMap<&str, usize>) -> Vec<T> {
    let per_page = query.get("per_page").copied().unwrap_or(30);
    let page = query.get("page").copied().unwrap_or(1);
    items
        .iter()
        .skip((page - 1) * per_page)
        .take(per_page)
        .cloned()
        .collect()
}

impl Fake {
    fn new() -> Self {
        let mut fake = Self {
            next_id: 1,
            ..Self::default()
        };
        fake.tags.insert(TAG.to_owned(), COMMIT.to_owned());
        fake
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn release(&mut self, tag: &str, draft: bool, files: &[(&str, &[u8], bool)]) -> u64 {
        let id = self.id();
        let assets = files
            .iter()
            .map(|(name, bytes, digested)| FakeAsset {
                id: self.id(),
                name: (*name).to_owned(),
                bytes: bytes.to_vec(),
                digested: *digested,
            })
            .collect();
        self.releases.push(FakeRelease {
            id,
            tag: tag.to_owned(),
            draft,
            assets,
        });
        id
    }

    fn of_tag(&self) -> Vec<&FakeRelease> {
        self.releases.iter().filter(|r| r.tag == TAG).collect()
    }

    fn release_json(release: &FakeRelease) -> Value {
        json!({ "id": release.id, "tag_name": release.tag, "draft": release.draft })
    }

    fn asset_json(asset: &FakeAsset) -> Value {
        json!({
            "id": asset.id,
            "name": asset.name,
            "digest": asset.digested.then(|| format!("sha256:{}", sha256(&asset.bytes))),
        })
    }

    fn by_id(&mut self, id: &str) -> Option<&mut FakeRelease> {
        self.releases.iter_mut().find(|r| r.id.to_string() == id)
    }
}

fn split(path: &str) -> (Vec<&str>, BTreeMap<&str, usize>) {
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let query = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter_map(|(key, value)| Some((key, value.parse().ok()?)))
        .collect();
    let rest = path
        .strip_prefix(&format!("repos/{REPO}/"))
        .map_or_else(Vec::new, |rest| rest.split('/').collect());
    (rest, query)
}

impl GitHub for Fake {
    fn get(&mut self, path: &str) -> Result<Value, String> {
        let (parts, query) = split(path);
        match parts[..] {
            ["git", "ref", "tags", tag] => match (self.tags.get(tag), self.annotated.get(tag)) {
                (Some(commit), None) => {
                    Ok(json!({ "object": { "type": "commit", "sha": commit } }))
                }
                (Some(_), Some(object)) => {
                    Ok(json!({ "object": { "type": "tag", "sha": object } }))
                }
                _ => Err(not_found(path)),
            },
            ["git", "tags", object] => self
                .annotated
                .iter()
                .find(|(_, sha)| *sha == object)
                .and_then(|(tag, _)| self.tags.get(tag))
                .map(|commit| json!({ "object": { "type": "commit", "sha": commit } }))
                .ok_or_else(|| not_found(path)),
            ["releases"] => Ok(Value::Array(page(
                &self
                    .releases
                    .iter()
                    .filter(|r| !self.unlisted.contains(&r.id))
                    .map(Self::release_json)
                    .collect::<Vec<_>>(),
                &query,
            ))),
            ["releases", "tags", tag] => self
                .releases
                .iter()
                .find(|r| r.tag == tag && !r.draft)
                .map(Self::release_json)
                .ok_or_else(|| not_found(path)),
            ["releases", id] => self
                .by_id(id)
                .map(|r| Self::release_json(r))
                .ok_or_else(|| not_found(path)),
            ["releases", id, "assets"] => {
                let release = self.by_id(id).ok_or_else(|| not_found(path))?;
                let assets: Vec<_> = release.assets.iter().map(Self::asset_json).collect();
                Ok(Value::Array(page(&assets, &query)))
            }
            ["actions", "runs", run] => self.runs.get(run).cloned().ok_or_else(|| not_found(path)),
            ["actions", "runs", run, "jobs"] => {
                let jobs = self.jobs.get(run).ok_or_else(|| not_found(path))?;
                Ok(json!({ "total_count": jobs.len(), "jobs": page(jobs, &query) }))
            }
            _ => Err(not_found(path)),
        }
    }

    fn download(&mut self, path: &str) -> Result<Vec<u8>, String> {
        let (parts, _) = split(path);
        let ["releases", "assets", id] = parts[..] else {
            return Err(not_found(path));
        };
        self.releases
            .iter()
            .flat_map(|r| &r.assets)
            .find(|a| a.id.to_string() == id)
            .map(|a| a.bytes.clone())
            .ok_or_else(|| not_found(path))
    }

    fn send(&mut self, method: &str, path: &str, body: &Value) -> Result<Value, String> {
        self.writes.push(format!("{method} {path}"));
        let (parts, _) = split(path);
        match (method, &parts[..]) {
            ("POST", ["releases"]) => {
                let tag = body["tag_name"].as_str().unwrap_or_default().to_owned();
                let draft = body["draft"].as_bool().unwrap_or(false);
                let id = self.release(&tag, draft, &[]);
                self.unlisted.push(id);
                Ok(json!({ "id": id }))
            }
            ("PATCH", ["releases", id]) => {
                let tags = self.tags.clone();
                let release = self.by_id(id).ok_or_else(|| not_found(path))?;
                if body["draft"] == Value::Bool(false) {
                    if !tags.contains_key(&release.tag) {
                        return Err(format!("{path}: Validation Failed (HTTP 422)"));
                    }
                    release.draft = false;
                }
                Ok(Self::release_json(release))
            }
            _ => Err(not_found(path)),
        }
    }

    fn delete(&mut self, path: &str) -> Result<(), String> {
        self.writes.push(format!("DELETE {path}"));
        let (parts, _) = split(path);
        let ["releases", "assets", id] = parts[..] else {
            return Err(not_found(path));
        };
        let release = self
            .releases
            .iter_mut()
            .find(|r| r.assets.iter().any(|a| a.id.to_string() == id))
            .ok_or_else(|| not_found(path))?;
        release.assets.retain(|a| a.id.to_string() != id);
        Ok(())
    }

    fn upload(&mut self, url: &str, file: &Path) -> Result<Value, String> {
        self.writes.push(format!("UPLOAD {url}"));
        if let Some(left) = self.uploads_left.as_mut() {
            if *left == 0 {
                return Err(format!("{url}: the run stopped"));
            }
            *left -= 1;
        }
        let path = url.strip_prefix(UPLOADS).ok_or_else(|| not_found(url))?;
        let (parts, _) = split(path);
        let ["releases", id, "assets"] = parts[..] else {
            return Err(not_found(url));
        };
        let name = url
            .split_once("?name=")
            .map(|(_, name)| name.replace("%2B", "+").replace("%20", " "))
            .ok_or_else(|| format!("{url}: Bad Request (HTTP 400)"))?;
        let bytes = std::fs::read(file).map_err(|error| error.to_string())?;
        let asset_id = self.id();
        let release = self.by_id(id).ok_or_else(|| not_found(url))?;
        if release.assets.iter().any(|a| a.name == name) {
            return Err(format!(
                "{url}: Validation Failed: already_exists (HTTP 422)"
            ));
        }
        release.assets.push(FakeAsset {
            id: asset_id,
            name,
            bytes,
            digested: true,
        });
        Ok(json!({ "id": asset_id }))
    }
}

const FILES: [(&str, &[u8]); 3] = [
    ("SHA256SUMS", b"sums"),
    ("SHA256SUMS.sig", b"signature"),
    ("dotori-v1.2.3-linux-amd64.deb", b"package"),
];

fn built() -> (tempfile::TempDir, Release) {
    let dir = tempfile::tempdir().expect("a temporary folder");
    for (name, bytes) in FILES {
        std::fs::write(dir.path().join(name), bytes).expect("a built file");
    }
    let release = Release {
        repo: REPO.to_owned(),
        tag: TAG.to_owned(),
        commit: COMMIT.to_owned(),
        notes: "notes".to_owned(),
        dist: dir.path().to_owned(),
    };
    (dir, release)
}

fn holds_exactly_the_built_files(fake: &Fake) {
    let releases = fake.of_tag();
    assert_eq!(releases.len(), 1, "{releases:?}");
    assert!(!releases[0].draft);
    let mut held: Vec<_> = releases[0]
        .assets
        .iter()
        .map(|a| (a.name.as_str(), a.bytes.as_slice()))
        .collect();
    held.sort_unstable();
    assert_eq!(held, FILES.to_vec());
}

#[test]
fn a_new_release_is_made_as_a_draft_filled_and_then_published() {
    let (_dir, release) = built();
    let mut fake = Fake::new();

    assert_eq!(publish(&mut fake, &release), Ok(Published::Now));

    holds_exactly_the_built_files(&fake);
    assert!(
        fake.writes.last().is_some_and(|w| w.starts_with("PATCH")),
        "{:?}",
        fake.writes
    );
}

#[test]
fn a_draft_is_never_looked_up_by_its_tag_because_github_hides_it_there() {
    let mut fake = Fake::new();
    fake.release(TAG, true, &[]);

    assert!(
        fake.get(&format!("repos/{REPO}/releases/tags/{TAG}"))
            .is_err()
    );

    let (_dir, release) = built();
    assert_eq!(publish(&mut fake, &release), Ok(Published::Now));
    holds_exactly_the_built_files(&fake);
}

#[test]
fn a_run_stopped_midway_leaves_a_draft_that_the_next_run_finishes() {
    let (_dir, release) = built();
    let mut fake = Fake::new();
    fake.uploads_left = Some(1);

    assert!(publish(&mut fake, &release).is_err());
    assert!(fake.of_tag()[0].draft);

    fake.uploads_left = None;
    fake.unlisted.clear();
    assert_eq!(publish(&mut fake, &release), Ok(Published::Now));
    holds_exactly_the_built_files(&fake);
}

#[test]
fn a_draft_with_other_and_stray_files_ends_up_with_only_the_built_ones() {
    let mut fake = Fake::new();
    fake.release(
        TAG,
        true,
        &[
            ("SHA256SUMS", b"old sums", true),
            ("dotori-v1.2.3-linux-amd64.deb", b"old package", false),
        ],
    );
    let (_dir, release) = built();

    assert_eq!(publish(&mut fake, &release), Ok(Published::Now));

    holds_exactly_the_built_files(&fake);
}

#[test]
fn a_draft_with_a_file_that_was_not_built_is_not_published() {
    let mut fake = Fake::new();
    fake.release(TAG, true, &[("stray.txt", b"stray", true)]);
    let (_dir, release) = built();

    let refused = publish(&mut fake, &release).expect_err("a stray file refuses");

    assert!(refused.contains("stray.txt"), "{refused}");
    assert!(fake.of_tag()[0].draft);
}

#[test]
fn a_release_already_published_with_the_built_files_is_left_alone() {
    let mut fake = Fake::new();
    let files: Vec<_> = FILES.iter().map(|(n, b)| (*n, *b, false)).collect();
    fake.release(TAG, false, &files);
    let (_dir, release) = built();

    assert_eq!(publish(&mut fake, &release), Ok(Published::Already));

    assert!(fake.writes.is_empty(), "{:?}", fake.writes);
}

#[test]
fn a_release_published_with_other_files_is_never_changed() {
    let mut fake = Fake::new();
    fake.release(TAG, false, &[("SHA256SUMS", b"other", true)]);
    let (_dir, release) = built();

    assert!(publish(&mut fake, &release).is_err());

    assert!(fake.writes.is_empty(), "{:?}", fake.writes);
}

#[test]
fn a_tag_on_another_commit_stops_before_anything_is_written() {
    let mut fake = Fake::new();
    fake.tags.insert(TAG.to_owned(), "another".to_owned());
    let (_dir, release) = built();

    assert!(publish(&mut fake, &release).is_err());

    assert!(fake.writes.is_empty(), "{:?}", fake.writes);
}

#[test]
fn two_releases_of_one_tag_stop_the_publish() {
    let mut fake = Fake::new();
    fake.release(TAG, true, &[]);
    fake.release(TAG, true, &[]);
    let (_dir, release) = built();

    assert!(publish(&mut fake, &release).is_err());

    assert!(fake.writes.is_empty(), "{:?}", fake.writes);
}

#[test]
fn the_release_is_found_past_the_first_page_of_releases() {
    let mut fake = Fake::new();
    for n in 0..PAGE + 20 {
        fake.release(&format!("v0.0.{n}"), false, &[]);
    }
    fake.release(TAG, true, &[]);
    let (_dir, release) = built();

    assert_eq!(publish(&mut fake, &release), Ok(Published::Now));

    holds_exactly_the_built_files(&fake);
}

fn job(name: &str, conclusion: &str) -> Value {
    json!({ "name": name, "conclusion": conclusion })
}

fn release_run(fake: &mut Fake, run: &str, jobs: Vec<Value>) {
    fake.runs.insert(
        run.to_owned(),
        json!({ "path": RELEASE_WORKFLOW, "head_branch": TAG, "head_sha": COMMIT }),
    );
    fake.jobs.insert(run.to_owned(), jobs);
}

fn passed_jobs() -> Vec<Value> {
    vec![
        job("tag", "success"),
        job("advisories", "success"),
        job("check (ubuntu-latest)", "success"),
        job("check (macos-latest)", "success"),
        job("build (ubuntu-22.04)", "success"),
        job("checksums", "success"),
        job("publish / publish", "failure"),
    ]
}

#[test]
fn a_release_run_whose_checks_passed_lends_its_files_even_if_its_publish_failed() {
    let mut fake = Fake::new();
    release_run(&mut fake, "7", passed_jobs());

    assert_eq!(check_run(&mut fake, REPO, "7", TAG, COMMIT), Ok(()));
}

#[test]
fn a_run_with_a_failed_check_lends_nothing() {
    let mut fake = Fake::new();
    let mut jobs = passed_jobs();
    jobs[3] = job("check (macos-latest)", "failure");
    release_run(&mut fake, "7", jobs);

    assert!(check_run(&mut fake, REPO, "7", TAG, COMMIT).is_err());
}

#[test]
fn a_run_missing_a_required_job_lends_nothing() {
    let mut fake = Fake::new();
    let jobs = passed_jobs()
        .into_iter()
        .filter(|job| job["name"] != "advisories")
        .collect();
    release_run(&mut fake, "7", jobs);

    assert!(check_run(&mut fake, REPO, "7", TAG, COMMIT).is_err());
}

#[test]
fn a_run_of_another_commit_tag_or_workflow_lends_nothing() {
    let mut fake = Fake::new();
    release_run(&mut fake, "7", passed_jobs());

    assert!(check_run(&mut fake, REPO, "7", TAG, "another").is_err());
    assert!(check_run(&mut fake, REPO, "7", "v9.9.9", COMMIT).is_err());

    fake.runs.insert(
        "8".to_owned(),
        json!({ "path": ".github/workflows/check.yml", "head_branch": TAG, "head_sha": COMMIT }),
    );
    fake.jobs.insert("8".to_owned(), passed_jobs());
    assert!(check_run(&mut fake, REPO, "8", TAG, COMMIT).is_err());
}

#[test]
fn an_annotated_tag_is_followed_to_its_commit() {
    let mut fake = Fake::new();
    fake.annotated.insert(TAG.to_owned(), "a7a7".to_owned());
    let (_dir, release) = built();

    assert_eq!(publish(&mut fake, &release), Ok(Published::Now));

    holds_exactly_the_built_files(&fake);
}

#[test]
fn a_file_name_is_encoded_in_the_upload_address() {
    assert_eq!(query_value("dotori v1+2.deb"), "dotori%20v1%2B2.deb");
}

#[test]
fn a_new_draft_is_filled_by_its_id_before_the_release_list_shows_it() {
    let (_dir, release) = built();
    let mut fake = Fake::new();

    assert_eq!(publish(&mut fake, &release), Ok(Published::Now));

    fake.unlisted.clear();
    holds_exactly_the_built_files(&fake);
}
