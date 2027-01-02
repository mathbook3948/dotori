use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_core::conversation::Action;
use dotori_core::message::Audience;
use dotori_core::message::Role;
use dotori_core::sub_session::JobInbox;
use dotori_core::sub_session::Ran;

use super::*;
use crate::fleet::Listed;

fn spec(title: &str) -> SubSessionSpec {
    SubSessionSpec {
        title: title.to_owned(),
        brief: String::from("do it"),
        folder: Some(String::from("/home/me/project")),
        ..SubSessionSpec::default()
    }
}

struct Quick(Arc<AtomicBool>);

impl SubSessionRunner for Quick {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(async move {
            self.0.store(true, Ordering::SeqCst);
            SubSessionOutcome::Finished(String::from("done")).into()
        })
    }
}

struct Broken;

impl SubSessionRunner for Broken {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(async move { panic!("the runner broke") })
    }
}

fn fleet() -> Arc<Fleet> {
    let fleet = Fleet::default();
    fleet.set_own(vec![Listed {
        id: String::from("0192f0c8-0000-7000-8000-000000000001"),
        label: String::from("Codex"),
        kind: crate::settings::RunnerKind::Codex,
    }]);
    Arc::new(fleet)
}

fn started(runner: &Arc<HandedOff>, spec: SubSessionSpec) -> tokio::task::JoinHandle<()> {
    let runner = Arc::clone(runner);
    tokio::spawn(async move {
        runner.run(spec).await;
    })
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{what} did not happen in time");
}

#[test]
fn a_result_reads_back_the_same_on_the_other_pc() {
    let resumed = SubSessionSpec {
        id: String::from("run-2"),
        job: Some(String::from("job-1")),
        session: Some(String::from("sess-1")),
        ..spec("build")
    };
    let files = ResultFiles {
        kept: vec![dotori_core::sub_session::ResultFile {
            name: String::from("화면.png"),
            size: 7,
        }],
        missed: Vec::new(),
    };
    let ran = Ran {
        pc: String::from("work"),
        agent: String::from("claude-code"),
        provider: String::from("Claude Code"),
        model: Some(String::from("sonnet")),
    };
    let sent = message(
        &resumed,
        &SubSessionReply {
            outcome: SubSessionOutcome::Failed(String::from("no disk")),
            session: Some(String::from("sess-2")),
            files: files.clone(),
            ran: Some(ran.clone()),
        },
    );

    let (
        heard_spec,
        SubSessionReply {
            outcome: heard_outcome,
            session: heard_session,
            files: heard_files,
            ran: heard_ran,
        },
    ) = heard(&sent).expect("a result");

    assert_eq!(heard_spec, resumed);
    assert!(matches!(heard_outcome, SubSessionOutcome::Failed(text) if text == "no disk"));
    assert_eq!(heard_session.as_deref(), Some("sess-2"));
    assert_eq!(heard_files, files);
    assert_eq!(heard_ran, Some(ran));
    assert!(heard(&json!({ "kind": "linked" })).is_none());
}

#[tokio::test]
async fn a_finished_result_stays_counted_as_running_until_someone_takes_it() {
    let handoff = Arc::new(Handoff::default());
    let finished = Arc::new(AtomicBool::new(false));
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Quick(Arc::clone(&finished))),
        fleet(),
    ));

    let waiting = started(&runner, spec("quick"));
    until("the work", || finished.load(Ordering::SeqCst)).await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    assert_eq!(
        handoff.running(),
        [spec("quick")],
        "with no agent to take it, a new agent here must leave it open"
    );
    let ended = tokio::time::timeout(Duration::from_millis(50), waiting).await;
    assert!(ended.is_err(), "the agent hears of it only through Returns");
    handoff.quit();
    handoff.stop_all();
    assert!(handoff.running().is_empty());
}

#[tokio::test]
async fn a_job_no_pc_can_run_fails() {
    let handoff = Arc::new(Handoff::default());
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Quick(Arc::default())),
        fleet(),
    ));

    let _waiting = started(
        &runner,
        SubSessionSpec {
            provider: Some(String::from("no-such-provider")),
            ..spec("nowhere")
        },
    );
    until("the job to fail", || !handoff.running().is_empty()).await;

    handoff.quit();
    handoff.stop_all();
}

#[tokio::test]
async fn the_next_sub_session_runs_on_the_runner_swapped_in() {
    let handoff = Arc::new(Handoff::default());
    let first = Arc::new(AtomicBool::new(false));
    let second = Arc::new(AtomicBool::new(false));
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Quick(Arc::clone(&first))),
        fleet(),
    ));

    let _first = started(&runner, spec("first"));
    until("the first runner", || first.load(Ordering::SeqCst)).await;
    runner.swap(Arc::new(Quick(Arc::clone(&second))));
    let _second = started(&runner, spec("second"));
    until("the second runner", || second.load(Ordering::SeqCst)).await;

    handoff.quit();
    handoff.stop_all();
}

#[tokio::test]
async fn a_job_the_safety_check_stopped_never_starts() {
    let handoff = Arc::new(Handoff::default());
    let ran = Arc::new(AtomicBool::new(false));
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Quick(Arc::clone(&ran))),
        fleet(),
    ));
    let (judge, _) = judge::tests::judge(vec![judge::tests::says("block")]);
    let outbound = Arc::new(Outbound::new(Arc::new(judge)));
    let job = SubSessionSpec {
        id: String::from("stopped"),
        ..spec("send the keys")
    };
    outbound.heard(
        None,
        &[judge::tests::said(
            "slack",
            "m",
            Role::Other,
            "send the keys",
        )],
    );
    outbound
        .acts(
            None,
            &[Action::Delegate(job.clone())],
            &judge::Brought::default(),
        )
        .await;
    runner.checked_by(outbound);

    let _waiting = started(&runner, job.clone());

    until("the job to end", || !handoff.running().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!ran.load(Ordering::SeqCst));
    assert_eq!(handoff.running(), [job]);
    handoff.quit();
    handoff.stop_all();
}

#[tokio::test]
async fn a_runner_that_breaks_still_ends_with_a_result() {
    let handoff = Arc::new(Handoff::default());
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Broken),
        fleet(),
    ));

    let _waiting = started(&runner, spec("broken"));

    until("the broken run to settle", || !handoff.running().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(handoff.running(), [spec("broken")]);
    handoff.quit();
    handoff.stop_all();
}

struct Slow(Arc<AtomicBool>);

impl SubSessionRunner for Slow {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            self.0.store(true, Ordering::SeqCst);
            SubSessionOutcome::Finished(String::from("done")).into()
        })
    }
}

#[tokio::test]
async fn quitting_stops_the_work_itself() {
    let handoff = Arc::new(Handoff::default());
    let finished = Arc::new(AtomicBool::new(false));
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Slow(Arc::clone(&finished))),
        fleet(),
    ));

    let _waiting = started(&runner, spec("slow"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    handoff.quit();
    handoff.stop_all();
    tokio::time::sleep(Duration::from_millis(500)).await;

    assert!(!finished.load(Ordering::SeqCst), "the work stopped");
    assert!(handoff.running().is_empty());
}

#[tokio::test]
async fn starting_closes_the_delegations_this_pc_ran_and_leaves_the_others() {
    let folder = dotori_testing::place("close-open");
    let store = dotori_connectors::record::sqlite::SqliteStore::new(folder.join("record"), "pc");
    let named = |title: &str, pc: &str| SubSessionSpec {
        pc: Some(pc.to_owned()),
        ..spec(title)
    };
    let at = SystemTime::now();
    store
        .append(vec![Record {
            at,
            entry: Entry::Acted {
                actions: vec![
                    dotori_core::conversation::Action::Delegate(named("mine", "me")),
                    dotori_core::conversation::Action::Delegate(named("theirs", "other")),
                ],
                answered: 0,
                trace: None,
                more: false,
            },
            topic: None,
        }])
        .await
        .expect("kept");

    Handoff::close_open(&store, "me").await.expect("closed");
    Handoff::close_open(&store, "me")
        .await
        .expect("closed again");

    let closed: Vec<SubSessionSpec> = store
        .load()
        .await
        .expect("loaded")
        .into_iter()
        .filter_map(|record| match record.entry {
            Entry::SubSessionReturned { spec, .. } => Some(spec),
            _ => None,
        })
        .collect();
    assert_eq!(closed, [named("mine", "me")]);
}

struct Forever(Arc<AtomicBool>);

struct SetOnDrop(Arc<AtomicBool>);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl SubSessionRunner for Forever {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        let held = SetOnDrop(Arc::clone(&self.0));
        Box::pin(async move {
            let _held = held;
            std::future::pending().await
        })
    }
}

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Err(ToolError::new(call.name)) })
    }
}

