//! How the jobs dotori handed to sub-sessions go now, for the assistant to look up when the owner
//! asks. It tells the same worded steps the owner sees on a job's card, so no command or code is
//! among them, and says so when it cannot know how a job goes.

use std::sync::Arc;

use dotori_core::BoxFuture;
use dotori_core::clock::now_ms;
use dotori_core::message::Audience;
use dotori_core::sub_session::LIST_JOBS;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_core::tool::origin;
use dotori_core::tool::topic as current_topic;
use dotori_link::window::JobNow;
use serde_json::Value;
use serde_json::json;

use crate::fleet::Fleet;
use crate::handoff::Going;
use crate::handoff::Handoff;
use crate::handoff::OpenJob;
use crate::topics::Topics;

const LAST_STEPS: usize = 5;
const UNTOLD: &str = "The PC that runs it has not told how it goes, so how far it got is not \
    known.";
const OUT_OF_REACH: &str = "The PC that runs it is not connected now, so how far it got is not \
    known. Any steps here are from before the connection was lost.";
const NO_STEPS: &str = "It has told no step yet. Some work shows no steps.";

/// The main session's toolbox with `list_jobs` added while any provider is there to name.
pub(crate) struct JobList {
    pub(crate) handoff: Arc<Handoff>,
    pub(crate) fleet: Arc<Fleet>,
    pub(crate) topics: Arc<Topics>,
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl JobList {
    async fn listing(&self) -> Result<Value, String> {
        let here = current_topic();
        let private = origin().is_some_and(|asked| asked.audience == Some(Audience::Owner));
        let mut jobs = self
            .handoff
            .open_jobs()
            .await
            .ok_or("the jobs cannot be looked up now")?;
        if !private {
            jobs.retain(|job| job.spec.topic == here);
        }
        let topics = Arc::clone(&self.topics);
        let channels = tokio::task::spawn_blocking(move || topics.list())
            .await
            .map_err(|error| error.to_string())??;
        let now = now_ms();
        let rows = jobs.iter().map(|job| {
            let mut row = told(job, now);
            if private {
                let id = job.spec.topic.as_deref();
                let named = channels.iter().find(|topic| Some(topic.id.as_str()) == id);
                row["channel"] = match (id, named) {
                    (None, _) => json!("default"),
                    (Some(_), Some(topic)) => json!(topic.name),
                    (Some(_), None) => json!("removed"),
                };
            }
            row
        });
        Ok(json!({ "jobs": rows.collect::<Vec<_>>() }))
    }
}

fn told(job: &OpenJob, now: i64) -> Value {
    let mut row = json!({ "job": job.spec.card_id(), "title": job.spec.title });
    if let Some(pc) = &job.pc {
        row["pc"] = json!(pc);
    }
    match &job.going {
        Going::NotStarted => row["status"] = json!("not started yet"),
        Going::Running(going) => {
            row["status"] = json!("running");
            row["running_for"] = json!(lasted(now - going.started));
            if going.steps.is_empty() {
                row["note"] = json!(NO_STEPS);
            }
            add_steps(&mut row, going, now);
        }
        Going::Ended => row["status"] = json!("ended, and its result is on its way"),
        Going::Untold => {
            row["status"] = json!("unknown");
            row["note"] = json!(UNTOLD);
        }
        Going::OutOfReach(last) => {
            row["status"] = json!("unknown");
            row["note"] = json!(OUT_OF_REACH);
            if let Some(last) = last {
                add_steps(&mut row, last, now);
            }
        }
    }
    row
}

fn add_steps(row: &mut Value, going: &JobNow, now: i64) {
    if going.steps.is_empty() {
        return;
    }
    let from = going.steps.len().saturating_sub(LAST_STEPS);
    let steps = going.steps[from..]
        .iter()
        .map(|step| json!({ "did": step.said, "ago": lasted(now - step.at) }));
    row["last_steps"] = steps.collect();
    row["steps_so_far"] = json!(going.count);
}

pub(crate) fn lasted(ms: i64) -> String {
    let minutes = ms / 60_000;
    match (minutes / 60, minutes % 60) {
        (..=0, ..=0) => String::from("under a minute"),
        (..=0, minutes) => format!("{minutes} min"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

impl Toolbox for JobList {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.rest.specs();
        if self.fleet.any() {
            specs.push(ToolSpec {
                name: ToolName::own(LIST_JOBS),
                description: String::from(
                    "Lists the sub-session jobs still under way, handed off from any channel and \
                     on any PC, with how long each has run and its last steps. Use it whenever \
                     the owner asks how a job is going or how far it got, since nothing else \
                     tells you. When a job's status is unknown, say that you cannot tell.",
                ),
                input_schema: String::from(
                    r#"{"type":"object","properties":{},"additionalProperties":false}"#,
                ),
            });
        }
        specs
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if call.name != LIST_JOBS {
            return self.rest.run(call);
        }
        Box::pin(async move {
            let listing = self.listing().await.map_err(ToolError::new)?;
            Ok(ToolOutput::from(listing.to_string()))
        })
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        self.rest.waits_for_owner(call)
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        self.rest.only_reads(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        self.rest.holds_words(call)
    }
}

#[cfg(test)]
#[path = "job_list.test.rs"]
mod tests;
