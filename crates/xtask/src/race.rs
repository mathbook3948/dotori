//! Asks for several macOS runners at once and lets the first one that comes do the work.
//!
//! GitHub hands out macOS runners in no order and gives up on a job it finds none for, so one job
//! that asks for one kind of runner often waits for half an hour and gets nothing. Each kind is a
//! ticket of its own, so this starts one run of the workflow per kind, keeps the first run a runner
//! takes and cancels the others while they still wait. They are runs of their own, and not jobs of
//! the asking run, because a run with one cancelled job counts as cancelled as a whole. Only the
//! kept run's result counts, so nothing passes unless a runner did the work and passed.
//!
//! GitHub refuses to cancel some runs that still wait and starts them later all the same, so a
//! refused run is cancelled again while the kept one works, and a run that starts after that ends
//! itself in its first step.
//!
//! GitHub ends a run before it writes down why, so a run that ended without a runner and without a
//! reason is looked at again, and its label is asked for again when no reason comes. It counts as
//! failed only when a job that began its work failed.

use std::io::Write as _;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;

use crate::publish::Gh;
use crate::publish::GitHub;
use crate::requeue::noted;
use crate::requeue::starved;

const WORKFLOW: &str = "mac.yml";
const LOOK_EVERY: Duration = Duration::from_secs(30);
const LOOK_AT_WORK_EVERY: Duration = Duration::from_secs(60);
const UNANSWERED_LOOKS: u32 = 20;
const START_TRIES: u32 = 4;
const STOP_TRIES: u32 = 6;
const STOP_AGAIN_AFTER: Duration = Duration::from_secs(10);
const GIVES_UP_AFTER: Duration = Duration::from_hours(4);
const UNEXPLAINED_LOOKS: u32 = 5;
const SOMEONE_CANCELLED_IT: &str = "was canceled by";

/// How a race that ended for want of a runner says so, which `xtask requeue` reads.
pub const NO_RUNNER_CAME: &str = "no runner came for any label";

/// What the runs are started with.
#[derive(Debug)]
pub struct Race {
    pub repo: String,
    pub branch: String,
    pub labels: Vec<String>,
    pub asked_by: String,
    pub inputs: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    Waiting,
    Working,
    Passed,
    Failed,
    Starved,
    Cancelled,
    Unexplained,
}

#[derive(Debug)]
struct Ticket {
    label: String,
    run: u64,
    unexplained: u32,
}

/// The run that did the work, and whether it passed.
#[derive(Debug, PartialEq, Eq)]
pub struct Finish {
    pub label: String,
    pub run: u64,
    pub passed: bool,
}

fn start(
    github: &mut impl GitHub,
    race: &Race,
    label: &str,
    pause: &mut impl FnMut(Duration),
) -> Result<Ticket, String> {
    let mut tries = 1;
    loop {
        match dispatch(github, race, label) {
            Err(error) if tries < START_TRIES => {
                println!("{label} was not asked for, so ask again: {error}");
                tries += 1;
                pause(LOOK_EVERY);
            }
            answer => return answer,
        }
    }
}

fn dispatch(github: &mut impl GitHub, race: &Race, label: &str) -> Result<Ticket, String> {
    let mut inputs = race.inputs.clone();
    inputs["label"] = json!(label);
    inputs["asked_by"] = json!(race.asked_by);
    let started = github
        .send(
            "POST",
            &format!(
                "repos/{}/actions/workflows/{WORKFLOW}/dispatches",
                race.repo
            ),
            &json!({"ref": race.branch, "inputs": inputs, "return_run_details": true}),
        )
        .map_err(|error| {
            format!(
                "{error}\n{} needs main merged into it if its {WORKFLOW} is missing or old",
                race.branch
            )
        })?;
    let run = started["workflow_run_id"]
        .as_u64()
        .ok_or_else(|| format!("GitHub named no run it started: {started}"))?;
    println!("asked for {label}: run {run}");
    Ok(Ticket {
        label: label.to_owned(),
        run,
        unexplained: 0,
    })
}

fn cancel(github: &mut impl GitHub, repo: &str, run: u64) -> bool {
    let path = format!("repos/{repo}/actions/runs/{run}");
    let Err(error) = github.send("POST", &format!("{path}/cancel"), &json!({})) else {
        return true;
    };
    if github
        .get(&path)
        .is_ok_and(|run| run["status"] == "completed")
    {
        return true;
    }
    println!("run {run} was not cancelled: {error}");
    false
}