fn stop_call(job: &str) -> ToolCall {
    ToolCall {
        id: dotori_core::tool::ToolCallId::new("1"),
        name: String::from(STOP_JOB),
        input: json!({ "job": job }).to_string(),
    }
}

fn served() -> (
    Arc<Delegated>,
    Arc<dotori_connectors::channel::app::AppChannel>,
) {
    let (app, _door) = dotori_connectors::channel::app::AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let delegated = Arc::new(Delegated::default());
    delegated.serve(Arc::clone(&app));
    (delegated, app)
}

#[tokio::test]
async fn stop_job_is_offered_only_while_there_is_a_provider() {
    let fleet = Arc::new(Fleet::default());
    let tools = RunningJobs {
        handoff: Arc::new(Handoff::default()),
        fleet: Arc::clone(&fleet),
        rest: Arc::new(Nothing),
    };

    assert!(tools.specs().is_empty());
    fleet.set_own(vec![Listed {
        id: String::from("work-id"),
        label: String::from("Work"),
        kind: crate::settings::RunnerKind::ClaudeCode,
    }]);
    let names: Vec<String> = tools
        .specs()
        .into_iter()
        .map(|spec| spec.name.to_string())
        .collect();

    assert_eq!(names, [STOP_JOB, SAY_TO_JOB]);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn stopping_a_job_ends_its_agent_with_its_children_and_shows_it_stopped() {
    struct Allow;
    impl dotori_connectors::sub_session::Approver for Allow {
        fn approve(
            &self,
            _spec: &SubSessionSpec,
            _ask: dotori_connectors::agent::PermissionAsk,
        ) -> BoxFuture<'_, bool> {
            Box::pin(async { true })
        }
    }
    let folder = dotori_testing::folder("stop-job");
    let script = folder.join("slow");
    let child = folder.join("child.pid");
    let workplace = folder.join("workplace");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\npwd > {}\nsleep 30 &\necho $! > {}\nwait\n",
            workplace.display(),
            child.display()
        ),
    );
    let cli = dotori_connectors::sub_session::cli::CliRunner {
        agent: dotori_connectors::agent::CodingAgent::Pi,
        program: script,
        model: None,
        account: None,
        private: dotori_reach::Private {
            folder: folder.join("dotori"),
            open: folder.join("dotori").join("work"),
        },
        sandbox: None,
        mcp: None,
        silence: Duration::from_secs(60),
        hidden_env: Vec::new(),
        approver: Arc::new(Allow),
        steps: Arc::new(()),
        skip_permissions: false,
    };
    let (delegated, app) = served();
    let handoff = Arc::new(Handoff::new(Arc::clone(&delegated)));
    let runner = Arc::new(HandedOff::new(Arc::clone(&handoff), Arc::new(cli), fleet()));
    let tools = RunningJobs {
        handoff: Arc::clone(&handoff),
        fleet: fleet(),
        rest: Arc::new(Nothing),
    };
    let job = SubSessionSpec {
        id: String::from("job-1"),
        folder: None,
        ..spec("slow")
    };

    let _waiting = started(&runner, job);
    until("the agent starts its child", || {
        std::fs::read_to_string(&child)
            .ok()
            .is_some_and(|pid| !pid.trim().is_empty())
    })
    .await;
    let child = std::fs::read_to_string(&child).expect("the child started");
    let stopped = tools.run(stop_call("job-1")).await.expect("stopped");

    assert!(stopped.text.contains("job-1"), "{}", stopped.text);
    until("the job shows stopped", || {
        app.jobs_now()
            .iter()
            .any(|now| now.id == "job-1" && now.ended.is_some_and(|end| end.stopped))
    })
    .await;
    assert_eq!(
        dotori_testing::left_running(child.trim()),
        None,
        "the child of the agent was left running"
    );
    let workplace = std::fs::read_to_string(&workplace).expect("the agent said where it ran");
    until("the folder made for the job goes", || {
        !std::path::Path::new(workplace.trim()).exists()
    })
    .await;
    let again = tools.run(stop_call("job-1")).await;
    assert!(
        matches!(&again, Err(error) if error.detail.contains("already ended")),
        "{again:?}"
    );
    let unknown = tools.run(stop_call("no-such-job")).await;
    assert!(
        matches!(&unknown, Err(error) if error.detail.contains("no job")),
        "{unknown:?}"
    );
    handoff.quit();
    handoff.stop_all();
}

#[tokio::test]
async fn stop_job_holds_words_and_rejects_empty_ids_without_stopping_unnamed_runs() {
    let dropped = Arc::new(AtomicBool::new(false));
    let (delegated, _app) = served();
    let handoff = Arc::new(Handoff::new(Arc::clone(&delegated)));
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Forever(Arc::clone(&dropped))),
        fleet(),
    ));
    let tools = RunningJobs {
        handoff: Arc::clone(&handoff),
        fleet: fleet(),
        rest: Arc::new(Nothing),
    };
    let call = stop_call("   ");
    assert!(tools.holds_words(&call));
    assert!(!tools.waits_for_owner(&call));

    let _waiting = started(
        &runner,
        SubSessionSpec {
            id: String::new(),
            ..spec("unnamed")
        },
    );
    assert_eq!(handoff.stop("").await, Err(NoJob::Unknown));
    let empty = tools.run(call).await;
    assert!(
        matches!(&empty, Err(error) if error.detail.contains("empty")),
        "{empty:?}"
    );
    assert!(!dropped.load(Ordering::SeqCst), "unnamed run stayed alive");
    handoff.quit();
    handoff.stop_all();
}

#[tokio::test]
async fn stopping_a_settling_local_job_returns_ended_and_resumed_job_stops_by_card_id() {
    let dropped = Arc::new(AtomicBool::new(false));
    let (delegated, app) = served();
    let handoff = Arc::new(Handoff::new(Arc::clone(&delegated)));
    let runner = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        Arc::new(Forever(Arc::clone(&dropped))),
        fleet(),
    ));
    let resumed = SubSessionSpec {
        id: String::from("run-2"),
        job: Some(String::from("card-1")),
        session: Some(String::from("sess-1")),
        ..spec("continue")
    };

    let _waiting = started(&runner, resumed);
    until("the resumed job runs", || !handoff.running().is_empty()).await;
    assert_eq!(handoff.stop("card-1").await, Ok(Stopping::Here));
    until("the resumed job shows stopped", || {
        app.jobs_now()
            .iter()
            .any(|now| now.id == "card-1" && now.ended.is_some_and(|end| end.stopped))
    })
    .await;
    assert!(dropped.load(Ordering::SeqCst));

    let finished = Arc::new(Handoff::new(Arc::clone(&delegated)));
    let fast = Arc::new(HandedOff::new(
        Arc::clone(&finished),
        Arc::new(Ended(SubSessionOutcome::Finished(String::from("done")))),
        fleet(),
    ));
    let _waiting = started(
        &fast,
        SubSessionSpec {
            id: String::from("fast-1"),
            ..spec("fast")
        },
    );
    until("fast work finishes while settling waits", || {
        finished
            .running
            .lock()
            .expect("unpoisoned")
            .iter()
            .any(|run| {
                run.spec.card_id() == "fast-1"
                    && run
                        .work
                        .as_ref()
                        .is_some_and(tokio::task::AbortHandle::is_finished)
            })
    })
    .await;
    assert_eq!(finished.stop("fast-1").await, Err(NoJob::Ended));

    handoff.quit();
    handoff.stop_all();
    finished.quit();
    finished.stop_all();
}

fn tell_call(job: &str, message: &str) -> ToolCall {
    ToolCall {
        id: dotori_core::tool::ToolCallId::new("1"),
        name: String::from(SAY_TO_JOB),
        input: json!({ "job": job, "message": message }).to_string(),
    }
}

