//! Puts a run's jobs back in line when GitHub cancelled them for want of a runner.
//!
//! A job that waits too long for a hosted runner is cancelled by GitHub, and nothing starts it
//! again: the pull request sits on a cancelled check until someone notices. Such a job never had a
//! runner and carries GitHub's own note that none took it, which sets it apart from a job a person
//! or a newer push cancelled. A run is started again only when every job that did not pass is of
//! that kind, so a real failure stays as it is, and only for half a day after the run began, so the
//! loop ends. Time bounds it and not a count of attempts, because GitHub gives up on a job after as
//! little as fifteen minutes and a shortage has lasted eight hours. GitHub itself starts one run
//! again fifty times at most, people's own restarts counted, so the judgement stops there too and
//! never asks for a restart GitHub would refuse. A run is left alone too unless its commit is still
//! the head of its branch in this repository, since starting it again would cancel a newer commit's
//! run, and a fork's branch cannot be told from here. A job that waits on another run asks the same
//! question through `xtask starved`, so it keeps waiting for exactly the runs that are started
//! again.
//!
//! A job that asks for several runners through `xtask race` has a runner of its own, so it fails
//! when none of them came and says so in a note. Such a job counts as one no runner took.

use serde_json::Value;
use serde_json::json;

use crate::publish::Gh;
use crate::publish::GitHub;
use crate::race::NO_RUNNER_CAME;

const NO_RUNNER_TOOK_IT: &str = "was not acquired by Runner";
const GIVES_UP_AFTER_HOURS: u64 = 12;
const LAST_ATTEMPT: u64 = 50;
const PASSED: [&str; 3] = ["success", "skipped", "neutral"];
const GATE_JOB: &str = "check";
const RACING_JOBS: [&str; 2] = ["check (macos-latest)", "ios"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Requeued,
    Starved,
    NothingStarved,
    SomethingElseFailed,
    OutOfTime,
    OutOfReruns,
    Superseded,
}

fn moment(value: &Value) -> Result<u64, String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{value} is no time"))?;
    let unreadable = || format!("{text} is no time GitHub writes");
    let numbers = text
        .trim_end_matches('Z')
        .split(['-', 'T', ':'])
        .map(str::parse)
        .collect::<Result<Vec<u64>, _>>()
        .map_err(|_| unreadable())?;
    let &[year, month, day, hour, minute, second] = numbers.as_slice() else {
        return Err(unreadable());
    };
    if year < 1970 || !(1..=12).contains(&month) || day == 0 {
        return Err(unreadable());
    }
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted / 400;
    let year_of_era = shifted - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Ok(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Says whether GitHub cancelled the job because no runner took it.
pub fn starved(github: &mut impl GitHub, repo: &str, job: &Value) -> Result<bool, String> {
    if job["conclusion"] != "cancelled" || job["runner_id"].as_u64().is_some_and(|id| id != 0) {
        return Ok(false);
    }
    noted(github, repo, job, NO_RUNNER_TOOK_IT)
}

fn lost_its_race(github: &mut impl GitHub, repo: &str, job: &Value) -> Result<bool, String> {
    let races = job["name"]
        .as_str()
        .is_some_and(|name| RACING_JOBS.contains(&name));
    Ok(races && job["conclusion"] == "failure" && noted(github, repo, job, NO_RUNNER_CAME)?)
}

/// Says whether GitHub or the job itself left a note on the job that holds `reason`.
pub fn noted(
    github: &mut impl GitHub,
    repo: &str,
    job: &Value,
    reason: &str,
) -> Result<bool, String> {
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
            .is_some_and(|message| message.contains(reason))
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
    let mut last_starved = None;
    for job in jobs {
        let passed = job["conclusion"]
            .as_str()
            .is_some_and(|conclusion| PASSED.contains(&conclusion));
        if passed {
            continue;
        }
        if job["name"] == GATE_JOB && job["conclusion"] == "failure" {
            continue;
        }
        if !starved(github, repo, job)? && !lost_its_race(github, repo, job)? {
            return Ok(Outcome::SomethingElseFailed);
        }
        last_starved = last_starved.max(Some(moment(&job["completed_at"])?));
    }
    let Some(last_starved) = last_starved else {
        return Ok(Outcome::NothingStarved);
    };
    let about = github.get(&format!("repos/{repo}/actions/runs/{run}"))?;
    let began = moment(&about["created_at"])?;
    if last_starved.saturating_sub(began) >= GIVES_UP_AFTER_HOURS * 3600 {
        return Ok(Outcome::OutOfTime);
    }
    let attempt = about["run_attempt"]
        .as_u64()
        .ok_or_else(|| format!("run {run} has no attempt number"))?;
    if attempt >= LAST_ATTEMPT {
        return Ok(Outcome::OutOfReruns);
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
    if outcome == Outcome::OutOfTime {
        println!(
            "::warning::run {run} got no runner for {GIVES_UP_AFTER_HOURS} hours and stays cancelled"
        );
    }
    if outcome == Outcome::OutOfReruns {
        println!(
            "::warning::run {run} got no runner in {LAST_ATTEMPT} attempts, and GitHub starts a run again no more often than that"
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
