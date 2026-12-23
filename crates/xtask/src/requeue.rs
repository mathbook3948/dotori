//! Puts a run's jobs back in line when GitHub cancelled them for want of a runner.
//!
//! A job that waits too long for a hosted runner is cancelled by GitHub, and nothing starts it
//! again: the pull request sits on a cancelled check until someone notices. Such a job never had
//! a runner and carries GitHub's own note that none took it, which sets it apart from a job a
//! person or a newer push cancelled. A run is started again only when every job that did not
//! pass is of that kind, so a real failure stays as it is, and only for a few attempts, so a
//! long shortage ends in a cancelled check and not in an endless loop. A run is left alone too
//! unless its commit is still the head of its branch in this repository, since starting it again
//! would cancel a newer commit's run, and a fork's branch cannot be told from here. A job that
//! waits on another run asks the same question through `xtask starved`, so it keeps waiting for
//! exactly the runs that are started again.

use serde_json::Value;
use serde_json::json;

use crate::publish::Gh;
use crate::publish::GitHub;

const NO_RUNNER_TOOK_IT: &str = "was not acquired by Runner";
const LAST_ATTEMPT: u64 = 6;
const PASSED: [&str; 3] = ["success", "skipped", "neutral"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Requeued,
    Starved,
    NothingStarved,
    SomethingElseFailed,
    OutOfAttempts,
    Superseded,
}

fn starved(github: &mut impl GitHub, repo: &str, job: &Value) -> Result<bool, String> {
    if job["conclusion"] != "cancelled" || job["runner_id"].as_u64().is_some_and(|id| id != 0) {
        return Ok(false);
    }
    let id = job["id"]
        .as_u64()
        .ok_or_else(|| format!("a job has no id: {job}"))?;
    let notes = github.get(&format!("repos/{repo}/check-runs/{id}/annotations"))?;
    let notes = notes
        .as_array()
        .ok_or_else(|| format!("the notes of job {id} are no list: {notes}"))?;
    Ok(notes.iter().any(|note| {
        note["message"]
            .as_str()
            .is_some_and(|message| message.contains(NO_RUNNER_TOOK_IT))
    }))
}

/// Says whether a missing runner is all that stopped the run, and whether it may start again.
pub fn judge(github: &mut impl GitHub, repo: &str, run: u64) -> Result<Outcome, String> {
    let jobs = github.get(&format!(
        "repos/{repo}/actions/runs/{run}/jobs?filter=latest&per_page=100"
    ))?;
    let jobs = jobs["jobs"]
        .as_array()
        .ok_or_else(|| format!("run {run} lists no jobs: {jobs}"))?;
    let mut any_starved = false;
    for job in jobs {
        let passed = job["conclusion"]
            .as_str()
            .is_some_and(|conclusion| PASSED.contains(&conclusion));
        if passed {
            continue;
        }
        if !starved(github, repo, job)? {
            return Ok(Outcome::SomethingElseFailed);
        }
        any_starved = true;
    }
    if !any_starved {
        return Ok(Outcome::NothingStarved);
    }
    let about = github.get(&format!("repos/{repo}/actions/runs/{run}"))?;
    let attempt = about["run_attempt"]
        .as_u64()
        .ok_or_else(|| format!("run {run} has no attempt number"))?;
    if attempt >= LAST_ATTEMPT {
        return Ok(Outcome::OutOfAttempts);
    }
    let commit = about["head_sha"]
        .as_str()
        .ok_or_else(|| format!("run {run} has no commit"))?;
    let heads = github.get(&format!(
        "repos/{repo}/commits/{commit}/branches-where-head"
    ))?;
    let heads = heads
        .as_array()
        .ok_or_else(|| format!("commit {commit} lists no branches: {heads}"))?;
    if !heads
        .iter()
        .any(|head| head["name"] == about["head_branch"])
    {
        return Ok(Outcome::Superseded);
    }
    Ok(Outcome::Starved)
}

/// Starts the run's unfinished jobs again when a missing runner is all that stopped them.
pub fn requeue(github: &mut impl GitHub, repo: &str, run: u64) -> Result<Outcome, String> {
    let outcome = judge(github, repo, run)?;
    if outcome != Outcome::Starved {
        return Ok(outcome);
    }
    github.send(
        "POST",
        &format!("repos/{repo}/actions/runs/{run}/rerun-failed-jobs"),
        &json!({}),
    )?;
    Ok(Outcome::Requeued)
}

/// `xtask requeue <run id>`: starts a run's jobs again when GitHub cancelled them for want of a
/// runner.
pub fn run(run: Option<String>) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let repo = std::env::var("GITHUB_REPOSITORY").map_err(|_| "GITHUB_REPOSITORY is not set")?;
    let run: u64 = run.ok_or("usage: xtask requeue <run id>")?.parse()?;
    let outcome = requeue(&mut Gh, &repo, run)?;
    println!("run {run}: {outcome:?}");
    if outcome == Outcome::OutOfAttempts {
        println!(
            "::warning::run {run} never got a runner in {LAST_ATTEMPT} attempts and stays cancelled"
        );
    }
    Ok(Vec::new())
}

/// `xtask starved <run id>`: prints `true` when `xtask requeue` would start the run again, so a
/// job that waits on the run knows to keep waiting.
pub fn starved_run(run: Option<String>) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let repo = std::env::var("GITHUB_REPOSITORY").map_err(|_| "GITHUB_REPOSITORY is not set")?;
    let run: u64 = run.ok_or("usage: xtask starved <run id>")?.parse()?;
    println!("{}", judge(&mut Gh, &repo, run)? == Outcome::Starved);
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "requeue.test.rs"]
mod tests;
