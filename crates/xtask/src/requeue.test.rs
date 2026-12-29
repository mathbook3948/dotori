use std::path::Path;

use serde_json::Value;
use serde_json::json;

use super::*;

const REPO: &str = "owner/app";
const RUN: u64 = 7;
const BEGAN: &str = "2026-02-28T20:00:00Z";
const SOON: &str = "2026-02-28T20:15:00Z";

#[derive(Debug, Default)]
struct Fake {
    starved_at: String,
    attempt: u64,
    jobs: Vec<Value>,
    noted: Vec<u64>,
    lost_race: Vec<u64>,
    branch_moved_on: bool,
    started_again: u32,
}

impl Fake {
    fn starved_at(moment: &str) -> Self {
        Self {
            starved_at: moment.to_owned(),
            ..Self::default()
        }
    }

    fn job(mut self, conclusion: &str, runner: Option<u64>) -> Self {
        let id = self.jobs.len() as u64 + 1;
        self.jobs
            .push(json!({"id": id, "conclusion": conclusion, "runner_id": runner, "completed_at": self.starved_at}));
        self
    }

    fn starved(mut self) -> Self {
        let id = self.jobs.len() as u64 + 1;
        self.noted.push(id);
        self.job("cancelled", None)
    }

    fn lost_race(mut self, name: &str) -> Self {
        let id = self.jobs.len() as u64 + 1;
        self.lost_race.push(id);
        let mut run = self.job("failure", Some(3));
        run.jobs[id as usize - 1]["name"] = json!(name);
        run
    }
}

