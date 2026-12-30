use dotori_core::sub_session::SubSessionSpec;
use dotori_core::tool::ToolCallId;
use dotori_link::window::JobStep;

use super::*;
use crate::fleet::Listed;

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Err(ToolError::new(call.name)) })
    }
}

fn job(going: Going) -> OpenJob {
    OpenJob {
        spec: SubSessionSpec {
            id: String::from("job-1"),
            title: String::from("trip"),
            brief: String::from("secret brief"),
            ..SubSessionSpec::default()
        },
        pc: Some(String::from("Mac")),
        going,
    }
}

const MINUTE: i64 = 60_000;

fn going(steps: i64) -> JobNow {
    JobNow {
        id: String::from("job-1"),
        started: 0,
        steps: (0..steps)
            .map(|n| JobStep {
                at: n * MINUTE,
                said: format!("step {n}"),
            })
            .collect(),
        count: u32::try_from(steps).expect("few"),
        ended: None,
        ran: None,
    }
}

#[test]
fn a_running_job_tells_how_long_it_ran_and_its_last_steps() {
    let row = told(&job(Going::Running(going(8))), 72 * MINUTE);

    assert_eq!(row["job"], "job-1");
    assert_eq!(row["title"], "trip");
    assert_eq!(row["pc"], "Mac");
    assert_eq!(row["status"], "running");
    assert_eq!(row["running_for"], "1 h 12 min");
    assert_eq!(row["steps_so_far"], 8);
    let steps = row["last_steps"].as_array().expect("steps");
    assert_eq!(steps.len(), LAST_STEPS);
    assert_eq!(steps[0], json!({ "did": "step 3", "ago": "1 h 9 min" }));
    assert!(!row.to_string().contains("secret brief"));
}

#[test]
fn a_job_whose_way_is_not_known_says_so() {
    let untold = told(&job(Going::Untold), 0);
    assert_eq!(untold["status"], "unknown");
    assert_eq!(untold["note"], UNTOLD);

    let lost = told(&job(Going::OutOfReach(Some(going(1)))), 5 * MINUTE);
    assert_eq!(lost["status"], "unknown");
    assert_eq!(lost["note"], OUT_OF_REACH);
    assert_eq!(lost["last_steps"][0]["ago"], "5 min");
    assert_eq!(lost["running_for"], Value::Null);

    let quiet = told(&job(Going::Running(going(0))), -MINUTE);
    assert_eq!(quiet["running_for"], "under a minute");
    assert_eq!(quiet["note"], NO_STEPS);
}

#[tokio::test]
async fn list_jobs_is_offered_while_a_provider_is_there_and_fails_without_an_agent() {
    let folder = std::env::temp_dir().join(format!("dotori-job-list-{}", std::process::id()));
    let fleet = Arc::new(Fleet::default());
    let tools = JobList {
        handoff: Arc::new(Handoff::default()),
        fleet: Arc::clone(&fleet),
        topics: Topics::new(folder.join("topics.sqlite3")),
        rest: Arc::new(Nothing),
    };
    assert!(tools.specs().is_empty());
    fleet.set_own(vec![Listed {
        id: String::from("work-id"),
        label: String::from("Work"),
        kind: crate::settings::RunnerKind::ClaudeCode,
    }]);
    assert_eq!(tools.specs()[0].name.to_string(), LIST_JOBS);

    let call = ToolCall {
        id: ToolCallId::new("1"),
        name: String::from(LIST_JOBS),
        input: String::from("{}"),
    };
    assert!(!tools.holds_words(&call) && !tools.waits_for_owner(&call));
    assert!(tools.run(call).await.is_err());
    let _ = std::fs::remove_dir_all(&folder);
}