fn runs(github: &mut impl GitHub, repo: &str) -> Result<Vec<Value>, String> {
    let listed = github.get(&format!(
        "repos/{repo}/actions/workflows/{WORKFLOW}/runs?event=workflow_dispatch&per_page=100"
    ))?;
    listed["workflow_runs"]
        .as_array()
        .cloned()
        .ok_or_else(|| format!("{WORKFLOW} lists no runs: {listed}"))
}

fn standing(github: &mut impl GitHub, repo: &str, run: &Value) -> Result<Standing, String> {
    if run["status"] != "in_progress" && run["status"] != "completed" {
        return Ok(Standing::Waiting);
    }
    let jobs = github.get(&format!("repos/{repo}/actions/runs/{}/jobs", run["id"]))?;
    let jobs = jobs["jobs"]
        .as_array()
        .ok_or_else(|| format!("run {} lists no jobs: {jobs}", run["id"]))?;
    let on_a_runner = |job: &&Value| job["runner_id"].as_u64().is_some_and(|id| id != 0);
    if run["status"] == "in_progress" {
        let taken = jobs.iter().any(|job| on_a_runner(&job));
        return Ok(if taken {
            Standing::Working
        } else {
            Standing::Waiting
        });
    }
    let began: Vec<&Value> = jobs
        .iter()
        .filter(|job| {
            on_a_runner(job)
                || job["steps"]
                    .as_array()
                    .is_some_and(|steps| !steps.is_empty())
        })
        .collect();
    let ended_as = |conclusion: &str| began.iter().any(|job| job["conclusion"] == conclusion);
    if ended_as("failure") || ended_as("timed_out") {
        return Ok(Standing::Failed);
    }
    if run["conclusion"] == "success" {
        let worked = jobs
            .iter()
            .filter(on_a_runner)
            .any(|job| job["conclusion"] == "success");
        return Ok(if worked {
            Standing::Passed
        } else {
            Standing::Failed
        });
    }
    if began.iter().any(|job| job["conclusion"].is_null()) {
        return Ok(Standing::Working);
    }
    if ended_as("cancelled") {
        return Ok(Standing::Cancelled);
    }
    if !began.is_empty() {
        return Ok(Standing::Failed);
    }
    for job in jobs {
        if starved(github, repo, job)? {
            return Ok(Standing::Starved);
        }
        if job["conclusion"] == "cancelled" && noted(github, repo, job, SOMEONE_CANCELLED_IT)? {
            return Ok(Standing::Cancelled);
        }
    }
    Ok(Standing::Unexplained)
}

fn standings(
    github: &mut impl GitHub,
    repo: &str,
    tickets: &[Ticket],
) -> Result<Vec<Standing>, String> {
    let listed = runs(github, repo)?;
    tickets
        .iter()
        .map(|ticket| {
            let run = match listed.iter().find(|run| run["id"] == ticket.run) {
                Some(run) => run.clone(),
                None => github.get(&format!("repos/{repo}/actions/runs/{}", ticket.run))?,
            };
            standing(github, repo, &run)
        })
        .collect()
}

/// Starts one run per label and answers with the result of the first a runner takes.
pub fn race(
    github: &mut impl GitHub,
    race: &Race,
    mut pause: impl FnMut(Duration),
) -> Result<Finish, String> {
    let mut tickets = race
        .labels
        .iter()
        .map(|label| start(github, race, label, &mut pause))
        .collect::<Result<Vec<_>, _>>()?;
    let mut kept = false;
    let mut late = Vec::new();
    let mut unanswered = 0;
    let mut waited = Duration::ZERO;
    loop {
        if !kept && waited >= GIVES_UP_AFTER {
            return Err(format!(
                "{NO_RUNNER_CAME} in {} hours",
                GIVES_UP_AFTER.as_secs() / 3600
            ));
        }
        let rest = if kept { LOOK_AT_WORK_EVERY } else { LOOK_EVERY };
        pause(rest);
        waited += rest;
        late.retain(|run| !cancel(github, &race.repo, *run));
        let mut seen = match standings(github, &race.repo, &tickets) {
            Ok(seen) => seen,
            Err(error) => {
                unanswered += 1;
                if unanswered >= UNANSWERED_LOOKS {
                    return Err(error);
                }
                println!("GitHub did not answer, so look again later: {error}");
                continue;
            }
        };
        unanswered = 0;
        for (ticket, standing) in tickets.iter_mut().zip(&mut seen) {
            if *standing != Standing::Unexplained {
                ticket.unexplained = 0;
                continue;
            }
            ticket.unexplained += 1;
            if ticket.unexplained >= UNEXPLAINED_LOOKS {
                *standing = Standing::Starved;
            }
        }
        if !kept
            && let Some(first) = seen.iter().position(|standing| {
                matches!(
                    standing,
                    Standing::Working | Standing::Passed | Standing::Failed
                )
            })
        {
            let ticket = tickets.swap_remove(first);
            println!("{} came first: run {}", ticket.label, ticket.run);
            late = tickets.iter().map(|ticket| ticket.run).collect();
            late.retain(|run| !cancel(github, &race.repo, *run));
            tickets = vec![ticket];
            kept = true;
            if seen[first] == Standing::Working {
                continue;
            }
            return Ok(finish(&tickets[0], seen[first]));
        }
        if kept {
            match seen[0] {
                Standing::Passed | Standing::Failed => return Ok(finish(&tickets[0], seen[0])),
                Standing::Cancelled | Standing::Starved => {
                    return Err(format!("run {} was cancelled at its work", tickets[0].run));
                }
                Standing::Waiting | Standing::Working | Standing::Unexplained => continue,
            }
        }
        for (ticket, standing) in tickets.iter_mut().zip(seen) {
            match standing {
                Standing::Starved => {
                    println!("GitHub found no {} for run {}", ticket.label, ticket.run);
                    *ticket = start(github, race, &ticket.label, &mut pause)?;
                }
                Standing::Cancelled => {
                    return Err(format!("someone cancelled run {}", ticket.run));
                }
                _ => {}
            }
        }
    }
}