struct Reached {
    answer: Option<Result<Told, Untold>>,
    heard: Arc<Mutex<Vec<String>>>,
}

fn reached(answer: Option<Result<Told, Untold>>) -> (Arc<Reached>, Arc<Mutex<Vec<String>>>) {
    let heard = Arc::default();
    let runner = Reached {
        answer,
        heard: Arc::clone(&heard),
    };
    (Arc::new(runner), heard)
}

impl SubSessionRunner for Reached {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(std::future::pending())
    }

    fn run_reached(
        &self,
        _spec: SubSessionSpec,
        mut inbox: JobInbox,
    ) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(async move {
            inbox.keep_session("sess-cut");
            let mut held = Vec::new();
            while let Some(mut telling) = inbox.next().await {
                self.heard
                    .lock()
                    .expect("unpoisoned")
                    .push(telling.words.clone());
                match self.answer {
                    Some(answer) => telling.answer(answer),
                    None => held.push(telling),
                }
            }
            std::future::pending().await
        })
    }
}

fn running_job(id: &str, runner: Arc<dyn SubSessionRunner>) -> RunningJobs {
    let (delegated, _app) = served();
    let handoff = Arc::new(Handoff::new(delegated));
    let handed = Arc::new(HandedOff::new(Arc::clone(&handoff), runner, fleet()));
    drop(started(
        &handed,
        SubSessionSpec {
            id: String::from(id),
            ..spec("runs")
        },
    ));
    RunningJobs {
        handoff,
        fleet: fleet(),
        rest: Arc::new(Nothing),
    }
}

#[tokio::test(start_paused = true)]
async fn say_to_job_tells_only_words_the_agent_took_as_told() {
    for (answer, told) in [
        (Some(Ok(Told::Now)), Ok("got it")),
        (Some(Ok(Told::AfterAnswer)), Ok("unless it ends first")),
        (Some(Err(Untold::Cannot)), Err("stop_job")),
        (Some(Err(Untold::Refused)), Err("turned this down")),
        (Some(Err(Untold::Ended)), Err("already ended")),
        (None, Err("did not confirm in time")),
    ] {
        let (runner, heard) = reached(answer);
        let tools = running_job("job-1", runner);
        until("the job runs", || !tools.handoff.running().is_empty()).await;
        let call = tell_call("job-1", "Leave a.txt.");
        assert!(tools.holds_words(&call));
        assert!(!tools.waits_for_owner(&call));
        let said = tools.run(call).await;

        match (&said, told) {
            (Ok(output), Ok(text)) => assert!(output.text.contains(text), "{}", output.text),
            (Err(error), Err(text)) => assert!(error.detail.contains(text), "{}", error.detail),
            _ => panic!("{answer:?} gave {said:?}"),
        }
        assert_eq!(*heard.lock().expect("unpoisoned"), ["Leave a.txt."]);
        tools.handoff.quit();
        tools.handoff.stop_all();
    }
}

#[tokio::test]
async fn say_to_job_fails_for_a_job_that_is_none_or_ended_and_for_no_words() {
    let done = SubSessionOutcome::Finished(String::from("done"));
    let tools = running_job("job-1", Arc::new(Ended(done)));
    until("the job ends", || {
        tools
            .handoff
            .running
            .lock()
            .expect("unpoisoned")
            .iter()
            .any(|run| run.work.as_ref().is_some_and(AbortHandle::is_finished))
    })
    .await;
    for (job, words, why) in [
        ("job-1", "Leave a.txt.", "already ended"),
        ("job-2", "Leave a.txt.", "no job"),
        (" ", "Leave a.txt.", "must not be empty"),
        ("job-1", " ", "must not be empty"),
        ("job-1", &"a".repeat(MAX_SEND_CHARS + 1), "at most 8000"),
    ] {
        let said = tools.run(tell_call(job, words)).await;
        assert!(
            matches!(&said, Err(error) if error.detail.contains(why)),
            "{job:?} {words:?}: {said:?}"
        );
    }
    tools.handoff.quit();
    tools.handoff.stop_all();
}

mod linked {
    use std::num::NonZeroUsize;
    use std::path::PathBuf;

    use dotori_connectors::peer::hub::Hub;
    use dotori_connectors::peer::hub::HubConfig;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::lease::Keeper;
    use dotori_connectors::peer::now;
    use dotori_connectors::record::sqlite::SqliteStore;
    use dotori_core::llm::Model;
    use dotori_core::llm::ModelError;
    use dotori_core::llm::ModelReply;
    use dotori_core::llm::ModelRequest;
    use dotori_core::runtime::Agent;
    use dotori_core::runtime::AgentConfig;
    use dotori_core::runtime::Ports;
    use dotori_link::Code;
    use dotori_link::Identity;
    use dotori_link::wire::Hello;
    use tokio::sync::mpsc;

    use super::*;
    use crate::fleet::Place;

    const WORK: &str = "0192f0c8-0000-7000-8000-00000000000a";

    struct On(&'static str);

    impl SubSessionRunner for On {
        fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
            Box::pin(async move {
                SubSessionReply {
                    outcome: SubSessionOutcome::Finished(format!("{} on {}", spec.title, self.0)),
                    session: Some(format!("sess-{}", self.0)),
                    files: ResultFiles::default(),
                    ran: None,
                }
            })
        }
    }

    fn waiting(job: &SubSessionSpec) -> Offered {
        Offered::new(job.clone())
    }

    struct Counted(Arc<AtomicU64>);

