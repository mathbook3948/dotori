use std::path::Path;

use serde_json::Value;
use serde_json::json;

use super::*;

const REPO: &str = "owner/app";

#[derive(Clone, Debug)]
struct Saved {
    id: u64,
    reference: &'static str,
    name: String,
    version: &'static str,
    created_at: String,
}

#[derive(Debug, Default)]
struct Fake {
    saved: Vec<Saved>,
    refuse_deletes: bool,
    asked: Vec<String>,
}

impl Fake {
    fn save(
        &mut self,
        reference: &'static str,
        name: &str,
        version: &'static str,
        minute: u32,
    ) -> u64 {
        let id = self.saved.len() as u64 + 1;
        self.saved.push(Saved {
            id,
            reference,
            name: name.to_owned(),
            version,
            created_at: format!("2026-01-01T00:{minute:02}:00.000Z"),
        });
        id
    }

    fn on_main(&mut self, name: &str, version: &'static str, minute: u32) -> u64 {
        self.save(SAVING_REF, name, version, minute)
    }

    fn names(&self) -> Vec<&str> {
        self.saved.iter().map(|saved| saved.name.as_str()).collect()
    }
}

impl GitHub for Fake {
    fn get(&mut self, path: &str) -> Result<Value, String> {
        self.asked.push(path.to_owned());
        let (path, query) = path
            .split_once('?')
            .ok_or("the list was asked without a query")?;
        assert_eq!(path, format!("repos/{REPO}/actions/caches"));
        let asked = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value)
        };
        let reference = asked("ref");
        let per_page: usize = asked("per_page").map_or(30, |n| n.parse().unwrap());
        let page: usize = asked("page").map_or(1, |n| n.parse().unwrap());
        let listed: Vec<Value> = self
            .saved
            .iter()
            .filter(|saved| reference.is_none_or(|reference| saved.reference == reference))
            .skip((page - 1) * per_page)
            .take(per_page)
            .map(|saved| {
                json!({
                    "id": saved.id,
                    "ref": saved.reference,
                    "key": saved.name,
                    "version": saved.version,
                    "created_at": saved.created_at,
                    "last_accessed_at": saved.created_at,
                    "size_in_bytes": saved.id * 1_000_000,
                })
            })
            .collect();
        Ok(json!({ "total_count": self.saved.len(), "actions_caches": listed }))
    }

    fn download(&mut self, path: &str) -> Result<Vec<u8>, String> {
        Err(format!("unexpected download of {path}"))
    }

    fn send(&mut self, method: &str, path: &str, _: &Value) -> Result<Value, String> {
        Err(format!("unexpected {method} {path}"))
    }

    fn delete(&mut self, path: &str) -> Result<(), String> {
        if self.refuse_deletes {
            return Err(format!(
                "{path}: Resource not accessible by integration (HTTP 403)"
            ));
        }
        let id = path
            .strip_prefix(&format!("repos/{REPO}/actions/caches/"))
            .ok_or_else(|| format!("unexpected delete of {path}"))?;
        let before = self.saved.len();
        self.saved.retain(|saved| saved.id.to_string() != id);
        if self.saved.len() == before {
            return Err(format!("{path}: Not Found (HTTP 404)"));
        }
        Ok(())
    }

    fn upload(&mut self, url: &str, _: &Path) -> Result<Value, String> {
        Err(format!("unexpected upload to {url}"))
    }
}

#[test]
fn an_older_entry_of_the_same_inputs_family_is_deleted_and_the_newest_stays() {
    let mut github = Fake::default();
    github.on_main("v0-rust-check-Linux-x64-679e3130-aaaaaaaa", "linux", 1);
    github.on_main("v0-rust-check-Linux-x64-679e3130-bbbbbbbb", "linux", 2);
    github.on_main("v0-rust-check-Linux-x64-679e3130-cccccccc", "linux", 3);

    let deleted = prune(&mut github, REPO).unwrap();

    assert_eq!(
        deleted,
        [
            "v0-rust-check-Linux-x64-679e3130-aaaaaaaa",
            "v0-rust-check-Linux-x64-679e3130-bbbbbbbb"
        ]
    );
    assert_eq!(
        github.names(),
        ["v0-rust-check-Linux-x64-679e3130-cccccccc"]
    );
}

#[test]
fn a_gradle_home_saved_for_an_older_commit_is_deleted() {
    let mut github = Fake::default();
    github.on_main("gradle-home-v2|Linux-X64|android[1234]-aaaa", "linux", 1);
    github.on_main("gradle-home-v2|Linux-X64|android[1234]-bbbb", "linux", 2);
    github.on_main(
        "gradle-home-v2|Windows-X64|android[1234]-aaaa",
        "windows",
        1,
    );

    assert_eq!(
        prune(&mut github, REPO).unwrap(),
        ["gradle-home-v2|Linux-X64|android[1234]-aaaa"]
    );
}