impl GitHub for Fake {
    fn get(&mut self, path: &str) -> Result<Value, String> {
        if path == format!("repos/{REPO}/actions/runs/{RUN}") {
            return Ok(
                json!({"created_at": BEGAN, "run_attempt": self.attempt.max(1), "head_branch": "fix/a#b", "head_sha": "aaa"}),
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
                } else if self.lost_race.contains(&id) {
                    json!([{"message": "Process completed with exit code 1."}, {"message": format!("{NO_RUNNER_CAME} in 4 hours")}])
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
    let mut github = Fake::starved_at(SOON).job("success", Some(3)).starved();

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(github.started_again, 1);
}

#[test]
fn a_run_that_passed_is_left_alone() {
    let mut github = Fake::starved_at(SOON)
        .job("success", Some(3))
        .job("skipped", None);

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::NothingStarved));
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_real_failure_is_not_started_again_even_beside_a_starved_job() {
    let mut github = Fake::starved_at(SOON).starved().job("failure", Some(3));

    assert_eq!(
        requeue(&mut github, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_race_no_runner_came_to_is_started_again_but_not_beside_a_real_failure() {
    let mut alone = Fake::starved_at(SOON)
        .job("success", Some(3))
        .lost_race(RACING_JOBS[0]);
    let mut beside = Fake::starved_at(SOON)
        .lost_race(RACING_JOBS[0])
        .job("failure", Some(3));

    assert_eq!(requeue(&mut alone, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(
        requeue(&mut beside, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(beside.started_again, 0);
}

#[test]
fn a_job_that_does_not_race_is_not_started_again_for_printing_the_races_note() {
    let mut github = Fake::starved_at(SOON).lost_race("check (ubuntu-latest)");

    assert_eq!(
        requeue(&mut github, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
}

#[test]
fn a_job_cancelled_while_it_ran_is_not_started_again() {
    let mut github = Fake::starved_at(SOON).job("cancelled", Some(3));

    assert_eq!(
        requeue(&mut github, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_job_a_person_or_a_newer_push_cancelled_in_line_is_not_started_again() {
    let mut github = Fake::starved_at(SOON).job("cancelled", None);

    assert_eq!(
        requeue(&mut github, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(github.started_again, 0);
}

#[test]
fn a_long_shortage_stops_half_a_day_after_the_run_began() {
    let mut before = Fake::starved_at("2026-03-01T07:59:59Z").starved();
    let mut at = Fake::starved_at("2026-03-01T08:00:00Z").starved();

    assert_eq!(requeue(&mut before, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(requeue(&mut at, REPO, RUN), Ok(Outcome::OutOfTime));
    assert_eq!(at.started_again, 0);
}

#[test]
fn a_time_github_writes_is_read_in_seconds() {
    assert_eq!(moment(&json!("1970-01-01T00:00:00Z")), Ok(0));
    assert_eq!(moment(&json!("2000-03-01T00:00:00Z")), Ok(951_868_800));
    assert_eq!(moment(&json!("2026-12-23T00:43:39Z")), Ok(1_797_986_619));
    assert!(moment(&json!("yesterday")).is_err());
    assert!(moment(&json!(null)).is_err());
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
    let mut github = Fake::starved_at(SOON).starved();
    github.branch_moved_on = true;

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::Superseded));
    assert_eq!(github.started_again, 0);
}

#[test]
fn judging_a_starved_run_starts_nothing() {
    let mut github = Fake::starved_at(SOON).job("success", Some(3)).starved();

    assert_eq!(judge(&mut github, REPO, RUN), Ok(Outcome::Starved));
    assert_eq!(github.started_again, 0);
}

#[test]
fn judging_tells_a_real_failure_and_a_spent_run_from_a_starved_one() {
    let mut failed = Fake::starved_at(SOON).starved().job("failure", Some(3));
    let mut spent = Fake::starved_at("2026-03-02T00:00:00Z").starved();

    assert_eq!(
        judge(&mut failed, REPO, RUN),
        Ok(Outcome::SomethingElseFailed)
    );
    assert_eq!(judge(&mut spent, REPO, RUN), Ok(Outcome::OutOfTime));
}

#[test]
fn a_run_github_would_refuse_to_start_again_is_left_alone() {
    let mut before = Fake::starved_at(SOON).starved();
    before.attempt = LAST_ATTEMPT - 1;
    let mut at = Fake::starved_at(SOON).starved();
    at.attempt = LAST_ATTEMPT;

    assert_eq!(requeue(&mut before, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(requeue(&mut at, REPO, RUN), Ok(Outcome::OutOfReruns));
    assert_eq!(at.started_again, 0);
}

#[test]
fn a_failing_check_gate_beside_a_starved_job_still_requeues() {
    let mut github = Fake::starved_at(SOON).job("success", Some(3)).starved();
    github.jobs.push(json!({
        "id": 999,
        "name": GATE_JOB,
        "conclusion": "failure",
        "runner_id": 4,
        "completed_at": SOON,
    }));

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(github.started_again, 1);

    let mut gate_only = Fake::starved_at(SOON).job("success", Some(3));
    gate_only.jobs.push(json!({
        "id": 999,
        "name": GATE_JOB,
        "conclusion": "failure",
        "runner_id": 4,
        "completed_at": SOON,
    }));

    assert_eq!(
        requeue(&mut gate_only, REPO, RUN),
        Ok(Outcome::NothingStarved)
    );
}

#[test]
fn spared_pass_through_jobs_and_failing_gate_beside_a_starved_os_job_still_requeue() {
    let mut github = Fake::starved_at(SOON).starved();
    for (id, name) in [
        (101, "check (ubuntu-latest)"),
        (102, "check (windows-latest)"),
    ] {
        github.jobs.push(json!({
            "id": id,
            "name": name,
            "conclusion": "success",
            "runner_id": 5,
            "completed_at": SOON,
        }));
    }
    github.jobs.push(json!({
        "id": 999,
        "name": GATE_JOB,
        "conclusion": "failure",
        "runner_id": 6,
        "completed_at": SOON,
    }));

    assert_eq!(requeue(&mut github, REPO, RUN), Ok(Outcome::Requeued));
    assert_eq!(github.started_again, 1);
}