fn finish(ticket: &Ticket, standing: Standing) -> Finish {
    Finish {
        label: ticket.label.clone(),
        run: ticket.run,
        passed: standing == Standing::Passed,
    }
}

/// Cancels every unfinished run that `asked_by` started for `work`.
pub fn stop(
    github: &mut impl GitHub,
    repo: &str,
    work: &str,
    asked_by: &str,
    mut pause: impl FnMut(Duration),
) -> Result<(), String> {
    let mut left: Vec<u64> = runs(github, repo)?
        .iter()
        .filter(|run| {
            run["status"] != "completed"
                && run["display_title"].as_str().is_some_and(|title| {
                    title.starts_with(&format!("{work} on "))
                        && title.ends_with(&format!(" for {asked_by}"))
                })
        })
        .filter_map(|run| run["id"].as_u64())
        .collect();
    for _ in 1..STOP_TRIES {
        left.retain(|run| !cancel(github, repo, *run));
        if left.is_empty() {
            return Ok(());
        }
        pause(STOP_AGAIN_AFTER);
    }
    left.retain(|run| !cancel(github, repo, *run));
    if !left.is_empty() {
        println!("::warning::GitHub did not cancel {left:?}, which cannot change the result");
    }
    Ok(())
}

fn variable(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("{name} is not set"))
}

fn asked_by() -> Result<String, String> {
    Ok(format!(
        "{}-{}",
        variable("GITHUB_RUN_ID")?,
        variable("GITHUB_RUN_ATTEMPT")?
    ))
}

/// `xtask race <label>...`: does the work the `INPUTS` variable names on the first runner that
/// comes, and gives the step the output `run`, the id of the run that did it.
pub fn run(labels: &[String]) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    if labels.is_empty() {
        return Err("usage: xtask race <label>...".into());
    }
    let asked = Race {
        repo: variable("GITHUB_REPOSITORY")?,
        branch: variable("BRANCH")?,
        labels: labels.to_vec(),
        asked_by: asked_by()?,
        inputs: serde_json::from_str(&variable("INPUTS")?)?,
    };
    let done = race(&mut Gh, &asked, std::thread::sleep)
        .inspect_err(|error| println!("::error::{error}"))?;
    let link = format!(
        "{}/{}/actions/runs/{}",
        variable("GITHUB_SERVER_URL")?,
        asked.repo,
        done.run
    );
    if let Ok(path) = std::env::var("GITHUB_OUTPUT") {
        let mut outputs = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?;
        writeln!(outputs, "run={}", done.run)?;
    }
    if done.passed {
        println!("::notice::passed on {}: {link}", done.label);
        Ok(Vec::new())
    } else {
        println!("::error::failed on {}: {link}", done.label);
        Ok(vec![format!("the work failed on {}: {link}", done.label)])
    }
}

/// `xtask race-stop <work>`: cancels the runs this run's race for `<work>` left behind.
pub fn stop_run(work: Option<String>) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let work = work.ok_or("usage: xtask race-stop <work>")?;
    stop(
        &mut Gh,
        &variable("GITHUB_REPOSITORY")?,
        &work,
        &asked_by()?,
        std::thread::sleep,
    )?;
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "race.test.rs"]
mod tests;