#[test]
fn the_newest_is_the_one_saved_last_whatever_order_the_list_comes_in() {
    let mut github = Fake::default();
    github.on_main("ccache-android-Linux-bbbb", "linux", 9);
    github.on_main("ccache-android-Linux-aaaa", "linux", 4);

    prune(&mut github, REPO).unwrap();

    assert_eq!(github.names(), ["ccache-android-Linux-bbbb"]);
}

#[test]
fn an_older_bun_cache_is_deleted_when_a_newer_lockfile_replaces_it() {
    let mut github = Fake::default();
    github.on_main("bun-macOS-aaaa", "mac", 1);
    github.on_main("bun-macOS-bbbb", "mac", 2);

    assert_eq!(prune(&mut github, REPO).unwrap(), ["bun-macOS-aaaa"]);
    assert_eq!(github.names(), ["bun-macOS-bbbb"]);
}

#[test]
fn entries_of_another_job_system_or_toolchain_are_other_families() {
    let mut github = Fake::default();
    github.on_main("v0-rust-check-Linux-x64-679e3130-aaaaaaaa", "linux", 1);
    github.on_main("v0-rust-check-Darwin-arm64-137bd210-aaaaaaaa", "mac", 2);
    github.on_main("v0-rust-check-Linux-x64-99999999-aaaaaaaa", "linux", 3);
    github.on_main(
        "v0-rust-native-native-Linux-x64-679e3130-aaaaaaaa",
        "linux",
        4,
    );
    github.on_main("cocoapods-aaaa", "mac", 5);

    assert_eq!(prune(&mut github, REPO).unwrap(), Vec::<String>::new());
    assert_eq!(github.saved.len(), 5);
}

#[test]
fn entries_that_share_a_family_but_not_what_they_hold_do_not_replace_each_other() {
    let mut github = Fake::default();
    github.on_main("ccache-android-aaaa", "linux paths", 1);
    github.on_main("ccache-android-bbbb", "windows paths", 2);

    assert_eq!(prune(&mut github, REPO).unwrap(), Vec::<String>::new());
}

#[test]
fn a_key_no_newer_entry_can_stand_in_for_is_never_deleted() {
    let mut github = Fake::default();
    github.on_main(
        "mise-v1-linux-x64-ubuntu26-2026.12.10-p693-aaaa",
        "linux",
        1,
    );
    github.on_main(
        "mise-v1-linux-x64-ubuntu26-2026.12.10-p693-bbbb",
        "linux",
        2,
    );
    github.on_main("gradle-dependencies-v2-aaaa", "linux", 3);
    github.on_main("gradle-dependencies-v2-bbbb", "linux", 4);

    assert_eq!(prune(&mut github, REPO).unwrap(), Vec::<String>::new());
    assert_eq!(github.saved.len(), 4);
}

#[test]
fn an_entry_saved_for_a_pull_request_or_a_tag_is_left_to_its_own_runs() {
    let mut github = Fake::default();
    github.save(
        "refs/pull/7/merge",
        "v0-rust-check-Linux-x64-679e3130-aaaaaaaa",
        "linux",
        1,
    );
    github.save(
        "refs/tags/v1.0.0",
        "v0-rust-check-Linux-x64-679e3130-bbbbbbbb",
        "linux",
        2,
    );
    github.on_main("v0-rust-check-Linux-x64-679e3130-cccccccc", "linux", 3);

    assert_eq!(prune(&mut github, REPO).unwrap(), Vec::<String>::new());
    assert_eq!(github.saved.len(), 3);
}

#[test]
fn every_page_of_the_list_is_read() {
    let mut github = Fake::default();
    for minute in 0..3 {
        for state in 0..50 {
            github.on_main(
                &format!("v0-rust-job{state}-Linux-x64-679e3130-{minute}"),
                "linux",
                minute,
            );
        }
    }

    let deleted = prune(&mut github, REPO).unwrap();

    assert_eq!(deleted.len(), 100);
    assert_eq!(github.saved.len(), 50);
    assert!(github.names().iter().all(|name| name.ends_with("-2")));
}

#[test]
fn a_second_run_finds_nothing_left_to_delete() {
    let mut github = Fake::default();
    github.on_main("cocoapods-aaaa", "mac", 1);
    github.on_main("cocoapods-bbbb", "mac", 2);

    assert_eq!(prune(&mut github, REPO).unwrap(), ["cocoapods-aaaa"]);
    assert_eq!(prune(&mut github, REPO).unwrap(), Vec::<String>::new());
}

#[test]
fn a_refused_delete_fails_the_step() {
    let mut github = Fake {
        refuse_deletes: true,
        ..Fake::default()
    };
    github.on_main("cocoapods-aaaa", "mac", 1);
    github.on_main("cocoapods-bbbb", "mac", 2);

    let error = prune(&mut github, REPO).unwrap_err();

    assert!(error.contains("HTTP 403"), "{error}");
}

