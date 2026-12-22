use std::path::Path;

use serde_json::Value;
use serde_json::json;

use super::*;

const REPO: &str = "owner/app";
const RUN: u64 = 7;

#[derive(Debug, Default)]
struct Fake {
    attempt: u64,
    jobs: Vec<Value>,
    noted: Vec<u64>,
    branch_moved_on: bool,
    started_again: u32,
}

impl Fake {
    fn on_attempt(attempt: u64) -> Self {
        Self {
            attempt,
            ..Self::default()
        }
    }

    fn job(mut self, conclusion: &str, runner: Option<u64>) -> Self {
        let id = self.jobs.len() as u64 + 1;
        self.jobs
            .push(json!({"id": id, "conclusion": conclusion, "runner_id": runner}));
        self
    }

    fn starved(mut self) -> Self {
        let id = self.jobs.len() as u64 + 1;
        self.noted.push(id);
        self.job("cancelled", None)
    }
}

impl GitHub for Fake {
    fn get(&mut self, path: &str) -> Result<Value, String> {
        if path == format!("repos/{REPO}/actions/runs/{RUN}") {
            return Ok(
                json!({"run_attempt": self.attempt, "head_branch": "fix/a#b", "head_sha": "aaa"}),
            );
        }
        if path == format!("repos/{REPO}/commits/aaa/branches-where-head") {
            return Ok(if self.branch_moved_on {
                json!([])
            } else {
                json!([{"name": "other"}, {"name": "fix/a#b"}])
            });
        }
        if path == format!("repos/{REPO}/actions/runs/{RUN}/jobs?filter=latest&per_page=100") {
            return Ok(json!({"jobs": self.jobs}));
        }
        for job in &self.jobs {
            let id = job["id"].as_u64().unwrap_or_default();
            if path == format!("repos/{REPO}/check-runs/{id}/annotations") {
                return Ok(if self.noted.contains(&id) {
                    json!([{"message": "The job was not acquired by Runner of type hosted even after multiple attempts"}])
                } else {
                    json!([{"message": "The operation was canceled."}])
                });
            }
        }
        Err(format!("unexpected request: {path}"))
    }

    fn download(&mut self, path: &str) -> Result<Vec<u8>, String> {
        Err(format!("unexpected download: {path}"))
    }

    fn send(&mut self, method: &str, path: &str, _: &Value) -> Result<Value, String> {
        assert_eq!(method, "POST");
        assert_eq!(
            path,
            format!("repos/{REPO}/actions/runs/{RUN}/rerun-failed-jobs")
        );
        self.started_again += 1;
        Ok(json!({}))
    }

    fn delete(&mut self, path: &str) -> Result<(), String> {
        Err(format!("unexpected delete: {path}"))
    }

    fn upload(&mut self, url: &str, _: &Path) -> Result<Value, String> {
        Err(format!("unexpected upload: {url}"))
    }
}

#[test]
fn a_job_no_runner_took_is_started_again() {
    let mut github = Fake::on_attempt(1).job("success", Some(3)).starved();

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(github.started_again, 1);
}

#[test]
fn a_run_that_passed_is_left_alone() {
    let mut github = Fake::on_attempt(1)
        .job("success", Some(3))
        .job("skipped", None);

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::NothingStarved));
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_real_failure_is_not_started_again_even_beside_a_starved_job() {
    let mut github = Fake::on_attempt(1).starved().job("failure", Some(3));

    assert_eq!(
        requeue(&mut github, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_job_cancelled_while_it_ran_is_not_started_again() {
    let mut github = Fake::on_attempt(1).job("cancelled", Some(3));

    assert_eq!(
        requeue(&mut github, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_job_a_person_or_a_newer_push_cancelled_in_line_is_not_started_again() {
    let mut github = Fake::on_attempt(1).job("cancelled", None);

    assert_eq!(
        requeue(&mut github, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_long_shortage_stops_after_the_last_attempt() {
    let mut before = Fake::on_attempt(LAST_ATTEMPT - 1).starved();
    let mut at = Fake::on_attempt(LAST_ATTEMPT).starved();

    assert_eq!(requeue(&mut before, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(requeue(&mut at, REPO, RUN), Ok(Outcome::OutOfAttempts));
    assert_eq!(at.started_again, 0);
}

#[test]
fn a_run_that_lists_no_jobs_fails() {
    struct Odd;
    impl GitHub for Odd {
        fn get(&mut self, _: &str) -> Result<Value, String> {
            Ok(json!({"message": "Not Found"}))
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

    assert!(requeue(&mut Odd, REPO, RUN).is_err());
}

#[test]
fn a_run_whose_commit_is_no_longer_its_branch_head_is_not_started_again() {
    let mut github = Fake::on_attempt(1).starved();
    github.branch_moved_on = true;

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::Superseded));
    assert_eq!(github.started_again, 0);
}

#[test]
fn judging_a_starved_run_starts_nothing() {
    let mut github = Fake::on_attempt(1).job("success", Some(3)).starved();

    assert_eq!(judge(&mut github, REPO, RUN), Ok(Outcome::Starved));
    assert_eq!(github.started_again, 0);
}

#[test]
fn judging_tells_a_real_failure_and_a_spent_run_from_a_starved_one() {
    let mut failed = Fake::on_attempt(1).starved().job("failure", Some(3));
    let mut spent = Fake::on_attempt(LAST_ATTEMPT).starved();

    assert_eq!(
        judge(&mut failed, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(judge(&mut spent, REPO, RUN), Ok(Outcome::OutOfAttempts));
}
