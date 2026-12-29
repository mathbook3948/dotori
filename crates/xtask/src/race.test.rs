use std::collections::BTreeMap;
use std::path::Path;

use super::*;

const REPO: &str = "owner/app";
const NO_RUNNER: &str =
    "The job was not acquired by Runner of type hosted even after multiple attempts";

#[derive(Debug, Default)]
struct Fake {
    looks: BTreeMap<u64, Vec<&'static str>>,
    look: usize,
    started: Vec<String>,
    cancelled: Vec<u64>,
    silent: usize,
    refused: usize,
    uncancellable: usize,
}

impl Fake {
    fn new(looks: &[(u64, &[&'static str])]) -> Self {
        Self {
            looks: looks
                .iter()
                .map(|(run, seen)| (*run, seen.to_vec()))
                .collect(),
            ..Self::default()
        }
    }

    fn shown(&self, run: u64) -> &'static str {
        let seen = &self.looks[&run];
        seen[self.look.saturating_sub(1).min(seen.len() - 1)]
    }
}

impl GitHub for Fake {
    fn get(&mut self, path: &str) -> Result<Value, String> {
        if path.ends_with("/runs?event=workflow_dispatch&per_page=100") {
            if self.silent > 0 {
                self.silent -= 1;
                return Err("no answer".into());
            }
            self.look += 1;
            let listed: Vec<Value> = (1..=self.started.len() as u64)
                .map(|run| {
                    let (status, conclusion) = match self.shown(run) {
                        "waits" => ("queued", Value::Null),
                        "unmanned" | "works" => ("in_progress", Value::Null),
                        "skipped" => ("completed", json!("success")),
                        "starves" | "dropped" => ("completed", json!("cancelled")),
                        "starves as failed" | "unexplained" | "fails unnamed" | "unwritten" => ("completed", json!("failure")),
                        ended => ("completed", json!(ended)),
                    };
                    json!({"id": run, "status": status, "conclusion": conclusion, "display_title": if run == 4 { "build on x for 5-1" } else { "check on x for 5-1" }})
                })
                .collect();
            return Ok(json!({"workflow_runs": listed}));
        }
        let run = path
            .trim_end_matches("/jobs")
            .trim_end_matches("/annotations")
            .rsplit('/')
            .next()
            .and_then(|id| id.parse().ok())
            .ok_or_else(|| format!("unexpected request: {path}"))?;
        if path.ends_with(&format!("/runs/{run}")) {
            let status = match self.shown(run) {
                "waits" => "queued",
                "unmanned" | "works" => "in_progress",
                _ => "completed",
            };
            return Ok(json!({"status": status}));
        }
        if path.ends_with("/jobs") {
            let (conclusion, runner) = match self.shown(run) {
                "works" | "unwritten" => (Value::Null, 7),
                "fails unnamed" => (json!("failure"), 0),
                "unmanned" => (Value::Null, 0),
                "skipped" => (json!("skipped"), 0),
                "starves" | "starves as failed" | "dropped" | "unexplained" => {
                    (json!("cancelled"), 0)
                }
                ended => (json!(ended), 7),
            };
            let steps = if self.shown(run) == "fails unnamed" {
                json!([{"name": "Set up job"}])
            } else {
                json!([])
            };
            return Ok(
                json!({"jobs": [{"id": run, "conclusion": conclusion, "runner_id": runner, "steps": steps}]}),
            );
        }
        Ok(if self.shown(run).starts_with("starves") {
            json!([{"message": NO_RUNNER}])
        } else if self.shown(run) == "unexplained" {
            json!([])
        } else {
            json!([{"message": "The run was canceled by @someone."}])
        })
    }

    fn download(&mut self, path: &str) -> Result<Vec<u8>, String> {
        Err(format!("unexpected download: {path}"))
    }

    fn send(&mut self, _: &str, path: &str, body: &Value) -> Result<Value, String> {
        if path.ends_with("/dispatches") {
            if self.refused > 0 {
                self.refused -= 1;
                return Err("not now".into());
            }
            self.started
                .push(body["inputs"]["label"].as_str().unwrap_or_default().into());
            return Ok(json!({"workflow_run_id": self.started.len()}));
        }
        if self.uncancellable > 0 {
            self.uncancellable -= 1;
            return Err("Cannot cancel a workflow run that has not been queued yet.".into());
        }
        let run = path
            .trim_end_matches("/cancel")
            .rsplit('/')
            .next()
            .and_then(|id| id.parse().ok())
            .ok_or_else(|| format!("unexpected request: {path}"))?;
        self.cancelled.push(run);
        Ok(Value::Null)
    }

    fn delete(&mut self, path: &str) -> Result<(), String> {
        Err(format!("unexpected delete: {path}"))
    }

    fn upload(&mut self, url: &str, _: &Path) -> Result<Value, String> {
        Err(format!("unexpected upload: {url}"))
    }
}

fn ran(github: &mut Fake) -> Result<Finish, String> {
    let asked = Race {
        repo: REPO.into(),
        branch: "fix/a".into(),
        labels: vec!["one".into(), "two".into()],
        asked_by: "5-1".into(),
        inputs: json!({"work": "check"}),
    };
    race(github, &asked, |_| {})
}

fn finished(label: &str, run: u64, passed: bool) -> Result<Finish, String> {
    Ok(Finish {
        label: label.into(),
        run,
        passed,
    })
}

#[test]
fn the_first_run_to_start_is_kept_and_the_others_are_cancelled() {
    let mut github = Fake::new(&[
        (1, &["waits", "waits", "dropped"]),
        (2, &["waits", "works", "works", "success"]),
    ]);

    assert_eq!(ran(&mut github), finished("two", 2, true));
    assert_eq!(github.cancelled, [1]);
}

#[test]
fn the_kept_runs_failure_is_the_answer() {
    let mut github = Fake::new(&[(1, &["works", "failure"]), (2, &["waits"])]);

    assert_eq!(ran(&mut github), finished("one", 1, false));
}

#[test]
fn a_run_that_ended_between_two_looks_still_answers() {
    let mut github = Fake::new(&[(1, &["waits"]), (2, &["waits", "failure"])]);

    assert_eq!(ran(&mut github), finished("two", 2, false));
    assert_eq!(github.cancelled, [1]);
}

#[test]
fn a_label_github_found_no_runner_for_is_asked_again() {
    let mut github = Fake::new(&[
        (1, &["starves"]),
        (2, &["waits"]),
        (3, &["waits", "waits", "works", "success"]),
    ]);

    assert_eq!(ran(&mut github), finished("one", 3, true));
    assert_eq!(github.started, ["one", "two", "one"]);
    assert_eq!(github.cancelled, [2]);
}

#[test]
fn a_run_that_failed_only_for_want_of_a_runner_is_asked_again() {
    let mut github = Fake::new(&[
        (1, &["starves as failed"]),
        (2, &["waits"]),
        (3, &["waits", "waits", "works", "success"]),
    ]);

    assert_eq!(ran(&mut github), finished("one", 3, true));
    assert_eq!(github.started, ["one", "two", "one"]);
}

#[test]
fn a_run_that_ended_before_github_wrote_down_why_does_not_end_the_race() {
    let mut github = Fake::new(&[
        (1, &["waits", "works", "success"]),
        (2, &["unexplained", "starves as failed"]),
        (3, &["waits"]),
    ]);

    assert_eq!(ran(&mut github), finished("one", 1, true));
    assert_eq!(github.cancelled, [2]);
}

#[test]
fn a_run_github_never_explains_is_asked_for_again_while_the_others_wait() {
    let mut github = Fake::new(&[
        (1, &["unexplained"]),
        (2, &["waits"]),
        (
            3,
            &[
                "waits", "waits", "waits", "waits", "waits", "works", "success",
            ],
        ),
    ]);

    assert_eq!(ran(&mut github), finished("one", 3, true));
    assert_eq!(github.started, ["one", "two", "one"]);
    assert_eq!(github.cancelled, [2]);
}

#[test]
fn a_run_whose_steps_began_is_judged_by_them_though_no_runner_is_named() {
    let mut failed = Fake::new(&[(1, &["fails unnamed"]), (2, &["waits"])]);

    assert_eq!(ran(&mut failed), finished("one", 1, false));
}

#[test]
fn a_run_whose_job_is_still_being_written_down_is_looked_at_again() {
    let mut github = Fake::new(&[(1, &["works", "unwritten", "failure"]), (2, &["waits"])]);

    assert_eq!(ran(&mut github), finished("one", 1, false));
}

#[test]
fn nothing_passes_when_a_person_cancels_a_run() {
    let mut waiting = Fake::new(&[(1, &["waits", "dropped"]), (2, &["waits"])]);
    let mut working = Fake::new(&[(1, &["works", "dropped"]), (2, &["waits"])]);

    assert!(ran(&mut waiting).is_err());
    assert!(ran(&mut working).is_err());
}

#[test]
fn a_silent_github_is_asked_again_but_not_forever() {
    let mut briefly = Fake::new(&[(1, &["success"]), (2, &["waits"])]);
    briefly.silent = 3;
    let mut always = Fake::new(&[(1, &["success"]), (2, &["waits"])]);
    always.silent = usize::MAX;

    assert_eq!(ran(&mut briefly), finished("one", 1, true));
    assert_eq!(ran(&mut always), Err("no answer".into()));
}

#[test]
fn a_run_in_progress_without_a_runner_is_not_kept() {
    let mut github = Fake::new(&[
        (1, &["unmanned", "unmanned", "dropped"]),
        (2, &["waits", "works", "success"]),
    ]);

    assert_eq!(ran(&mut github), finished("two", 2, true));
    assert_eq!(github.cancelled, [1]);
}

#[test]
fn a_run_that_skipped_its_work_does_not_pass() {
    let mut github = Fake::new(&[(1, &["skipped"]), (2, &["waits"])]);

    assert_eq!(ran(&mut github), finished("one", 1, false));
}

#[test]
fn a_refused_start_is_tried_again_but_not_forever() {
    let mut briefly = Fake::new(&[(1, &["success"]), (2, &["waits"])]);
    briefly.refused = 2;
    let mut always = Fake::new(&[]);
    always.refused = usize::MAX;

    assert_eq!(ran(&mut briefly), finished("one", 1, true));
    assert!(ran(&mut always).is_err_and(|error| error.contains("needs main merged into it")));
}

#[test]
fn a_race_no_runner_joins_ends() {
    let mut github = Fake::new(&[(1, &["waits"]), (2, &["waits"])]);

    assert_eq!(
        ran(&mut github),
        Err(format!("{NO_RUNNER_CAME} in 4 hours"))
    );
}

#[test]
fn stopping_cancels_only_the_unfinished_runs_of_the_same_asker_and_work() {
    let mut github = Fake::new(&[
        (1, &["works"]),
        (2, &["success"]),
        (3, &["waits"]),
        (4, &["waits"]),
    ]);
    github.started = vec![String::new(); 4];

    assert_eq!(stop(&mut github, REPO, "check", "5-1", |_| {}), Ok(()));
    assert_eq!(stop(&mut github, REPO, "check", "5", |_| {}), Ok(()));
    assert_eq!(github.cancelled, [1, 3]);
}

#[test]
fn a_run_github_refuses_to_cancel_is_cancelled_while_the_kept_one_works() {
    let mut github = Fake::new(&[
        (1, &["works", "works", "works", "success"]),
        (2, &["waits", "waits", "works"]),
    ]);
    github.uncancellable = 2;

    assert_eq!(ran(&mut github), finished("one", 1, true));
    assert_eq!(github.cancelled, [2]);
}

#[test]
fn a_run_that_ended_on_its_own_is_not_cancelled_again() {
    let mut github = Fake::new(&[
        (1, &["works", "works", "works", "works", "success"]),
        (2, &["waits", "dropped"]),
    ]);
    github.uncancellable = 9;

    assert_eq!(ran(&mut github), finished("one", 1, true));
    assert_eq!(github.uncancellable, 6);
    assert!(github.cancelled.is_empty());
}

#[test]
fn stopping_tries_a_refused_run_again_but_not_forever() {
    let mut briefly = Fake::new(&[(1, &["waits"])]);
    briefly.started = vec![String::new()];
    briefly.uncancellable = 2;
    let mut always = Fake::new(&[(1, &["waits"])]);
    always.started = vec![String::new()];
    always.uncancellable = usize::MAX;

    assert_eq!(stop(&mut briefly, REPO, "check", "5-1", |_| {}), Ok(()));
    assert_eq!(briefly.cancelled, [1]);
    assert_eq!(stop(&mut always, REPO, "check", "5-1", |_| {}), Ok(()));
    assert!(always.cancelled.is_empty());
}