#[test]
fn a_list_in_a_shape_this_step_does_not_know_fails_rather_than_deleting_nothing() {
    struct Odd;
    impl GitHub for Odd {
        fn get(&mut self, _: &str) -> Result<Value, String> {
            Ok(json!({ "message": "moved" }))
        }
        fn download(&mut self, path: &str) -> Result<Vec<u8>, String> {
            Err(path.to_owned())
        }
        fn send(&mut self, _: &str, path: &str, _: &Value) -> Result<Value, String> {
            Err(path.to_owned())
        }
        fn delete(&mut self, path: &str) -> Result<(), String> {
            Err(path.to_owned())
        }
        fn upload(&mut self, url: &str, _: &Path) -> Result<Value, String> {
            Err(url.to_owned())
        }
    }

    let error = prune(&mut Odd, REPO).unwrap_err();

    assert!(error.contains("no entries"), "{error}");
}

#[test]
fn what_is_held_is_summed_by_saving_place_and_family_with_the_largest_first() {
    let mut github = Fake::default();
    github.on_main("v0-rust-check-Linux-x64-679e3130-aaaaaaaa", "linux", 1);
    github.on_main("v0-rust-check-Linux-x64-679e3130-bbbbbbbb", "linux", 2);
    github.save("refs/pull/7/merge", "mise-v1-linux", "tools", 3);
    github.on_main("mise-v1-linux", "tools", 4);

    let held = held(&mut github, REPO).unwrap();

    assert_eq!(
        held,
        [
            Held {
                saved_by: SAVING_REF.to_owned(),
                family: "mise-v1-linux".to_owned(),
                entries: 1,
                bytes: 4_000_000,
                read_at: "2026-01-01T00:04:00.000Z".to_owned(),
            },
            Held {
                saved_by: "refs/pull/7/merge".to_owned(),
                family: "mise-v1-linux".to_owned(),
                entries: 1,
                bytes: 3_000_000,
                read_at: "2026-01-01T00:03:00.000Z".to_owned(),
            },
            Held {
                saved_by: SAVING_REF.to_owned(),
                family: "v0-rust-check-Linux-x64-679e3130".to_owned(),
                entries: 2,
                bytes: 3_000_000,
                read_at: "2026-01-01T00:02:00.000Z".to_owned(),
            },
        ]
    );
}

#[test]
fn pruning_lists_only_what_main_saved() {
    let mut github = Fake::default();
    github.on_main("v0-rust-check-Linux-x64-679e3130-aaaaaaaa", "linux", 1);
    github.on_main("v0-rust-check-Linux-x64-679e3130-bbbbbbbb", "linux", 2);

    prune(&mut github, REPO).unwrap();

    assert!(!github.asked.is_empty());
    for asked in &github.asked {
        assert!(asked.contains("ref=refs/heads/main"), "{asked}");
    }
}

#[test]
fn an_older_playwright_cache_is_deleted_when_a_newer_lockfile_replaces_it() {
    let mut github = Fake::default();
    github.on_main("playwright-Linux-11111111", "playwright", 1);
    github.on_main("playwright-Linux-22222222", "playwright", 2);

    let deleted = prune(&mut github, REPO).unwrap();

    assert_eq!(deleted, ["playwright-Linux-11111111"]);
    assert_eq!(github.names(), ["playwright-Linux-22222222"]);
}

#[test]
fn a_stale_gradle_build_cache_is_pruned_to_the_newest_per_version() {
    let mut github = Fake::default();
    github.on_main("gradle-build-cache-v2-aaaa", "linux", 1);
    github.on_main("gradle-build-cache-v2-bbbb", "linux", 2);
    github.on_main("gradle-build-cache-v2-cccc", "windows", 1);
    github.on_main("gradle-build-cache-v2-dddd", "windows", 3);

    let deleted = prune(&mut github, REPO).unwrap();

    assert_eq!(
        deleted,
        ["gradle-build-cache-v2-aaaa", "gradle-build-cache-v2-cccc"]
    );
    assert_eq!(
        github.names(),
        ["gradle-build-cache-v2-bbbb", "gradle-build-cache-v2-dddd"]
    );
}

#[test]
fn pressure_warning_is_absent_below_threshold_and_present_at_or_above_threshold() {
    let held_entry = |family: &str, bytes: u64| Held {
        saved_by: SAVING_REF.to_owned(),
        family: family.to_owned(),
        entries: 1,
        bytes,
        read_at: "2026-01-01T00:00:00.000Z".to_owned(),
    };

    assert_eq!(pressure_warning(&[]), None);
    assert_eq!(
        pressure_warning(&[
            held_entry("v0-rust-check", 5_000_000_000),
            held_entry("gradle-home", WARN_HELD_BYTES - 5_000_000_001),
        ]),
        None
    );

    let at_threshold = pressure_warning(&[
        held_entry("v0-rust-check", 5_000_000_000),
        held_entry("gradle-home", WARN_HELD_BYTES - 5_000_000_000),
    ])
    .expect("warning expected at threshold");
    assert!(at_threshold.contains("8500 MB"), "{at_threshold}");

    let above_threshold = pressure_warning(&[held_entry("v0-rust-check", 9_200_000_000)])
        .expect("warning expected above threshold");
    assert!(above_threshold.contains("9200 MB"), "{above_threshold}");
}