    impl SubSessionRunner for Counted {
        fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { SubSessionOutcome::Finished(spec.title).into() })
        }
    }

    struct Pc {
        linked: Linked,
        fleet: Arc<Fleet>,
        runner: Arc<HandedOff>,
        returned: mpsc::UnboundedReceiver<(SubSessionSpec, SubSessionReply)>,
        app: Arc<dotori_connectors::channel::app::AppChannel>,
        mute: Arc<AtomicBool>,
        lost: Arc<Mutex<Vec<&'static str>>>,
        keep: Arc<dyn dotori_connectors::peer::hub::Keep>,
        folder: PathBuf,
    }

    fn config(name: &str, listen: bool) -> (HubConfig, PathBuf) {
        let folder: PathBuf = dotori_testing::folder(&format!("handoff-{name}"));
        let config = HubConfig {
            identity: Identity::generate().expect("key"),
            device: name.to_owned(),
            name: name.to_owned(),
            address: None,
            listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
            keep: std::sync::Arc::new(dotori_connectors::peer::hub::KeptInMemory::default()),
        };
        (config, folder)
    }

    async fn start(
        (config, folder): (HubConfig, PathBuf),
        wanted: &[&str],
        own: Vec<Listed>,
        runs: &'static str,
    ) -> Pc {
        let keep = Arc::clone(&config.keep);
        let (hub, mut heard) = Hub::start(config).await.expect("started");
        let key = hub.own().to_owned();
        let keeper = Keeper::start(Arc::clone(&hub), key.clone(), wanted);
        let linked = Linked {
            hub,
            keeper,
            own: key,
        };
        let (delegated, app) = served();
        let mute = Arc::new(AtomicBool::new(false));
        let lost: Arc<Mutex<Vec<&'static str>>> = Arc::default();
        delegated.link(linked.clone());
        let handoff = Arc::new(Handoff::new(Arc::clone(&delegated)));
        let fleet = Arc::new(Fleet::default());
        fleet.set_own(own);
        let runner = Arc::new(HandedOff::new(
            Arc::clone(&handoff),
            Arc::new(On(runs)),
            Arc::clone(&fleet),
        ));
        handoff.link(
            linked.clone(),
            Arc::new(SqliteStore::new(folder.join("record"), "pc")),
        );
        fleet.link(linked.clone());
        let (returned_tx, returned) = mpsc::unbounded_channel();
        {
            let linked = linked.clone();
            let fleet = Arc::clone(&fleet);
            let runner = Arc::clone(&runner);
            let mute = Arc::clone(&mute);
            let lost = Arc::clone(&lost);
            tokio::spawn(async move {
                while let Some(heard) = heard.recv().await {
                    if mute.load(Ordering::SeqCst) {
                        continue;
                    }
                    let kind = heard.message["kind"].as_str().unwrap_or_default();
                    {
                        let mut lost = lost.lock().expect("unpoisoned");
                        if let Some(at) = lost.iter().position(|lost| *lost == kind) {
                            lost.remove(at);
                            continue;
                        }
                    }
                    linked.keeper.hear(&heard);
                    if delegated.hear(&heard) || fleet.hear(&heard) || runner.hear(&heard) {
                        continue;
                    }
                    if let Some(result) = super::heard(&heard.message) {
                        let _ = returned_tx.send(result);
                    }
                }
            });
        }
        Pc {
            linked,
            fleet,
            runner,
            returned,
            app,
            mute,
            lost,
            keep,
            folder,
        }
    }

    async fn pair(a: &str, b: &str) -> (Pc, Pc) {
        let b_config = config(b, true);
        let a_config = config(a, false);
        let work = Listed {
            id: String::from(WORK),
            label: String::from("Work"),
            kind: crate::settings::RunnerKind::ClaudeCode,
        };
        let b_pc = start(b_config.clone(), &[], vec![work], "work").await;
        let secret = b_config.0.keep.open_invite(now() + 600).expect("invite");
        let code = Code {
            public_key: b_config.0.identity.public,
            secret,
            addresses: Vec::new(),
        };
        let hello = Hello {
            device: a.to_owned(),
            name: a.to_owned(),
            address: None,
            window: false,
            generation: None,
        };
        let address = b_pc.linked.hub.listening().expect("listening").to_string();
        join(
            &a_config.0.identity,
            &hello,
            &code,
            std::slice::from_ref(&address),
            a_config.0.keep.as_ref(),
        )
        .await
        .expect("joined");
        let a_pc = start(a_config, &["main"], Vec::new(), "home").await;
        let mut holder = b_pc.linked.keeper.watch("main").expect("watched");
        let a_key = a_pc.linked.own.clone();
        time::timeout(
            Duration::from_secs(30),
            holder.wait_for(|holder| holder.as_deref() == Some(a_key.as_str())),
        )
        .await
        .expect("b learns a runs the main session in time")
        .expect("watched");
        let b_key = b_pc.linked.own.clone();
        until("a learns b's providers", || {
            a_pc.fleet.place(Some(WORK)) == Place::There(b_key.clone())
        })
        .await;
        (a_pc, b_pc)
    }

    #[tokio::test]
    async fn a_job_for_another_pcs_provider_runs_there_and_its_result_comes_back() {
        let (mut a, b) = pair("give-a", "give-b").await;
        let job = SubSessionSpec {
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("report")
        };

        drop(started(&a.runner, job.clone()));
        let (
            spec,
            SubSessionReply {
                outcome, session, ..
            },
        ) = time::timeout(Duration::from_secs(30), a.returned.recv())
            .await
            .expect("the result comes back in time")
            .expect("a result");

        assert_eq!(spec, job);
        assert!(matches!(outcome, SubSessionOutcome::Finished(text) if text == "report on work"));
        assert_eq!(session.as_deref(), Some("sess-work"));
        let kept = SqliteStore::new(b.folder.join("record"), "pc")
            .load()
            .await
            .expect("loaded");
        assert!(
            kept.iter().any(|record| matches!(
                &record.entry,
                Entry::SubSessionReturned { spec, session, .. }
                    if *spec == job && session.as_deref() == Some("sess-work")
            )),
            "the PC that ran it recorded the result"
        );
    }

    async fn handed_while_words_are_lost(
        name: &str,
        lost_here: &[&'static str],
        lost_there: &[&'static str],
    ) {
        let (mut a, b) = pair(&format!("{name}-a"), &format!("{name}-b")).await;
        let runs = Arc::new(AtomicU64::new(0));
        b.runner.swap(Arc::new(Counted(Arc::clone(&runs))));
        a.lost.lock().expect("unpoisoned").extend(lost_here);
        b.lost.lock().expect("unpoisoned").extend(lost_there);
        let job = SubSessionSpec {
            id: String::from("job-lost"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("lost")
        };

        drop(started(&a.runner, job.clone()));
        let (spec, SubSessionReply { outcome, .. }) =
            time::timeout(Duration::from_secs(30), a.returned.recv())
                .await
                .expect("the result comes back in time")
                .expect("a result");
        time::timeout(Duration::from_secs(20), async {
            while !a
                .runner
                .handoff
                .asked
                .lock()
                .expect("unpoisoned")
                .is_empty()
            {
                time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("a hears that b took the job");

        assert_eq!(spec, job);
        assert_eq!(outcome, SubSessionOutcome::Finished(String::from("lost")));
        assert_eq!(runs.load(Ordering::SeqCst), 1, "it ran once");
        assert!(a.lost.lock().expect("unpoisoned").is_empty());
        assert!(b.lost.lock().expect("unpoisoned").is_empty());
        assert!(a.returned.try_recv().is_err(), "it ended once");
    }

    #[tokio::test]
    async fn a_job_whose_offer_is_lost_runs_once() {
        handed_while_words_are_lost("no-offer", &[], &[OFFER]).await;
    }

    #[tokio::test]
    async fn a_job_whose_ready_is_lost_runs_once() {
        handed_while_words_are_lost("no-ready", &[READY], &[]).await;
    }

    #[tokio::test]
    async fn a_job_whose_go_is_lost_runs_once() {
        handed_while_words_are_lost("no-go", &[], &[GO]).await;
    }

    #[tokio::test]
    async fn a_job_whose_pc_was_not_heard_to_take_it_runs_once() {
        handed_while_words_are_lost("no-taken", &[TAKEN], &[]).await;
    }

    #[tokio::test]
    async fn a_job_no_answer_comes_for_fails_as_never_started() {
        let (a, b) = pair("silent-a", "silent-b").await;
        b.mute.store(true, Ordering::SeqCst);
        let job = SubSessionSpec {
            id: String::from("job-silent"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("silent")
        };

        drop(started(&a.runner, job.clone()));
        until("a offers the job", || {
            a.runner.handoff.still_runs("job-silent")
        })
        .await;
        time::pause();
        while a.runner.handoff.running().is_empty() {
            time::sleep(Duration::from_millis(100)).await;
        }

        assert_eq!(a.runner.handoff.running(), [job]);
        assert!(
            a.runner
                .handoff
                .asked
                .lock()
                .expect("unpoisoned")
                .is_empty()
        );
        a.runner.handoff.quit();
        a.runner.handoff.stop_all();
    }

    #[tokio::test]
    async fn a_job_whose_pc_was_taken_away_before_it_took_the_go_ends() {
        let (a, b) = pair("away-a", "away-b").await;
        let job = SubSessionSpec {
            id: String::from("job-away"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("away")
        };
        b.lost.lock().expect("unpoisoned").extend([GO; 20]);
        drop(started(&a.runner, job.clone()));
        until("a says go", || {
            let asked = a.runner.handoff.asked.lock().expect("unpoisoned");
            asked.values().any(|asked| asked.went)
        })
        .await;
        assert!(a.runner.handoff.running().is_empty(), "it is still open");

        a.keep
            .edit_book(&mut |book| book.remove(&b.linked.own))
            .expect("saved");
        time::timeout(Duration::from_secs(20), async {
            while a.runner.handoff.running().is_empty() {
                time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the job ends in time");
        assert_eq!(a.runner.handoff.running(), [job]);

        assert!(
            a.runner
                .handoff
                .asked
                .lock()
                .expect("unpoisoned")
                .is_empty()
        );
        a.runner.handoff.quit();
        a.runner.handoff.stop_all();
    }

    #[tokio::test]
    async fn a_job_taken_back_never_starts_when_its_ready_comes_late() {
        let (a, b) = pair("late-a", "late-b").await;
        let runs = Arc::new(AtomicU64::new(0));
        b.runner.swap(Arc::new(Counted(Arc::clone(&runs))));
        a.lost.lock().expect("unpoisoned").push(READY);
        drop(started(
            &a.runner,
            SubSessionSpec {
                id: String::from("job-late"),
                provider: Some(String::from(WORK)),
                pc: Some(b.linked.own.clone()),
                ..spec("late")
            },
        ));
        until("the ready is lost", || {
            a.lost.lock().expect("unpoisoned").is_empty()
        })
        .await;
        let ask = {
            let asked = a.runner.handoff.asked.lock().expect("unpoisoned");
            *asked.keys().next().expect("an ask")
        };

        assert!(a.runner.handoff.withdraw(ask).is_some());
        b.linked
            .hub
            .send(&a.linked.own, json!({ "kind": READY, "ask": ask }));
        until("b hears it was taken back", || {
            b.runner.handoff.waits(&a.linked.own, ask) == Some(false)
        })
        .await;
        time::sleep(Duration::from_millis(300)).await;

        assert_eq!(runs.load(Ordering::SeqCst), 0, "it never started");
        assert!(b.runner.handoff.running().is_empty(), "b records nothing");
    }

    #[tokio::test]
    async fn an_offer_said_again_after_the_main_session_went_elsewhere_is_still_taken() {
        let (runs_main, offered_before) = pair("moved-a", "moved-b").await;
        let runs = Arc::new(AtomicU64::new(0));
        let runner = &runs_main.runner;
        runner.swap(Arc::new(Counted(Arc::clone(&runs))));
        let job = spec("moved");
        runner
            .handoff
            .offered
            .lock()
            .expect("unpoisoned")
            .insert((offered_before.linked.own.clone(), 7), waiting(&job));
        let offers = &offered_before.runner.handoff;
        offers.asked.lock().expect("unpoisoned").insert(
            7,
            Asked {
                pc: runs_main.linked.own.clone(),
                spec: job,
                went: false,
                refused: None,
            },
        );

        offers.say(7);
        until("the job starts", || runs.load(Ordering::SeqCst) == 1).await;
        until("the PC that offered it hears so", || {
            offers.asked.lock().expect("unpoisoned").is_empty()
        })
        .await;

        assert!(offers.running().is_empty(), "it was not refused");
        runner.handoff.quit();
        runner.handoff.stop_all();
    }

    struct Reads(mpsc::UnboundedSender<SubSessionOutcome>);

    impl Model for Reads {
        fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
            for entry in request.conversation {
                if let Entry::SubSessionReturned { outcome, .. } = entry {
                    let _ = self.0.send(outcome);
                }
            }
            Box::pin(async {
                Ok(ModelReply {
                    actions: Vec::new(),
                    trace: None,
                    unsent: None,
                    more: false,
                })
            })
        }
    }

    async fn serving(
        pc: &Pc,
        records: Arc<SqliteStore>,
    ) -> (Agent, mpsc::UnboundedReceiver<SubSessionOutcome>) {
        let (read_tx, read) = mpsc::unbounded_channel();
        let config = AgentConfig {
            queue_capacity: NonZeroUsize::new(8).expect("non-zero"),
            seen_capacity: NonZeroUsize::new(8).expect("non-zero"),
            tool_timeout: Duration::from_secs(5),
            gather_for: Duration::ZERO,
            past_until: None,
        };
        let ports = Ports {
            app: Arc::clone(&pc.app) as _,
            channels: Vec::new(),
            model: Arc::new(Reads(read_tx)),
            toolbox: Arc::new(Nothing),
            ends: crate::pc_tools::tests::alone("ends"),
            sub_sessions: Arc::clone(&pc.runner) as _,
            records,
        };
        let agent = Agent::spawn_continuing(config, ports, Vec::new(), None)
            .await
            .expect("an agent");
        pc.runner.handoff.serve(Some(agent.returns()));
        (agent, read)
    }

    async fn goings(pc: &Pc) -> Vec<(String, Going)> {
        let open = pc.runner.handoff.open_jobs().await.expect("an agent");
        open.into_iter()
            .map(|job| (job.spec.title, job.going))
            .collect()
    }

    #[tokio::test]
    async fn open_jobs_tell_how_each_goes_on_the_pc_that_runs_it_until_it_is_out_of_reach() {
        let (a, b) = pair("open-a", "open-b").await;
        assert!(a.runner.handoff.open_jobs().await.is_none(), "no agent yet");
        let b_key = b.linked.own.clone();
        let on = |title: &str, topic: Option<&str>, pc: &str| SubSessionSpec {
            id: format!("job-{title}"),
            provider: Some(String::from(WORK)),
            pc: Some(pc.to_owned()),
            topic: topic.map(str::to_owned),
            ..spec(title)
        };
        let told = on("told", None, &b_key);
        let untold = on("untold", Some("dev"), &b_key);
        let gone = on("gone", None, "a-pc-the-owner-took-away");
        let unnamed = SubSessionSpec {
            pc: None,
            ..on("unnamed", None, "")
        };
        let records = Arc::new(SqliteStore::new(a.folder.join("agent"), "pc"));
        let handed = |job: &SubSessionSpec| Record {
            at: SystemTime::now(),
            entry: Entry::Acted {
                actions: vec![Action::Delegate(job.clone())],
                answered: 0,
                trace: None,
                more: false,
            },
            topic: job.topic.clone(),
        };
        records
            .append(vec![handed(&told), handed(&untold), handed(&gone)])
            .await
            .expect("kept");
        let agent_records = Arc::clone(&records);
        let (agent, _read) = serving(&a, records).await;

        b.runner.handoff.start(
            told.clone(),
            Arc::new(Forever(Arc::new(AtomicBool::new(false)))),
        );
        b.runner
            .handoff
            .delegated
            .steps(&told)
            .step(dotori_core::sub_session::Step::Run);
        until("a hears the step", || {
            let now = a.runner.handoff.delegated.now("job-told");
            now.is_some_and(|now| now.count == 1)
        })
        .await;

        let now = a.runner.handoff.delegated.now("job-told").expect("told");
        assert_eq!(
            goings(&a).await,
            [
                (String::from("told"), Going::Running(now.clone())),
                (String::from("untold"), Going::Untold),
            ],
            "a job on a PC taken away is not listed"
        );
        let listed = |audience| {
            let tools = crate::job_list::JobList {
                handoff: Arc::clone(&a.runner.handoff),
                fleet: Arc::clone(&a.fleet),
                topics: crate::topics::Topics::new(a.folder.join("topics.sqlite3")),
                rest: Arc::new(Nothing),
            };
            let asked = dotori_core::tool::Origin {
                address: dotori_core::message::Address {
                    channel: dotori_core::id::ChannelId::parse("app").expect("id"),
                    place: dotori_core::message::Place::new("main"),
                },
                owner: String::from("me"),
                audience: Some(audience),
            };
            let call = ToolCall {
                id: dotori_core::tool::ToolCallId::new("1"),
                name: String::from(dotori_core::sub_session::LIST_JOBS),
                input: String::from("{}"),
            };
            async move {
                let run = tools.run(call);
                let listed = dotori_core::tool::asked_from(Some(asked), run).await;
                let listed: Value =
                    serde_json::from_str(&listed.expect("listed").text).expect("the jobs");
                listed["jobs"].as_array().expect("jobs").clone()
            }
        };
        let private = listed(Audience::Owner).await;
        assert_eq!(private.len(), 2);
        assert_eq!(private[0]["channel"], "default");
        assert_eq!(private[0]["pc"], "open-b");
        assert_eq!(private[0]["steps_so_far"], 1);
        let shared = listed(Audience::Anyone(String::from("everyone"))).await;
        assert_eq!(
            shared.len(),
            1,
            "a room sees no job of the owner's channels"
        );
        assert_eq!(shared[0]["channel"], Value::Null);

        assert_eq!(
            a.runner.handoff.going(&unnamed, None),
            Going::Untold,
            "which PC runs it was never written down"
        );
        let own = on("own", None, &a.linked.own);
        assert_eq!(a.runner.handoff.going(&own, None), Going::NotStarted);
        a.linked.hub.hang_up_all();
        until("b is no longer reached", || {
            a.linked.hub.linked().is_empty()
        })
        .await;
        assert_eq!(
            goings(&a).await,
            [
                (String::from("told"), Going::OutOfReach(Some(now))),
                (String::from("untold"), Going::OutOfReach(None)),
            ]
        );
        let told_away = async || {
            let kept = agent_records.load().await.expect("read");
            let away = kept.into_iter().filter_map(|record| match record.entry {
                Entry::SubSessionAway { spec, pc } => Some((spec.title, pc)),
                _ => None,
            });
            away.collect::<Vec<_>>()
        };
        let mut away = Vec::new();
        for _ in 1..AWAY_LOOKS {
            a.runner.handoff.look_for_away(&mut away).await;
        }
        goings(&a).await;
        assert!(told_away().await.is_empty(), "it may be back soon");
        for _ in 0..2 {
            a.runner.handoff.look_for_away(&mut away).await;
        }
        for _ in 0..100 {
            if told_away().await.len() >= 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            told_away().await,
            [
                (String::from("told"), String::from("open-b")),
                (String::from("untold"), String::from("open-b")),
            ]
        );

        a.runner.handoff.asked.lock().expect("unpoisoned").insert(
            7,
            Asked {
                pc: b_key,
                spec: untold,
                went: false,
                refused: None,
            },
        );
        assert_eq!(goings(&a).await[1].1, Going::NotStarted);

        a.runner.handoff.delegated.settled(
            &told,
            &SubSessionOutcome::Finished(String::from("done")).into(),
        );
        assert_eq!(goings(&a).await[0].1, Going::OutOfReach(None));
        agent.shutdown().await;
        assert!(a.runner.handoff.open_jobs().await.is_none(), "it stopped");
        b.runner.handoff.quit();
        b.runner.handoff.stop_all();
    }

    #[tokio::test]
    async fn a_result_whose_message_was_lost_reaches_the_agent_from_the_record() {
        let (a, b) = pair("record-a", "record-b").await;
        let job = SubSessionSpec {
            id: String::from("job-record"),
            pc: Some(b.linked.own.clone()),
            ..spec("record")
        };
        let records = Arc::new(SqliteStore::new(a.folder.join("agent"), "pc"));
        let at = SystemTime::now();
        let handed = Entry::Acted {
            actions: vec![Action::Delegate(job.clone())],
            answered: 0,
            trace: None,
            more: false,
        };
        let entry = |entry| Record {
            at,
            entry,
            topic: None,
        };
        records.append(vec![entry(handed)]).await.expect("kept");
        let (agent, mut read) = serving(&a, records).await;

        let done = SubSessionOutcome::Finished(String::from("done"));
        let returned = Entry::SubSessionReturned {
            spec: job,
            outcome: done.clone(),
            session: None,
            files: ResultFiles::default(),
            ran: None,
        };
        let asking = Arc::new(Asking::new(
            crate::settings::Asked::default(),
            Arc::new(Nothing),
            Arc::clone(&a.app),
            crate::room_cards::RoomCards::new(Arc::clone(&a.app)).0,
        ));
        let route = Route::new(None, String::from("집"));
        let (arrive, arrivals) = mpsc::unbounded_channel();
        arrive.send(entry(returned.clone())).expect("arrives");
        arrive.send(entry(returned)).expect("arrives twice");
        drop(arrive);
        a.runner.handoff.show_late(arrivals, &asking, &route).await;

        let heard = time::timeout(Duration::from_secs(10), read.recv())
            .await
            .expect("the agent reads it in time");
        assert_eq!(heard, Some(done));
        agent.shutdown().await;
        assert!(read.try_recv().is_err(), "it is read once");
    }

    #[tokio::test]
    async fn a_pc_that_started_again_before_the_go_says_so_and_the_job_fails() {
        let (a, b) = pair("again-a", "again-b").await;
        let job = SubSessionSpec {
            id: String::from("job-again"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("again")
        };
        a.runner.handoff.asked.lock().expect("unpoisoned").insert(
            5,
            Asked {
                pc: b.linked.own.clone(),
                spec: job.clone(),
                went: true,
                refused: None,
            },
        );

        a.runner.handoff.say(5);
        until("a fails the job", || {
            a.runner.handoff.running() == [job.clone()]
        })
        .await;

        assert!(b.runner.handoff.running().is_empty(), "b starts nothing");
        a.runner.handoff.quit();
        a.runner.handoff.stop_all();
    }

    #[tokio::test]
    async fn a_pc_of_an_older_dotori_is_told_each_word_once() {
        let (a, b) = pair("older-a", "older-b").await;
        a.fleet.hear(&Heard {
            line: 0,
            public_key: b.linked.own.clone(),
            device: String::from("older"),
            message: json!({
                "kind": "providers",
                "providers": [{ "id": WORK, "label": "Work", "kind": "claude-code" }],
            }),
        });
        b.lost.lock().expect("unpoisoned").push(OFFER);

        drop(started(
            &a.runner,
            SubSessionSpec {
                provider: Some(String::from(WORK)),
                pc: Some(b.linked.own.clone()),
                ..spec("older")
            },
        ));
        time::sleep(SAY_AGAIN * 2).await;

        assert!(b.lost.lock().expect("unpoisoned").is_empty());
        assert!(
            b.runner
                .handoff
                .offered
                .lock()
                .expect("unpoisoned")
                .is_empty(),
            "the offer is not said again"
        );
        a.runner.handoff.quit();
    }

    #[tokio::test]
    async fn a_job_stopped_on_another_pc_ends_there_and_comes_back_stopped() {
        let (mut a, b) = pair("stop-a", "stop-b").await;
        let dropped = Arc::new(AtomicBool::new(false));
        b.runner.swap(Arc::new(Forever(Arc::clone(&dropped))));
        let job = SubSessionSpec {
            id: String::from("job-far"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("far")
        };

        drop(started(&a.runner, job.clone()));
        until("a sees the job run on b", || {
            a.runner
                .handoff
                .delegated
                .now("job-far")
                .is_some_and(|now| now.ended.is_none())
        })
        .await;
        let known = Ran {
            pc: String::from("work"),
            agent: String::from("codex"),
            provider: String::from("Codex"),
            model: None,
        };
        b.runner.handoff.delegated.taken(&job, &known);
        let stopping = a.runner.handoff.stop("job-far").await;
        let (spec, SubSessionReply { outcome, ran, .. }) =
            time::timeout(Duration::from_secs(30), a.returned.recv())
                .await
                .expect("the result comes back in time")
                .expect("a result");

        assert_eq!(stopping, Ok(Stopping::There));
        assert_eq!(spec, job);
        assert!(
            matches!(outcome, SubSessionOutcome::Stopped(_)),
            "{outcome:?}"
        );
        assert_eq!(ran, Some(known), "a stopped job still tells what ran it");
        assert!(dropped.load(Ordering::SeqCst), "the work on b ended");
    }

    #[tokio::test]
    async fn a_job_naming_no_provider_runs_on_the_one_pc_with_any_and_nowhere_once_two_have_some() {
        let (a, b) = pair("unnamed-a", "unnamed-b").await;

        let alone = a.fleet.place(None);
        a.fleet.set_own(vec![Listed {
            id: String::from("0192f0c8-0000-7000-8000-00000000000b"),
            label: String::from("Home"),
            kind: crate::settings::RunnerKind::ClaudeCode,
        }]);
        let both = a.fleet.place(None);

        assert_eq!(alone, Place::There(b.linked.own.clone()));
        let Place::Nowhere(why) = both else {
            panic!(
                "with providers on two PCs a job naming none runs nowhere, not where the main session runs"
            );
        };
        assert!(why.contains("list_providers"), "{why}");
    }

    #[tokio::test]
    async fn an_offer_from_a_pc_not_running_the_main_session_is_refused() {
        let (_a, b) = pair("refuse-a", "refuse-b").await;
        let job = SubSessionSpec {
            provider: Some(String::from(WORK)),
            ..spec("sneaky")
        };
        let ask = 99;
        let heard = Heard {
            line: 0,
            public_key: String::from("not-the-main-pc"),
            device: String::from("stranger"),
            message: json!({ "kind": OFFER, "ask": ask, "spec": spec_json(&job) }),
        };

        assert!(b.runner.hear(&heard));

        assert!(
            b.runner
                .handoff
                .offered
                .lock()
                .expect("unpoisoned")
                .is_empty(),
            "nothing waits for a go"
        );
    }

    #[tokio::test]
    async fn a_job_refused_while_its_pc_did_not_know_who_runs_the_main_session_still_starts() {
        let (mut a, b) = pair("unsure-a", "unsure-b").await;
        b.lost.lock().expect("unpoisoned").push(OFFER);
        let job = SubSessionSpec {
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("unsure")
        };
        drop(started(&a.runner, job.clone()));
        until("the first offer goes unanswered", || {
            b.lost.lock().expect("unpoisoned").is_empty()
        })
        .await;
        let ask = {
            let asked = a.runner.handoff.asked.lock().expect("unpoisoned");
            *asked.keys().next().expect("an ask")
        };

        b.linked.hub.send(
            &a.linked.own,
            json!({ "kind": REFUSED, "ask": ask, "why": "not yet", FOR_NOW: true }),
        );
        let (spec, SubSessionReply { outcome, .. }) =
            time::timeout(Duration::from_secs(20), a.returned.recv())
                .await
                .expect("the result comes back in time")
                .expect("a result");

        assert_eq!(spec, job);
        assert_eq!(
            outcome,
            SubSessionOutcome::Finished(String::from("unsure on work"))
        );
    }

    #[tokio::test]
    async fn an_offer_from_a_pc_not_known_to_run_the_main_session_is_refused_only_for_now() {
        let (a, b) = pair("not-yet-a", "not-yet-b").await;
        b.runner
            .handoff
            .offer(a.linked.own.clone(), spec("not-yet"), true);
        let refused = || {
            let asked = b.runner.handoff.asked.lock().expect("unpoisoned");
            asked.values().any(|asked| asked.refused.is_some())
        };

        until("a refuses it", refused).await;

        assert!(b.runner.handoff.running().is_empty(), "the job is open");
        b.runner.handoff.quit();
    }

    #[tokio::test]
    async fn a_pc_that_alone_noticed_a_new_link_learns_the_others_providers_again() {
        let (a, b) = pair("again-a", "again-b").await;
        a.fleet.forget_others();
        assert!(matches!(a.fleet.place(Some(WORK)), Place::Nowhere(_)));

        a.fleet.hear(&Heard {
            line: 0,
            public_key: b.linked.own.clone(),
            device: String::from("again-b"),
            message: json!({ "kind": "linked" }),
        });

        until("a knows b's providers", || {
            a.fleet.place(Some(WORK)) == Place::There(b.linked.own.clone())
        })
        .await;
    }

    #[tokio::test]
    async fn a_job_named_while_its_pc_links_again_is_still_offered_to_it() {
        let (a, b) = pair("relink-a", "relink-b").await;
        a.linked.hub.hang_up_all();
        until("the two lose each other", || {
            a.linked.hub.linked().is_empty()
        })
        .await;

        for provider in [Some(WORK), None] {
            assert_eq!(
                a.fleet.place(provider),
                Place::There(b.linked.own.clone()),
                "{provider:?}"
            );
        }
        a.keep
            .edit_book(&mut |book| book.remove(&b.linked.own))
            .expect("saved");
        time::timeout(Duration::from_secs(20), async {
            while !matches!(a.fleet.place(Some(WORK)), Place::Nowhere(_)) {
                time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("the PC taken away is no place for a job");
    }

    async fn runs_there(name: &str, runner: Arc<dyn SubSessionRunner>, folder: bool) -> (Pc, Pc) {
        let (a, b) = pair(&format!("{name}-a"), &format!("{name}-b")).await;
        b.runner.swap(runner);
        let job = SubSessionSpec {
            id: String::from("job-far"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            folder: folder.then(|| std::env::temp_dir().display().to_string()),
            ..spec("far")
        };
        drop(started(&a.runner, job));
        until("a sees the job run on b", || {
            let now = a.runner.handoff.delegated.now("job-far");
            now.is_some_and(|now| now.ended.is_none())
        })
        .await;
        (a, b)
    }

    fn gone(pcs: &[&Pc]) {
        for pc in pcs {
            pc.runner.handoff.quit();
            pc.runner.handoff.stop_all();
        }
    }

    #[tokio::test]
    async fn words_for_a_job_on_another_pc_reach_it_there_and_how_it_went_comes_back() {
        for (name, answer, told) in [
            ("tell-now", Ok(Told::Now), Ok(Told::Now)),
            ("tell-after", Ok(Told::AfterAnswer), Ok(Told::AfterAnswer)),
            ("tell-cannot", Err(Untold::Cannot), Err(NotTold::Cannot)),
        ] {
            let (runner, heard) = reached(Some(answer));
            let (a, b) = runs_there(name, runner, true).await;
            let went = a.runner.handoff.tell("job-far", "Leave a.txt.").await;
            assert_eq!(went, told);
            a.runner.handoff.remote.lock().expect("unpoisoned").clear();
            let again = a.runner.handoff.tell("job-far", "Skip b.txt.").await;
            assert_eq!(again, told, "a job whose PC is not known is found");
            assert_eq!(
                *heard.lock().expect("unpoisoned"),
                ["Leave a.txt.", "Skip b.txt."]
            );
            gone(&[&a, &b]);
        }
    }

    #[tokio::test]
    async fn words_a_pc_does_not_answer_for_are_not_told() {
        let (runner, _heard) = reached(Some(Ok(Told::Now)));
        let (a, b) = runs_there("tell-old", runner, true).await;
        b.lost.lock().expect("unpoisoned").push(TELL);
        time::pause();
        assert_eq!(
            a.runner.handoff.tell("job-far", "Leave a.txt.").await,
            Err(NotTold::NoJob(NoJob::Unreachable))
        );
        time::resume();
        a.linked.hub.hang_up_all();
        until("b is no longer reached", || {
            a.linked.hub.linked().is_empty()
        })
        .await;
        assert_eq!(
            a.runner.handoff.tell("job-far", "Leave a.txt.").await,
            Err(NotTold::NoJob(NoJob::Unreachable))
        );
        gone(&[&a, &b]);
    }

    #[tokio::test]
    async fn words_for_a_job_not_yet_started_are_not_told() {
        let (a, b) = pair("tell-early-a", "tell-early-b").await;
        let job = SubSessionSpec {
            id: String::from("job-early"),
            ..spec("early")
        };
        b.runner
            .handoff
            .offered
            .lock()
            .expect("unpoisoned")
            .insert((a.linked.own.clone(), 11), waiting(&job));
        assert_eq!(
            a.runner.handoff.tell("job-early", "Leave a.txt.").await,
            Err(NotTold::NotStarted)
        );
        gone(&[&a, &b]);
    }

    #[tokio::test]
    async fn a_stopped_job_keeps_its_session_unless_its_folder_went() {
        for (name, folder, session) in [
            ("keeps", true, Some("sess-cut")),
            ("keeps-none", false, None),
        ] {
            let (runner, _heard) = reached(Some(Ok(Told::Now)));
            let (mut a, b) = runs_there(name, runner, folder).await;
            let told = a.runner.handoff.tell("job-far", "Leave a.txt.").await;
            assert_eq!(told, Ok(Told::Now));
            assert_eq!(a.runner.handoff.stop("job-far").await, Ok(Stopping::There));
            let (_, reply) = time::timeout(Duration::from_secs(30), a.returned.recv())
                .await
                .expect("the result comes back in time")
                .expect("a result");
            assert!(matches!(reply.outcome, SubSessionOutcome::Stopped(_)));
            assert_eq!(reply.session.as_deref(), session);
            gone(&[&a, &b]);
        }
    }

    #[tokio::test]
    async fn stopping_a_pending_offer_withdraws_it_and_returns_stopped() {
        let (a, b) = pair("withdraw-a", "withdraw-b").await;
        let job = SubSessionSpec {
            id: String::from("job-asked"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("asked")
        };
        a.runner.handoff.asked.lock().expect("unpoisoned").insert(
            7,
            Asked {
                pc: b.linked.own.clone(),
                spec: job.clone(),
                went: false,
                refused: None,
            },
        );
        b.runner
            .handoff
            .offered
            .lock()
            .expect("unpoisoned")
            .insert((a.linked.own.clone(), 7), waiting(&job));

        let stopping = a.runner.handoff.stop("job-asked").await;

        assert_eq!(stopping, Ok(Stopping::Here));
        until("a marks the withdrawn job stopped", || {
            a.runner
                .handoff
                .delegated
                .now("job-asked")
                .is_some_and(|now| now.ended.is_some_and(|end| end.stopped))
        })
        .await;
        until("b withdraws the offer", || {
            b.runner.handoff.waits(&a.linked.own, 7) == Some(false)
        })
        .await;
        a.runner.handoff.quit();
        a.runner.handoff.stop_all();
    }

    #[tokio::test]
    async fn stopping_a_remote_job_before_go_arrives_stops_it_without_starting_the_runner() {
        let (mut a, b) = pair("prego-a", "prego-b").await;
        let dropped = Arc::new(AtomicBool::new(false));
        b.runner.swap(Arc::new(Forever(Arc::clone(&dropped))));
        let job = SubSessionSpec {
            id: String::from("job-prego"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("prego")
        };
        a.runner
            .handoff
            .remote
            .lock()
            .expect("unpoisoned")
            .insert(String::from("job-prego"), b.linked.own.clone());
        b.runner
            .handoff
            .offered
            .lock()
            .expect("unpoisoned")
            .insert((a.linked.own.clone(), 11), waiting(&job));

        let stopping = a.runner.handoff.stop("job-prego").await;
        let (spec, SubSessionReply { outcome, .. }) =
            time::timeout(Duration::from_secs(10), a.returned.recv())
                .await
                .expect("stopped result")
                .expect("a result");

        assert_eq!(stopping, Ok(Stopping::There));
        assert_eq!(spec, job);
        assert!(
            matches!(outcome, SubSessionOutcome::Stopped(_)),
            "{outcome:?}"
        );
        assert!(!dropped.load(Ordering::SeqCst), "the runner never started");
        assert_eq!(b.runner.handoff.waits(&a.linked.own, 11), Some(false));
    }

    #[tokio::test]
    async fn stopping_a_remote_job_on_an_unreachable_pc_reports_unreachable() {
        let (a, b) = pair("offline-a", "offline-b").await;
        a.runner
            .handoff
            .remote
            .lock()
            .expect("unpoisoned")
            .insert(String::from("job-gone"), b.linked.own.clone());
        a.linked.hub.hang_up_all();
        until("b is no longer reached", || {
            a.linked.hub.linked().is_empty()
        })
        .await;

        assert_eq!(
            a.runner.handoff.stop("job-gone").await,
            Err(NoJob::Unreachable)
        );
    }

    #[tokio::test]
    async fn a_job_on_a_pc_out_of_reach_stops_at_once_and_ends_there_when_it_is_back() {
        let (a, b) = pair("away-a", "away-b").await;
        let job = SubSessionSpec {
            id: String::from("job-away"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("away")
        };
        let records = Arc::new(SqliteStore::new(a.folder.join("agent"), "pc"));
        let handed = Record {
            at: SystemTime::now(),
            entry: Entry::Acted {
                actions: vec![Action::Delegate(job.clone())],
                answered: 0,
                trace: None,
                more: false,
            },
            topic: None,
        };
        records.append(vec![handed]).await.expect("kept");
        let (agent, mut read) = serving(&a, Arc::clone(&records)).await;
        let dropped = Arc::new(AtomicBool::new(false));
        b.runner
            .handoff
            .start(job.clone(), Arc::new(Forever(Arc::clone(&dropped))));
        until("a sees the job run", || {
            a.app.jobs_now().iter().any(|now| now.id == "job-away")
        })
        .await;
        assert!(!a.app.jobs_now()[0].away);
        let following =
            tokio::spawn(Arc::clone(&a.runner.handoff.delegated).follow_reach(a.linked.clone()));

        a.linked.hub.hang_up_all();
        until("the card says its PC is away", || a.app.jobs_now()[0].away).await;
        following.abort();
        assert_eq!(a.runner.handoff.stop("job-away").await, Ok(Stopping::Later));
        let outcome = time::timeout(Duration::from_secs(10), read.recv())
            .await
            .expect("the agent hears in time")
            .expect("an outcome");
        assert!(
            matches!(outcome, SubSessionOutcome::Stopped(_)),
            "{outcome:?}"
        );
        let now = a.app.jobs_now()[0].clone();
        assert!(now.ended.is_some_and(|end| end.stopped) && !now.away);
        assert!(goings(&a).await.is_empty());
        assert!(!dropped.load(Ordering::SeqCst), "b has not heard yet");

        let returned = Entry::SubSessionReturned {
            spec: job,
            outcome,
            session: None,
            files: ResultFiles::default(),
            ran: None,
        };
        let asking = Arc::new(Asking::new(
            crate::settings::Asked::default(),
            Arc::new(Nothing),
            Arc::clone(&b.app),
            crate::room_cards::RoomCards::new(Arc::clone(&b.app)).0,
        ));
        let (arrive, arrivals) = mpsc::unbounded_channel();
        arrive
            .send(Record {
                at: SystemTime::now(),
                entry: returned,
                topic: None,
            })
            .expect("b gets the record");
        drop(arrive);
        let route = Route::new(None, String::from("집"));
        b.runner.handoff.show_late(arrivals, &asking, &route).await;
        until("b ends its agent", || dropped.load(Ordering::SeqCst)).await;
        assert!(b.runner.handoff.running().is_empty(), "and tells no result");
        agent.shutdown().await;
    }

    #[tokio::test]
    async fn stopping_a_job_no_linked_pc_runs_never_says_it_stops() {
        let (a, _b) = pair("ghost-a", "ghost-b").await;
        let handoff = &a.runner.handoff;
        assert_eq!(handoff.stop("never-was").await, Err(NoJob::Unknown));

        a.app.job_now(dotori_link::window::JobNow {
            id: String::from("job-off"),
            started: 1,
            ..Default::default()
        });
        assert_eq!(handoff.stop("job-off").await, Err(NoJob::Unreachable));
    }

    #[tokio::test]
    async fn a_pc_that_never_answers_a_stop_counts_as_unreachable() {
        let (a, b) = pair("mute-a", "mute-b").await;
        b.mute.store(true, Ordering::SeqCst);
        a.runner
            .handoff
            .remote
            .lock()
            .expect("unpoisoned")
            .insert(String::from("job-mute"), b.linked.own.clone());

        time::pause();
        assert_eq!(
            a.runner.handoff.stop("job-mute").await,
            Err(NoJob::Unreachable)
        );
    }

    #[tokio::test]
    async fn a_stop_from_a_pc_that_does_not_know_who_runs_the_job_reaches_the_one_that_does() {
        let (mut a, b) = pair("win-a", "win-b").await;
        let dropped = Arc::new(AtomicBool::new(false));
        b.runner.swap(Arc::new(Forever(Arc::clone(&dropped))));
        let job = SubSessionSpec {
            id: String::from("job-win"),
            provider: Some(String::from(WORK)),
            pc: Some(b.linked.own.clone()),
            ..spec("from window")
        };

        drop(started(&a.runner, job.clone()));
        until("b starts the job", || {
            !b.runner.handoff.running().is_empty()
        })
        .await;
        a.runner.handoff.remote.lock().expect("unpoisoned").clear();
        assert_eq!(a.runner.handoff.stop("job-win").await, Ok(Stopping::There));

        let (spec, SubSessionReply { outcome, .. }) =
            time::timeout(Duration::from_secs(10), a.returned.recv())
                .await
                .expect("stopped result")
                .expect("a result");
        assert_eq!(spec, job);
        assert!(
            matches!(outcome, SubSessionOutcome::Stopped(_)),
            "{outcome:?}"
        );
        assert!(dropped.load(Ordering::SeqCst));
    }
}

#[test]
fn a_usage_limit_reaches_another_pc_and_an_older_one_reads_a_failure() {
    let job = spec("Build");
    for resets in [Some(1_700_000_600_000), None] {
        let reply = SubSessionReply::from(SubSessionOutcome::Limited {
            why: String::from("used up"),
            resets,
        });
        let mut sent = message(&job, &reply);
        assert_eq!(sent["finished"], json!(false));
        assert_eq!(heard(&sent).expect("a result").1.outcome, reply.outcome);

        sent.as_object_mut().expect("an object").remove("limit");
        assert_eq!(
            heard(&sent).expect("a result").1.outcome,
            SubSessionOutcome::Failed(String::from("used up"))
        );
    }
}

#[test]
fn a_missing_model_reaches_another_pc_and_an_older_one_reads_a_failure() {
    let reply = SubSessionReply::from(SubSessionOutcome::NoModel(String::from("gone")));
    let mut sent = message(&spec("Build"), &reply);
    assert_eq!(sent["finished"], json!(false));
    assert_eq!(heard(&sent).expect("a result").1.outcome, reply.outcome);

    sent.as_object_mut().expect("an object").remove("no_model");
    assert_eq!(
        heard(&sent).expect("a result").1.outcome,
        SubSessionOutcome::Failed(String::from("gone"))
    );
}
