use std::future;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;

use tokio::runtime;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::time;
use tokio::time::Instant;

use super::*;
use crate::BoxFuture;
use crate::agent::CUT_OFF_CALL;
use crate::carried::Room;
use crate::channel::Channel;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::MessageRef;
use crate::conversation::ThreadRef;
use crate::id::ExternalMessageId;
use crate::id::ExternalUserId;
use crate::llm::Failure;
use crate::llm::Model;
use crate::llm::ModelError;
use crate::llm::ModelReply;
use crate::llm::ModelRequest;
use crate::llm::SummaryRequest;
use crate::message::Address;
use crate::message::Audience;
use crate::message::Content;
use crate::message::Message;
use crate::message::Place;
use crate::message::Role;
use crate::message::Sender;
use crate::record::Record;
use crate::runtime::Delivered;
use crate::runtime::fakes::EndedUnheard;
use crate::runtime::fakes::FakeChannel;
use crate::runtime::fakes::FakeChannelProbe;
use crate::runtime::fakes::FnModel;
use crate::runtime::fakes::FnSubSessions;
use crate::runtime::fakes::FnToolbox;
use crate::runtime::fakes::MemoryStore;
use crate::runtime::fakes::SummarizingModel;
use crate::runtime::fakes::channel_id;
use crate::runtime::fakes::incoming;
use crate::runtime::fakes::next;
use crate::runtime::fakes::ports;
use crate::sub_session::CUT_OFF;
use crate::sub_session::ResultFiles;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;
use crate::tool::Running;
use crate::tool::ToolCall;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;
use crate::tool::ToolSpec;
use crate::tool::Toolbox;

type ModelFn =
    Box<dyn Fn(ModelRequest) -> BoxFuture<'static, Result<ModelReply, ModelError>> + Send + Sync>;

fn block_on(test: impl Future<Output = ()>) {
    runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("runtime")
        .block_on(test);
}

fn config(tool_timeout: Duration) -> AgentConfig {
    AgentConfig {
        queue_capacity: NonZeroUsize::new(8).expect("non-zero"),
        seen_capacity: NonZeroUsize::new(8).expect("non-zero"),
        tool_timeout,
        gather_for: Duration::ZERO,
        past_until: None,
    }
}

fn last_heard(request: &ModelRequest) -> ThreadRef {
    request
        .conversation
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Heard { thread, .. } => Some(*thread),
            _ => None,
        })
        .expect("a heard message")
}

fn say(thread: ThreadRef, text: &str) -> ModelReply {
    ModelReply {
        actions: vec![Action::Say {
            thread,
            content: Content::parse(text.to_owned()).expect("words"),
            privately: false,
        }],
        trace: None,
        unsent: None,
        more: false,
    }
}

fn silence() -> ModelReply {
    ModelReply {
        actions: Vec::new(),
        trace: None,
        unsent: None,
        more: false,
    }
}

fn tool_call() -> Action {
    Action::UseTool(ToolCall {
        id: ToolCallId::new("t1"),
        name: String::from("read_file"),
        input: String::from("{}"),
    })
}

fn tool_result(request: &ModelRequest) -> Option<Result<ToolOutput, ToolError>> {
    request.conversation.iter().find_map(|entry| match entry {
        Entry::ToolReturned { result, .. } => Some(result.clone()),
        _ => None,
    })
}

fn sub_session_outcome(request: &ModelRequest) -> Option<SubSessionOutcome> {
    request.conversation.iter().find_map(|entry| match entry {
        Entry::SubSessionReturned { outcome, .. } => Some(outcome.clone()),
        _ => None,
    })
}

fn model(answer: impl Fn(ModelRequest) -> ModelReply + Send + Sync + 'static) -> FnModel {
    FnModel(Box::new(move |request| {
        let reply = answer(request);
        Box::pin(async move { Ok(reply) })
    }))
}

fn echo_model() -> FnModel {
    model(|request| say(last_heard(&request), "hello"))
}

fn tool_then_report(seen: mpsc::UnboundedSender<Result<ToolOutput, ToolError>>) -> FnModel {
    model(move |request| match tool_result(&request) {
        Some(result) => {
            let _ = seen.send(result);
            silence()
        }
        None => ModelReply {
            actions: vec![tool_call()],
            trace: None,
            unsent: None,
            more: false,
        },
    })
}

fn owner_says(probe: &FakeChannelProbe, id: &str, text: &str) {
    probe
        .say
        .send(incoming(id, "main", "me", text))
        .expect("channel alive");
}

#[test]
fn owner_message_on_the_app_gets_a_reply() {
    block_on(async {
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(echo_model());
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "hi");

        assert_eq!(
            next(&mut probe.delivered).await,
            (Place::new("main"), String::from("hello"))
        );
        agent.shutdown().await;
    });
}

#[test]
fn the_window_hears_when_the_agent_starts_and_stops_working() {
    block_on(async {
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(echo_model());
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "hi");

        assert!(next(&mut probe.working).await, "busy once the owner speaks");
        assert_eq!(
            next(&mut probe.delivered).await,
            (Place::new("main"), String::from("hello"))
        );
        assert!(!next(&mut probe.working).await, "idle after the answer");
        agent.shutdown().await;
        assert!(probe.working.try_recv().is_err(), "nothing more while idle");
    });
}

#[test]
fn the_window_hears_a_failure_and_a_retry_calls_the_model_again() {
    block_on(async {
        let (app, mut probe) = FakeChannel::new("app");
        let calls = Arc::new(AtomicUsize::new(0));
        let mut ports = ports(app, Vec::new());
        let answer: ModelFn = Box::new(move |request| {
            let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
            let thread = last_heard(&request);
            Box::pin(async move {
                if first {
                    return Err(ModelError {
                        failure: Failure::Busy,
                        detail: String::from("overloaded"),
                    });
                }
                Ok(say(thread, "back"))
            })
        });
        ports.model = Arc::new(FnModel(answer));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");
        let retries = agent.retries();

        owner_says(&probe, "m1", "hi");

        let (failure, detail, origin) = next(&mut probe.failed).await;
        assert_eq!((failure, detail.as_str()), (Failure::Busy, "overloaded"));
        let origin = origin.expect("the owner spoke in the app");
        assert_eq!(origin.address.place, Place::new("main"));
        assert!(probe.retried.try_recv().is_err(), "not retried yet");
        retries.retry(None).await;
        retries.retry(None).await;

        next(&mut probe.retried).await;
        assert_eq!(
            next(&mut probe.delivered).await,
            (Place::new("main"), String::from("back"))
        );
        assert!(
            probe.retried.try_recv().is_err(),
            "a second retry does nothing"
        );
        agent.shutdown().await;
    });
}

#[test]
fn other_channel_traffic_and_its_reply_are_shown_on_the_app() {
    block_on(async {
        let (app, mut app_probe) = FakeChannel::new("app");
        let (slack, mut slack_probe) = FakeChannel::new("slack");
        let slack: Arc<dyn Channel> = slack;
        let mut ports = ports(app, vec![slack]);
        ports.model = Arc::new(echo_model());
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        slack_probe
            .say
            .send(incoming("m1", "general", "me", "lunch?"))
            .expect("channel alive");

        assert_eq!(
            next(&mut slack_probe.delivered).await,
            (Place::new("general"), String::from("hello"))
        );
        let heard = next(&mut app_probe.shown).await;
        assert_eq!(heard.address.channel, channel_id("slack"));
        assert_eq!(heard.text, "lunch?");
        let replied = next(&mut app_probe.shown).await;
        assert_eq!(replied.address.place, Place::new("general"));
        assert_eq!(replied.text, "hello");
        agent.shutdown().await;
    });
}

#[test]
fn every_message_names_the_pc_the_main_session_runs_on_as_the_app_window_says() {
    block_on(async {
        let (app, _app_probe) = FakeChannel::new("app");
        let (slack, slack_probe) = FakeChannel::new("slack");
        let slack: Arc<dyn Channel> = slack;
        let mut ports = ports(app, vec![slack]);
        let (hosts_tx, mut hosts) = mpsc::unbounded_channel();
        ports.model = Arc::new(model(move |request| {
            let host = request
                .conversation
                .iter()
                .rev()
                .find_map(|entry| match entry {
                    Entry::Heard { message, .. } => Some(message.host.clone()),
                    _ => None,
                });
            let _ = hosts_tx.send(host.flatten());
            silence()
        }));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        slack_probe
            .say
            .send(incoming("m1", "general", "me", "lunch?"))
            .expect("channel alive");

        assert_eq!(next(&mut hosts).await.as_deref(), Some("app PC"));
        agent.shutdown().await;
    });
}

fn panicking_tool_is_reported(toolbox: FnToolbox) {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (seen_tx, mut seen) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(tool_then_report(seen_tx));
        ports.toolbox = Arc::new(toolbox);
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "read it");

        let error = next(&mut seen).await.expect_err("tool failed");
        assert!(error.detail.contains("disk on fire"), "{}", error.detail);
        agent.shutdown().await;
    });
}

#[test]
fn tool_panicking_while_running_is_reported_to_the_model() {
    panicking_tool_is_reported(FnToolbox(Box::new(|_| {
        Box::pin(async { panic!("disk on fire") })
    })));
}

#[test]
fn tool_panicking_before_it_starts_is_reported_to_the_model() {
    panicking_tool_is_reported(FnToolbox(Box::new(|_| panic!("disk on fire"))));
}

#[test]
fn slow_tool_times_out() {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (seen_tx, mut seen) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(tool_then_report(seen_tx));
        ports.toolbox = Arc::new(FnToolbox(Box::new(|_| Box::pin(future::pending()))));
        let agent = Agent::spawn(config(Duration::from_millis(50)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "read it");

        let error = next(&mut seen).await.expect_err("tool timed out");
        assert!(error.detail.contains("timed out"), "{}", error.detail);
        agent.shutdown().await;
    });
}

fn agent_recovers_from_a_panicking_model(
    crash: fn() -> BoxFuture<'static, Result<ModelReply, ModelError>>,
) {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (slack, mut slack_probe) = FakeChannel::new("slack");
        let slack: Arc<dyn Channel> = slack;
        let (failed_tx, mut failed) = mpsc::unbounded_channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut ports = ports(app, vec![slack]);
        let store = Arc::new(MemoryStore::default());
        ports.records = Arc::clone(&store) as _;
        let answer: ModelFn = Box::new(move |request| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                return crash();
            }
            let failure = request.conversation.iter().find_map(|entry| match entry {
                Entry::ModelFailed { detail, .. } => Some(detail.clone()),
                _ => None,
            });
            let _ = failed_tx.send(failure);
            let thread = last_heard(&request);
            Box::pin(async move { Ok(say(thread, "back")) })
        });
        ports.model = Arc::new(FnModel(answer));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "hi");
        time::timeout(Duration::from_secs(5), async {
            while !stored(&store)
                .iter()
                .any(|entry| matches!(entry, Entry::ModelFailed { .. }))
            {
                time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the crash was recorded");
        slack_probe
            .say
            .send(incoming("m2", "general", "me", "hello?"))
            .expect("channel alive");

        assert_eq!(next(&mut slack_probe.delivered).await.1, "back");
        let failure = next(&mut failed).await.expect("model failure recorded");
        assert!(failure.contains("model crashed"), "{failure}");
        agent.shutdown().await;
    });
}

#[test]
fn model_panicking_while_running_does_not_stop_the_agent() {
    agent_recovers_from_a_panicking_model(|| Box::pin(async { panic!("model crashed") }));
}

#[test]
fn model_panicking_before_it_starts_does_not_stop_the_agent() {
    agent_recovers_from_a_panicking_model(|| panic!("model crashed"));
}

#[test]
fn panicking_sub_session_is_reported_as_failed() {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (outcome_tx, mut outcome) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| match sub_session_outcome(&request) {
            Some(result) => {
                let _ = outcome_tx.send(result);
                silence()
            }
            None => ModelReply {
                actions: vec![Action::Delegate(SubSessionSpec {
                    title: String::from("research"),
                    brief: String::from("look into it"),
                    ..SubSessionSpec::default()
                })],
                trace: None,
                unsent: None,
                more: false,
            },
        }));
        ports.sub_sessions = Arc::new(FnSubSessions(Box::new(|_| panic!("runner crashed"))));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "research this");

        match next(&mut outcome).await {
            SubSessionOutcome::Failed(detail) => {
                assert!(detail.contains("runner crashed"), "{detail}")
            }
            other => panic!("expected a failure, got {other:?}"),
        }
        agent.shutdown().await;
    });
}

struct DropSignal(Option<oneshot::Sender<()>>);

impl Drop for DropSignal {
    fn drop(&mut self) {
        if let Some(signal) = self.0.take() {
            let _ = signal.send(());
        }
    }
}

#[test]
fn interrupted_model_call_is_dropped() {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (started_tx, mut started) = mpsc::unbounded_channel();
        let (dropped_tx, dropped) = oneshot::channel();
        let dropped_tx = Arc::new(Mutex::new(Some(dropped_tx)));
        let mut ports = ports(app, Vec::new());
        let answer: ModelFn = Box::new(move |_| {
            let guard = DropSignal(dropped_tx.lock().expect("unpoisoned").take());
            let started = started_tx.clone();
            Box::pin(async move {
                let _guard = guard;
                let _ = started.send(());
                future::pending().await
            })
        });
        ports.model = Arc::new(FnModel(answer));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "find my flight");
        next(&mut started).await;
        owner_says(&probe, "m2", "never mind");

        time::timeout(Duration::from_secs(5), dropped)
            .await
            .expect("cancelled in time")
            .expect("first call was dropped");
        agent.shutdown().await;
    });
}

#[test]
fn owner_messages_sent_back_to_back_get_one_reply_that_heard_both() {
    block_on(async {
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(|request| {
            let heard = heard_texts(&request.conversation).join(" / ");
            say(last_heard(&request), &heard)
        }));
        let config = AgentConfig {
            gather_for: Duration::from_millis(200),
            ..config(Duration::from_secs(1))
        };
        let agent = Agent::spawn(config, ports).await.expect("valid");

        owner_says(&probe, "m1", "find my flight");
        time::sleep(Duration::from_millis(50)).await;
        owner_says(&probe, "m2", "the one on friday");

        assert_eq!(
            next(&mut probe.delivered).await.1,
            "find my flight / the one on friday"
        );
        agent.shutdown().await;
        assert!(probe.delivered.try_recv().is_err(), "no second reply");
    });
}

#[test]
fn a_reply_reaches_the_owner_as_soon_as_the_wait_for_more_messages_ends() {
    block_on(async {
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(FnModel(Box::new(|request| {
            Box::pin(async move {
                time::sleep(Duration::from_millis(150)).await;
                Ok(say(last_heard(&request), "found it"))
            })
        })));
        let config = AgentConfig {
            gather_for: Duration::from_millis(200),
            ..config(Duration::from_secs(1))
        };
        time::pause();
        let agent = Agent::spawn(config, ports).await.expect("valid");
        let said = time::Instant::now();

        owner_says(&probe, "m1", "find my flight");

        assert_eq!(next(&mut probe.delivered).await.1, "found it");
        let waited = said.elapsed();
        assert!(waited >= Duration::from_millis(200), "{waited:?}");
        assert!(waited < Duration::from_millis(350), "{waited:?}");
        agent.shutdown().await;
    });
}

struct Sessioned(Arc<Mutex<Vec<Duration>>>, time::Instant);

impl Model for Sessioned {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.0.lock().expect("unpoisoned").push(self.1.elapsed());
        let heard = heard_texts(&request.conversation).join(" / ");
        Box::pin(async move { Ok(say(last_heard(&request), &heard)) })
    }

    fn restarts_when_dropped(&self) -> bool {
        true
    }
}

#[test]
fn a_model_that_starts_over_after_a_dropped_request_is_called_once_the_wait_ends() {
    block_on(async {
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        time::pause();
        let called = Arc::new(Mutex::new(Vec::new()));
        ports.model = Arc::new(Sessioned(Arc::clone(&called), time::Instant::now()));
        let config = AgentConfig {
            gather_for: Duration::from_millis(200),
            ..config(Duration::from_secs(1))
        };
        let agent = Agent::spawn(config, ports).await.expect("valid");

        owner_says(&probe, "m1", "find my flight");
        time::sleep(Duration::from_millis(50)).await;
        owner_says(&probe, "m2", "the one on friday");

        assert_eq!(
            next(&mut probe.delivered).await.1,
            "find my flight / the one on friday"
        );
        agent.shutdown().await;
        let called = called.lock().expect("unpoisoned").clone();
        assert_eq!(called.len(), 1, "{called:?}");
        assert!(called[0] >= Duration::from_millis(250), "{called:?}");
    });
}

#[test]
fn shutdown_returns_while_a_model_call_and_a_sub_session_hang() {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (started_tx, mut started) = mpsc::unbounded_channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut ports = ports(app, Vec::new());
        let model_started = started_tx.clone();
        let answer: ModelFn = Box::new(move |_| {
            if calls.fetch_add(1, Ordering::SeqCst) > 0 {
                let _ = model_started.send("model");
                return Box::pin(future::pending());
            }
            Box::pin(async {
                Ok(ModelReply {
                    actions: vec![Action::Delegate(SubSessionSpec {
                        title: String::from("research"),
                        brief: String::from("look into it"),
                        ..SubSessionSpec::default()
                    })],
                    trace: None,
                    unsent: None,
                    more: false,
                })
            })
        });
        ports.model = Arc::new(FnModel(answer));
        ports.sub_sessions = Arc::new(FnSubSessions(Box::new(move |_| {
            let _ = started_tx.send("sub-session");
            Box::pin(future::pending())
        })));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "research this");
        assert_eq!(next(&mut started).await, "sub-session");
        owner_says(&probe, "m2", "and that");
        assert_eq!(next(&mut started).await, "model");

        time::timeout(Duration::from_secs(5), agent.shutdown())
            .await
            .expect("shutdown finished");
    });
}

#[test]
fn shutdown_waits_for_a_running_tool() {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (started_tx, mut started) = mpsc::unbounded_channel();
        let (release_tx, release) = oneshot::channel::<()>();
        let release = Arc::new(Mutex::new(Some(release)));
        let (finished_tx, mut finished) = mpsc::unbounded_channel();
        let (seen_tx, _seen) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(tool_then_report(seen_tx));
        ports.toolbox = Arc::new(FnToolbox(Box::new(move |_| {
            let release = release.lock().expect("unpoisoned").take();
            let started = started_tx.clone();
            let finished = finished_tx.clone();
            Box::pin(async move {
                let _ = started.send(());
                if let Some(release) = release {
                    let _ = release.await;
                }
                let _ = finished.send(());
                Ok(ToolOutput::from("done"))
            })
        })));
        let agent = Agent::spawn(config(Duration::from_secs(5)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "read it");
        next(&mut started).await;
        let shutdown = tokio::spawn(agent.shutdown());
        time::sleep(Duration::from_millis(50)).await;
        assert!(!shutdown.is_finished(), "shutdown waits for the tool");

        release_tx.send(()).expect("tool waiting");

        next(&mut finished).await;
        time::timeout(Duration::from_secs(5), shutdown)
            .await
            .expect("shutdown finished")
            .expect("shutdown did not panic");
    });
}

struct AsksFirst(mpsc::UnboundedSender<()>);

impl Toolbox for AsksFirst {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn waits_for_owner(&self, _: &ToolCall) -> bool {
        true
    }

    fn holds_words(&self, _: &ToolCall) -> bool {
        true
    }

    fn run(&self, _: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        let _ = self.0.send(());
        Box::pin(async { Ok(ToolOutput::from("asked")) })
    }
}

#[test]
fn a_card_shows_only_once_the_words_before_it_are_delivered() {
    block_on(async {
        let (app, mut probe) = FakeChannel::slow("app", Duration::from_millis(100));
        let (carded, mut card) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(|request| ModelReply {
            actions: vec![
                Action::Say {
                    thread: last_heard(&request),
                    content: Content::parse("I need this to go on").expect("words"),
                    privately: false,
                },
                tool_call(),
            ],
            trace: None,
            unsent: None,
            more: false,
        }));
        ports.toolbox = Arc::new(AsksFirst(carded));
        let agent = Agent::spawn(config(Duration::from_secs(5)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "go on");
        next(&mut card).await;

        let (_, words) = probe.delivered.try_recv().expect("the words went first");
        assert_eq!(words, "I need this to go on");
        agent.shutdown().await;
    });
}

#[test]
fn words_that_never_arrive_hold_up_only_the_card_right_after_them() {
    block_on(async {
        time::pause();
        let (app, probe) = FakeChannel::slow("app", Duration::from_secs(3600));
        let (carded, mut card) = mpsc::unbounded_channel();
        let spoke = AtomicBool::new(false);
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let mut actions = vec![tool_call()];
            if !spoke.swap(true, Ordering::SeqCst) {
                actions.insert(
                    0,
                    Action::Say {
                        thread: last_heard(&request),
                        content: Content::parse("I need this to go on").expect("words"),
                        privately: false,
                    },
                );
            }
            ModelReply {
                actions,
                trace: None,
                unsent: None,
                more: false,
            }
        }));
        ports.toolbox = Arc::new(AsksFirst(carded));
        let _agent = Agent::spawn(config(Duration::from_secs(5)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "go on");
        let asked = Instant::now();
        card.recv().await.expect("the first card");
        assert!(asked.elapsed() >= Duration::from_secs(5));

        owner_says(&probe, "m2", "and the next one");
        let asked = Instant::now();
        card.recv().await.expect("the second card");
        assert!(asked.elapsed() < Duration::from_secs(5));
    });
}

#[test]
fn queued_reply_is_delivered_before_shutdown_returns() {
    block_on(async {
        let (app, mut probe) = FakeChannel::slow("app", Duration::from_millis(100));
        let (started_tx, mut started) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(|request| match tool_result(&request) {
            Some(_) => silence(),
            None => ModelReply {
                actions: vec![
                    Action::Say {
                        thread: last_heard(&request),
                        content: Content::parse(String::from("on it")).expect("words"),
                        privately: false,
                    },
                    tool_call(),
                ],
                trace: None,
                unsent: None,
                more: false,
            },
        }));
        ports.toolbox = Arc::new(FnToolbox(Box::new(move |_| {
            let started = started_tx.clone();
            Box::pin(async move {
                let _ = started.send(());
                Ok(ToolOutput::from("done"))
            })
        })));
        let agent = Agent::spawn(config(Duration::from_secs(5)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "read it");
        next(&mut started).await;
        agent.shutdown().await;

        assert_eq!(
            probe.delivered.try_recv().ok(),
            Some((Place::new("main"), String::from("on it")))
        );
    });
}

#[test]
fn hung_delivery_does_not_hang_shutdown() {
    block_on(async {
        let (app, probe) = FakeChannel::slow("app", Duration::from_secs(3600));
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(());
            say(last_heard(&request), "on it")
        }));
        let agent = Agent::spawn(config(Duration::from_millis(100)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "hi");
        next(&mut asked).await;
        time::sleep(Duration::from_millis(20)).await;

        time::timeout(Duration::from_secs(5), agent.shutdown())
            .await
            .expect("shutdown finished");
    });
}

fn heard_texts(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Heard { message, .. } => Some(message.content.as_str().to_owned()),
            _ => None,
        })
        .collect()
}

fn stored(store: &MemoryStore) -> Vec<Entry> {
    store
        .records
        .lock()
        .expect("unpoisoned")
        .iter()
        .map(|record| record.entry.clone())
        .collect()
}

#[test]
fn conversation_resumes_after_a_restart() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());

        let (app, mut probe) = FakeChannel::new("app");
        let mut first = ports(app, Vec::new());
        first.model = Arc::new(echo_model());
        first.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), first)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "remember the blue door");
        next(&mut probe.delivered).await;
        agent.shutdown().await;

        let (app, mut probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut second = ports(app, Vec::new());
        second.model = Arc::new(model(move |request| {
            let thread = match request.conversation.first() {
                Some(Entry::Heard { thread, .. }) => *thread,
                _ => panic!("the old message comes first"),
            };
            let _ = asked_tx.send(request.conversation);
            say(thread, "still here")
        }));
        second.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), second)
            .await
            .expect("valid");
        probe
            .say
            .send(incoming("m2", "side", "me", "which door?"))
            .expect("channel alive");

        let conversation = next(&mut asked).await;
        assert_eq!(
            heard_texts(&conversation),
            vec!["remember the blue door", "which door?"]
        );
        assert!(
            conversation
                .iter()
                .any(|entry| matches!(entry, Entry::Acted { .. })),
            "the earlier reply resumes too"
        );
        assert_eq!(
            next(&mut probe.delivered).await,
            (Place::new("main"), String::from("still here"))
        );
        agent.shutdown().await;
    });
}

#[test]
fn records_refused_by_the_store_are_appended_once_it_recovers() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        store.failing_appends.store(1, Ordering::SeqCst);
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(echo_model());
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "first");
        next(&mut probe.delivered).await;
        owner_says(&probe, "m2", "second");
        next(&mut probe.delivered).await;
        agent.shutdown().await;

        let entries = stored(&store);
        assert_eq!(heard_texts(&entries), vec!["first", "second"]);
        let kinds: Vec<&str> = entries
            .iter()
            .map(|entry| match entry {
                Entry::Heard { .. } => "heard",
                Entry::Acted { .. } => "acted",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, vec!["heard", "acted", "heard", "acted"]);
    });
}

#[test]
fn spawn_fails_when_the_record_cannot_be_loaded() {
    block_on(async {
        let (app, _probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.records = Arc::new(MemoryStore {
            failing_load: true,
            ..MemoryStore::default()
        });

        let result = Agent::spawn(config(Duration::from_secs(1)), ports).await;

        assert!(matches!(result, Err(SpawnError::Load(_))));
    });
}

#[test]
fn refused_record_is_retried_while_the_agent_is_idle() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        store.failing_appends.store(2, Ordering::SeqCst);
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(echo_model());
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "only message");
        next(&mut probe.delivered).await;

        time::timeout(Duration::from_secs(5), async {
            while heard_texts(&stored(&store)).is_empty() {
                time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("record stored without another message");
        agent.shutdown().await;
    });
}

#[test]
fn message_redelivered_after_a_restart_is_heard_once() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        let (app, mut probe) = FakeChannel::new("app");
        let mut first = ports(app, Vec::new());
        first.model = Arc::new(echo_model());
        first.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), first)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "hi");
        next(&mut probe.delivered).await;
        agent.shutdown().await;

        let (app, probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut second = ports(app, Vec::new());
        second.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(heard_texts(&request.conversation));
            silence()
        }));
        second.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), second)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "hi");
        owner_says(&probe, "m2", "still there?");

        assert_eq!(next(&mut asked).await, vec!["hi", "still there?"]);
        agent.shutdown().await;
    });
}

fn record(entry: Entry) -> Record {
    Record {
        at: SystemTime::now(),
        topic: None,
        entry,
    }
}

fn heard(id: &str, text: &str) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new(id),
            address: Address {
                channel: channel_id("app"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("me"),
                name: String::from("me"),
                role: Role::Owner,
            },
            content: Content::parse(text).expect("non-empty"),
            audience: Some(Audience::Owner),
            at: None,
            host: None,
            pc: None,
        },
    }
}

#[test]
fn a_summary_in_the_record_comes_back_with_the_conversation_and_closes_nothing() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        store.records.lock().expect("unpoisoned").extend([
            record(Entry::Heard {
                thread: ThreadRef::new(0),
                message: Message {
                    id: ExternalMessageId::new("m1"),
                    address: Address {
                        channel: channel_id("app"),
                        place: Place::new("main"),
                    },
                    sender: Sender {
                        id: ExternalUserId::new("me"),
                        name: String::from("me"),
                        role: Role::Owner,
                    },
                    content: Content::parse("the blue door").expect("non-empty"),
                    audience: Some(Audience::Owner),
                    at: None,
                    host: None,
                    pc: None,
                },
            }),
            record(Entry::Summarized {
                kept: MessageRef {
                    channel: channel_id("app"),
                    id: ExternalMessageId::new("m1"),
                },
                text: String::from("a door"),
            }),
        ]);
        let (app, probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(request.conversation);
            silence()
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m2", "which door?");

        let conversation = next(&mut asked).await;
        assert_eq!(conversation.len(), 3);
        assert!(matches!(conversation[1], Entry::Summarized { .. }));
        agent.shutdown().await;
        assert!(stored(&store).iter().all(|entry| !matches!(
            entry,
            Entry::ToolReturned { .. } | Entry::SubSessionReturned { .. }
        )));
    });
}

#[test]
fn work_cut_off_by_a_restart_is_reported_as_stopped() {
    block_on(async {
        let research = SubSessionSpec {
            title: String::from("research"),
            brief: String::from("look into it"),
            ..SubSessionSpec::default()
        };
        let store = Arc::new(MemoryStore::default());
        store.records.lock().expect("unpoisoned").extend([
            record(Entry::Heard {
                thread: ThreadRef::new(0),
                message: Message {
                    id: ExternalMessageId::new("m1"),
                    address: Address {
                        channel: channel_id("app"),
                        place: Place::new("main"),
                    },
                    sender: Sender {
                        id: ExternalUserId::new("me"),
                        name: String::from("me"),
                        role: Role::Owner,
                    },
                    content: Content::parse("read it and research").expect("non-empty"),
                    audience: Some(Audience::Owner),
                    at: None,
                    host: None,
                    pc: None,
                },
            }),
            record(Entry::Acted {
                actions: vec![tool_call(), Action::Delegate(research.clone())],
                answered: 1,
                trace: None,
                more: false,
            }),
        ]);
        let (app, probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(request);
            silence()
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m2", "where were we?");

        let request = next(&mut asked).await;
        let error = tool_result(&request)
            .expect("tool result")
            .expect_err("stopped");
        assert_eq!(error.detail, CUT_OFF_CALL);
        match sub_session_outcome(&request) {
            Some(SubSessionOutcome::Failed(detail)) => assert_eq!(detail, CUT_OFF),
            other => panic!("expected a stopped sub-session, got {other:?}"),
        }
        agent.shutdown().await;
        assert!(
            stored(&store)
                .iter()
                .any(|entry| matches!(entry, Entry::ToolReturned { .. })),
            "the stopped result is recorded"
        );
    });
}

#[test]
fn what_was_cut_off_before_the_past_ended_is_closed_and_never_gone_on_with() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        store.records.lock().expect("unpoisoned").extend([
            record(heard("m1", "read it and research")),
            record(Entry::Acted {
                actions: vec![tool_call(), Action::Delegate(SubSessionSpec::default())],
                answered: 1,
                trace: None,
                more: false,
            }),
            record(heard("m2", "and this")),
        ]);
        let past = AgentConfig {
            past_until: Some(SystemTime::now()),
            ..config(Duration::from_secs(1))
        };
        for start in 0..2 {
            let (app, probe) = FakeChannel::new("app");
            let (asked_tx, mut asked) = mpsc::unbounded_channel();
            let mut ports = ports(app, Vec::new());
            ports.model = Arc::new(model(move |request| {
                let _ = asked_tx.send(request);
                silence()
            }));
            ports.records = Arc::clone(&store) as _;
            let agent = Agent::spawn(past.clone(), ports).await.expect("valid");

            assert!(
                time::timeout(Duration::from_millis(200), asked.recv())
                    .await
                    .is_err(),
                "start {start} goes on with what is of the past"
            );
            if start == 1 {
                owner_says(&probe, "m3", "where were we?");
                let request = next(&mut asked).await;
                assert!(tool_result(&request).is_some_and(|result| result.is_err()));
                assert!(matches!(
                    sub_session_outcome(&request),
                    Some(SubSessionOutcome::Failed(_))
                ));
            }
            agent.shutdown().await;
        }
    });
}

#[test]
fn a_job_another_pc_started_is_left_open_and_the_calls_of_its_last_reply_are_told_as_unknown() {
    block_on(async {
        let research = SubSessionSpec {
            title: String::from("research"),
            brief: String::from("look into it"),
            ..SubSessionSpec::default()
        };
        let store = Arc::new(MemoryStore {
            elsewhere: vec![0],
            ..MemoryStore::default()
        });
        store
            .records
            .lock()
            .expect("unpoisoned")
            .push(record(Entry::Acted {
                actions: vec![tool_call(), Action::Delegate(research)],
                answered: 0,
                trace: None,
                more: false,
            }));
        let (app, probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(request);
            silence()
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "where were we?");

        let request = next(&mut asked).await;
        assert_eq!(
            tool_result(&request)
                .expect("told")
                .expect_err("unknown")
                .detail,
            CUT_OFF_CALL
        );
        assert!(sub_session_outcome(&request).is_none());
        agent.shutdown().await;
        assert!(
            !stored(&store)
                .iter()
                .any(|entry| matches!(entry, Entry::SubSessionReturned { .. })),
            "the other PC still runs the job"
        );
    });
}

#[test]
fn a_call_runs_only_once_the_record_holds_it() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        let (app, probe) = FakeChannel::new("app");
        let (seen_tx, mut seen) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(tool_then_report(seen_tx));
        ports.records = Arc::clone(&store) as _;
        let record = Arc::clone(&store);
        ports.toolbox = Arc::new(FnToolbox(Box::new(move |_| {
            let held = stored(&record)
                .iter()
                .any(|entry| matches!(entry, Entry::Acted { .. }));
            Box::pin(async move { Ok(ToolOutput::from(format!("held: {held}"))) })
        })));
        let agent = Agent::spawn(config(Duration::from_secs(5)), ports)
            .await
            .expect("valid");
        store.failing_appends.store(2, Ordering::SeqCst);

        owner_says(&probe, "m1", "read it");

        let result = next(&mut seen).await.expect("ran");
        assert_eq!(result.text, "held: true");
        agent.shutdown().await;
    });
}

#[test]
fn a_call_the_record_cannot_hold_does_not_run() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        store.failing_appends.store(usize::MAX, Ordering::SeqCst);
        let (app, probe) = FakeChannel::new("app");
        let (seen_tx, mut seen) = mpsc::unbounded_channel();
        let ran = Arc::new(AtomicUsize::new(0));
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(tool_then_report(seen_tx));
        ports.records = Arc::clone(&store) as _;
        let counted = Arc::clone(&ran);
        ports.toolbox = Arc::new(FnToolbox(Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(ToolOutput::from("done")) })
        })));
        let agent = Agent::spawn(config(Duration::from_millis(200)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "read it");

        let error = next(&mut seen).await.expect_err("not run");
        assert!(error.detail.contains("did not run"), "{}", error.detail);
        assert_eq!(ran.load(Ordering::SeqCst), 0);
        agent.shutdown().await;
    });
}

#[test]
fn a_sub_session_still_running_when_the_main_session_stops_is_recorded_as_stopped() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        let (app, probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        let asked = Arc::new(AtomicUsize::new(0));
        let counting = Arc::clone(&asked);
        ports.model = Arc::new(model(move |_| {
            if counting.fetch_add(1, Ordering::SeqCst) == 0 {
                ModelReply {
                    actions: vec![Action::Delegate(SubSessionSpec {
                        title: String::from("long"),
                        brief: String::from("take your time"),
                        ..SubSessionSpec::default()
                    })],
                    trace: None,
                    unsent: None,
                    more: false,
                }
            } else {
                silence()
            }
        }));
        let (started_tx, mut started) = mpsc::unbounded_channel();
        ports.sub_sessions = Arc::new(FnSubSessions(Box::new(move |_| {
            let _ = started_tx.send(());
            Box::pin(std::future::pending())
        })));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "start the long job");
        time::timeout(Duration::from_secs(5), started.recv())
            .await
            .expect("started in time");
        agent.shutdown().await;

        let stopped = stored(&store).into_iter().find_map(|entry| match entry {
            Entry::SubSessionReturned {
                outcome: SubSessionOutcome::Failed(detail),
                ..
            } => Some(detail),
            _ => None,
        });
        assert_eq!(
            stopped.as_deref(),
            Some(CUT_OFF),
            "the PC that started it says it stopped"
        );
    });
}

#[test]
fn a_result_another_pc_recorded_does_not_close_work_started_here() {
    block_on(async {
        let research = SubSessionSpec {
            title: String::from("research"),
            brief: String::from("look into it"),
            ..SubSessionSpec::default()
        };
        let store = Arc::new(MemoryStore {
            elsewhere: vec![1],
            ..MemoryStore::default()
        });
        store.records.lock().expect("unpoisoned").extend([
            record(Entry::Acted {
                actions: vec![Action::Delegate(research.clone())],
                answered: 0,
                trace: None,
                more: false,
            }),
            record(Entry::SubSessionReturned {
                spec: research,
                outcome: SubSessionOutcome::Finished(String::from("theirs")),
                session: None,
                files: ResultFiles::default(),
                ran: None,
            }),
        ]);
        let (app, probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(request);
            silence()
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "where were we?");
        let request = next(&mut asked).await;
        agent.shutdown().await;

        let stopped = request
            .conversation
            .iter()
            .filter(|entry| {
                matches!(
                    entry,
                    Entry::SubSessionReturned {
                        outcome: SubSessionOutcome::Failed(_),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(stopped, 1, "this PC still closes its own delegation");
    });
}

#[test]
fn handing_off_leaves_running_sub_sessions_open_and_their_results_come_in_later() {
    block_on(async {
        let long = SubSessionSpec {
            title: String::from("long"),
            brief: String::from("take your time"),
            ..SubSessionSpec::default()
        };
        let store = Arc::new(MemoryStore::default());
        let (app, probe) = FakeChannel::new("app");
        let mut first = ports(app, Vec::new());
        let asked = Arc::new(AtomicUsize::new(0));
        let counting = Arc::clone(&asked);
        let delegated = long.clone();
        first.model = Arc::new(model(move |_| {
            if counting.fetch_add(1, Ordering::SeqCst) == 0 {
                ModelReply {
                    actions: vec![Action::Delegate(delegated.clone())],
                    trace: None,
                    unsent: None,
                    more: false,
                }
            } else {
                silence()
            }
        }));
        let (started_tx, mut started) = mpsc::unbounded_channel();
        first.sub_sessions = Arc::new(FnSubSessions(Box::new(move |_| {
            let _ = started_tx.send(());
            Box::pin(std::future::pending())
        })));
        first.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), first)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "start the long job");
        time::timeout(Duration::from_secs(5), started.recv())
            .await
            .expect("started in time");

        let _ = agent.hand_off().await;
        assert!(
            !stored(&store)
                .iter()
                .any(|entry| matches!(entry, Entry::SubSessionReturned { .. })),
            "a handed-off sub-session is not recorded as stopped"
        );

        let (app, probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(request);
            silence()
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn_continuing(
            config(Duration::from_secs(1)),
            ports,
            vec![long.clone()],
            None,
        )
        .await
        .expect("valid");
        assert_eq!(
            agent
                .returns()
                .deliver(
                    long.clone(),
                    SubSessionOutcome::Finished(String::from("done at last")).into(),
                    true
                )
                .await,
            Delivered::Taken
        );
        let request = next(&mut asked).await;
        drop(probe);
        agent.shutdown().await;

        assert!(
            matches!(sub_session_outcome(&request), Some(SubSessionOutcome::Finished(text)) if text == "done at last"),
            "the late result is the only one"
        );
        let results = stored(&store)
            .iter()
            .filter(|entry| matches!(entry, Entry::SubSessionReturned { .. }))
            .count();
        assert_eq!(results, 1);
    });
}

#[test]
fn a_result_another_pc_recorded_is_shown_but_not_recorded_again_and_a_stray_one_is_refused() {
    block_on(async {
        let research = SubSessionSpec {
            title: String::from("research"),
            brief: String::from("look into it"),
            ..SubSessionSpec::default()
        };
        let store = Arc::new(MemoryStore {
            elsewhere: vec![0],
            ..MemoryStore::default()
        });
        store
            .records
            .lock()
            .expect("unpoisoned")
            .push(record(Entry::Acted {
                actions: vec![Action::Delegate(research.clone())],
                answered: 0,
                trace: None,
                more: false,
            }));
        let (app, _probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(request);
            silence()
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");
        let returns = agent.returns();

        let stray = SubSessionSpec {
            title: String::from("never asked"),
            brief: String::from("?"),
            ..SubSessionSpec::default()
        };
        assert_eq!(
            returns
                .deliver(
                    stray,
                    SubSessionOutcome::Finished(String::from("x")).into(),
                    false
                )
                .await,
            Delivered::NotOpen
        );
        assert_eq!(
            returns
                .deliver(
                    research,
                    SubSessionOutcome::Finished(String::from("from the other PC")).into(),
                    false
                )
                .await,
            Delivered::Taken
        );
        let request = next(&mut asked).await;
        agent.shutdown().await;

        assert!(matches!(
            sub_session_outcome(&request),
            Some(SubSessionOutcome::Finished(text)) if text == "from the other PC"
        ));
        assert!(
            !stored(&store)
                .iter()
                .any(|entry| matches!(entry, Entry::SubSessionReturned { .. })),
            "the PC that ran it recorded it"
        );
    });
}

#[test]
fn a_result_already_copied_here_but_not_answered_yet_is_answered_once() {
    block_on(async {
        let research = SubSessionSpec {
            title: String::from("research"),
            brief: String::from("look into it"),
            ..SubSessionSpec::default()
        };
        let outcome = SubSessionOutcome::Finished(String::from("from the other PC"));
        let store = Arc::new(MemoryStore {
            elsewhere: vec![0, 1],
            ..MemoryStore::default()
        });
        store.records.lock().expect("unpoisoned").extend([
            record(Entry::Acted {
                actions: vec![Action::Delegate(research.clone())],
                answered: 0,
                trace: None,
                more: false,
            }),
            record(Entry::SubSessionReturned {
                spec: research.clone(),
                outcome: outcome.clone(),
                session: None,
                files: ResultFiles::default(),
                ran: None,
            }),
        ]);
        let (app, _probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let _ = asked_tx.send(request);
            silence()
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");
        let returns = agent.returns();

        assert_eq!(
            returns
                .deliver(
                    research.clone(),
                    SubSessionOutcome::Finished(String::from("another result")).into(),
                    false
                )
                .await,
            Delivered::NotOpen
        );
        let request = next(&mut asked).await;
        returns.deliver(research, outcome.into(), false).await;
        agent.shutdown().await;
        assert!(asked.try_recv().is_err(), "the model answers it once");

        assert!(matches!(
            sub_session_outcome(&request),
            Some(SubSessionOutcome::Finished(text)) if text == "from the other PC"
        ));
        assert_eq!(
            stored(&store)
                .iter()
                .filter(|entry| matches!(entry, Entry::SubSessionReturned { .. }))
                .count(),
            1,
            "the result is not recorded again"
        );
    });
}

#[test]
fn a_running_tool_knows_where_the_owner_asked_for_it() {
    block_on(async {
        let (app, probe) = FakeChannel::new("app");
        let (seen_tx, mut seen) = mpsc::unbounded_channel();
        let (origins_tx, mut origins) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(tool_then_report(seen_tx));
        ports.toolbox = Arc::new(FnToolbox(Box::new(move |_| {
            let _ = origins_tx.send(crate::tool::origin());
            Box::pin(async { Ok(ToolOutput::from("done")) })
        })));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        owner_says(&probe, "m1", "read it");

        let origin = next(&mut origins).await.expect("an origin");
        assert_eq!(origin.address.place, Place::new("main"));
        assert_eq!(origin.owner, "me");
        assert_eq!(origin.audience, Some(Audience::Owner));
        assert!(next(&mut seen).await.is_ok());
        assert_eq!(crate::tool::origin(), None);
        agent.shutdown().await;
    });
}

#[test]
fn an_erased_message_is_not_sent_to_the_model_again() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        let (app, mut probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(model(move |request| {
            let thread = last_heard(&request);
            let _ = asked_tx.send(request.conversation);
            say(thread, "ok")
        }));
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "my card number is 1234");
        next(&mut asked).await;
        next(&mut probe.delivered).await;
        let mut erased = stored(&store)
            .into_iter()
            .find(|entry| matches!(entry, Entry::Heard { .. }))
            .expect("the message was recorded");
        if let Entry::Heard { message, .. } = &mut erased {
            message.at = None;
        }

        agent.forgets().forget(vec![erased]).await;
        owner_says(&probe, "m2", "what is my name?");

        let conversation = next(&mut asked).await;
        agent.shutdown().await;
        assert_eq!(heard_texts(&conversation), vec!["what is my name?"]);
        assert!(
            conversation
                .iter()
                .any(|entry| matches!(entry, Entry::Acted { .. })),
            "what was not erased stays"
        );
    });
}

#[test]
fn a_long_conversation_is_summarized_in_the_background_and_the_summary_is_recorded() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        let (app, mut probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let (summaries_tx, mut summaries) = mpsc::unbounded_channel();
        let mut ports = ports(app, Vec::new());
        ports.model = Arc::new(SummarizingModel {
            complete: model(move |request| {
                let thread = last_heard(&request);
                let _ = asked_tx.send(request.conversation);
                say(thread, "ok")
            }),
            summarize: Box::new(move |request| {
                let _ = summaries_tx.send(request.conversation.len());
                Box::pin(async { Ok(String::from("earlier things")) })
            }),
            cache: None,
        });
        ports.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");

        let long = "가".repeat(Room::DEFAULT.kept() / 5);
        for n in 0..3 {
            owner_says(&probe, &format!("m{n}"), &long);
            next(&mut asked).await;
            next(&mut probe.delivered).await;
        }

        assert_eq!(next(&mut summaries).await, 4);
        let recorded = async {
            loop {
                if stored(&store)
                    .iter()
                    .any(|entry| matches!(entry, Entry::Summarized { .. }))
                {
                    return;
                }
                time::sleep(Duration::from_millis(10)).await;
            }
        };
        time::timeout(Duration::from_secs(5), recorded)
            .await
            .expect("the summary was recorded");
        owner_says(&probe, "m3", "hello");
        let conversation = next(&mut asked).await;
        next(&mut probe.delivered).await;
        agent.shutdown().await;
        assert!(conversation.iter().any(
            |entry| matches!(entry, Entry::Summarized { kept, text } if kept.id.as_str() == "m2" && text == "earlier things")
        ));
    });
}

const CACHE: Duration = Duration::from_secs(300);

async fn quiet_agent(
    app: Arc<FakeChannel>,
    asked: mpsc::UnboundedSender<Vec<Entry>>,
    summaries: mpsc::UnboundedSender<SummaryRequest>,
) -> Agent {
    let mut ports = ports(app, Vec::new());
    ports.model = Arc::new(SummarizingModel {
        complete: model(move |request| {
            let thread = last_heard(&request);
            let _ = asked.send(request.conversation);
            say(thread, "ok")
        }),
        summarize: Box::new(move |request| {
            let _ = summaries.send(request);
            Box::pin(async { Ok(String::from("earlier things")) })
        }),
        cache: Some(CACHE),
    });
    Agent::spawn(config(Duration::from_secs(1)), ports)
        .await
        .expect("valid")
}

#[test]
fn a_quiet_conversation_is_summarized_with_the_tools_just_before_the_cache_runs_out() {
    block_on(async {
        time::pause();
        let (app, mut probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let (summaries_tx, mut summaries) = mpsc::unbounded_channel();
        let agent = quiet_agent(app, asked_tx, summaries_tx).await;
        owner_says(&probe, "m0", &"가".repeat(80_000));
        next(&mut asked).await;
        next(&mut probe.delivered).await;
        owner_says(&probe, "m1", "short");
        next(&mut asked).await;
        next(&mut probe.delivered).await;
        let sent = time::Instant::now();

        let request = summaries.recv().await.expect("a summary");

        let waited = sent.elapsed();
        agent.shutdown().await;
        assert!(waited >= CACHE - Duration::from_secs(31), "{waited:?}");
        assert!(waited < CACHE, "{waited:?}");
        let branch = request.branch.expect("asked as the next turn");
        assert_eq!(branch.kept.id.as_str(), "m1");
        assert_eq!(branch.request.tools.len(), 1);
    });
}

#[test]
fn a_reply_asked_before_the_wait_ends_starts_it_over() {
    block_on(async {
        time::pause();
        let (app, mut probe) = FakeChannel::new("app");
        let (asked_tx, mut asked) = mpsc::unbounded_channel();
        let (summaries_tx, mut summaries) = mpsc::unbounded_channel();
        let agent = quiet_agent(app, asked_tx, summaries_tx).await;
        owner_says(&probe, "m0", &"가".repeat(80_000));
        next(&mut asked).await;
        next(&mut probe.delivered).await;
        time::sleep(CACHE / 2).await;
        owner_says(&probe, "m1", "short");
        next(&mut asked).await;
        next(&mut probe.delivered).await;
        let sent = time::Instant::now();

        summaries.recv().await.expect("a summary");

        let waited = sent.elapsed();
        agent.shutdown().await;
        assert!(waited >= CACHE - Duration::from_secs(31), "{waited:?}");
        assert!(summaries.try_recv().is_err(), "one summary");
    });
}

#[test]
fn two_topics_run_concurrently_and_tools_see_their_own_topic() {
    block_on(async {
        let (app, mut probe) = FakeChannel::new("app");
        let store = Arc::new(MemoryStore::default());
        let seen_topics = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
        let seen_in_tool = Arc::clone(&seen_topics);
        let toolbox = Arc::new(FnToolbox(Box::new(move |_| {
            let topic = crate::tool::topic();
            seen_in_tool.lock().expect("unpoisoned").push(topic.clone());
            Box::pin(async move {
                Ok(ToolOutput::from(
                    topic.unwrap_or_else(|| String::from("default")),
                ))
            })
        })));
        let model = Arc::new(FnModel(Box::new(|request: ModelRequest| {
            let has_tool_result = request
                .conversation
                .iter()
                .any(|entry| matches!(entry, Entry::ToolReturned { .. }));
            let reply = if has_tool_result {
                let text = request
                    .topic
                    .clone()
                    .unwrap_or_else(|| String::from("default"));
                ModelReply {
                    actions: vec![Action::Say {
                        thread: ThreadRef::new(0),
                        content: Content::parse(format!("reply:{text}")).expect("non-empty"),
                        privately: false,
                    }],
                    trace: None,
                    unsent: None,
                    more: false,
                }
            } else {
                ModelReply {
                    actions: vec![Action::UseTool(ToolCall {
                        id: ToolCallId::new("c1"),
                        name: String::from("read_file"),
                        input: String::from("{}"),
                    })],
                    trace: None,
                    unsent: None,
                    more: false,
                }
            };
            Box::pin(async move { Ok(reply) })
        })));
        let mut ports = ports(app, Vec::new());
        ports.model = model;
        ports.toolbox = toolbox;
        ports.records = store.clone();
        let agent = Agent::spawn(config(Duration::from_secs(5)), ports)
            .await
            .expect("spawned");

        let mut dev = incoming("m-dev", "dev", "owner", "build");
        dev.topic = Some(String::from("dev"));
        probe.say.send(dev).expect("sent");
        probe
            .say
            .send(incoming("m-main", "main", "owner", "hello"))
            .expect("sent");

        let mut replies = vec![
            next(&mut probe.delivered).await,
            next(&mut probe.delivered).await,
        ];
        replies.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        assert_eq!(
            replies,
            vec![
                (Place::new("dev"), String::from("reply:dev")),
                (Place::new("main"), String::from("reply:default")),
            ]
        );
        agent.shutdown().await;

        let mut topics = seen_topics.lock().expect("unpoisoned").clone();
        topics.sort();
        assert_eq!(topics, vec![None, Some(String::from("dev"))]);

        let saved = store.records.lock().expect("unpoisoned");
        assert!(saved.iter().any(|r| r.topic.is_none()));
        assert!(saved.iter().any(|r| r.topic.as_deref() == Some("dev")));
    });
}

#[test]
fn another_agent_goes_on_while_a_tool_of_the_one_that_stopped_still_runs() {
    block_on(async {
        let store = Arc::new(MemoryStore {
            append_delay: Duration::from_millis(50),
            ..MemoryStore::default()
        });
        let (app, probe) = FakeChannel::new("app");
        let (started_tx, mut started) = mpsc::unbounded_channel();
        let (release_tx, release) = oneshot::channel::<()>();
        let release = Arc::new(Mutex::new(Some(release)));
        let (seen_tx, _seen) = mpsc::unbounded_channel();
        let mut first = ports(app, Vec::new());
        first.records = Arc::clone(&store) as _;
        first.model = Arc::new(tool_then_report(seen_tx));
        first.toolbox = Arc::new(FnToolbox(Box::new(move |_| {
            let release = release.lock().expect("unpoisoned").take();
            let started = started_tx.clone();
            Box::pin(async move {
                let _ = started.send(());
                if let Some(release) = release {
                    let _ = release.await;
                }
                Ok(ToolOutput::from("done"))
            })
        })));
        let agent = Agent::spawn(config(Duration::from_secs(5)), first)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "read it");
        next(&mut started).await;

        let mut stopped = agent.hand_off().await;

        assert_eq!(stopped.left.len(), 1);
        let (app, mut probe) = FakeChannel::new("app");
        let mut next_ports = ports(app, Vec::new());
        next_ports.records = Arc::clone(&store) as _;
        next_ports.model = Arc::new(model(|request| {
            let results: Vec<&str> = request
                .conversation
                .iter()
                .filter_map(|entry| match entry {
                    Entry::ToolReturned { result, .. } => Some(match result {
                        Ok(output) => output.text.as_str(),
                        Err(_) => "unknown",
                    }),
                    _ => None,
                })
                .collect();
            say(last_heard(&request), &results.join(", "))
        }));
        let agent = Agent::spawn(config(Duration::from_secs(5)), next_ports)
            .await
            .expect("valid");
        assert_eq!(next(&mut probe.delivered).await.1, "unknown");
        owner_says(&probe, "m2", "are you there?");
        assert_eq!(next(&mut probe.delivered).await.1, "unknown");

        release_tx.send(()).expect("the tool still runs");

        let late = stopped.late().await.expect("what came of the call");
        assert!(
            stored(&store)
                .iter()
                .any(|entry| matches!(entry, Entry::ToolReturned { result: Ok(_), .. })),
            "it is stored before another agent takes it as recorded"
        );
        assert!(stopped.late().await.is_none());
        assert_eq!(agent.takeovers().take(late).await, Delivered::Taken);
        assert_eq!(next(&mut probe.delivered).await.1, "unknown, done");
        agent.shutdown().await;
        let done = stored(&store)
            .iter()
            .filter(|entry| matches!(entry, Entry::ToolReturned { result: Ok(_), .. }))
            .count();
        assert_eq!(
            done, 1,
            "the agent that ran the call recorded what came of it"
        );
    });
}

#[test]
fn a_message_that_comes_while_the_agent_stops_is_recorded_and_the_next_agent_answers_it() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        let (app, probe) = FakeChannel::new("app");
        let mut first = ports(app, Vec::new());
        first.records = Arc::clone(&store) as _;
        let agent = Agent::spawn(config(Duration::from_secs(1)), first)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "are you there?");

        let mut left = agent.hand_off().await.left;

        assert!(
            matches!(&stored(&store)[..], [Entry::Heard { message, .. }] if message.id.as_str() == "m1"),
            "{:?}",
            stored(&store)
        );
        let (app, mut probe) = FakeChannel::new("app");
        let mut next_ports = ports(app, Vec::new());
        next_ports.model = Arc::new(model(|request| say(last_heard(&request), "yes")));
        let agent = Agent::spawn(config(Duration::from_secs(1)), next_ports)
            .await
            .expect("valid");
        assert_eq!(
            agent.takeovers().take(left.remove(0)).await,
            Delivered::Taken
        );
        assert_eq!(next(&mut probe.delivered).await.1, "yes");
        agent.shutdown().await;
    });
}

#[test]
fn what_an_agent_heard_last_is_recorded_even_when_a_delivery_took_all_the_time_to_stop() {
    block_on(async {
        time::pause();
        let limit = Duration::from_secs(1);
        let store = Arc::new(MemoryStore {
            append_delay: limit / 4,
            ..MemoryStore::default()
        });
        let (app, probe) = FakeChannel::slow("app", limit * 100);
        let mut ports = ports(app, Vec::new());
        ports.records = Arc::clone(&store) as _;
        ports.model = Arc::new(model(|request| say(last_heard(&request), "yes")));
        let agent = Agent::spawn(config(limit), ports).await.expect("valid");
        owner_says(&probe, "m1", "are you there?");
        time::sleep(limit * 3).await;
        owner_says(&probe, "m2", "still?");

        let left = agent.hand_off().await.left;

        assert!(
            stored(&store).iter().any(
                |entry| matches!(entry, Entry::Heard { message, .. } if message.id.as_str() == "m2")
            ),
            "{:?}",
            stored(&store)
        );
        assert_eq!(left.len(), 1);
    });
}

#[test]
fn the_end_of_left_work_that_nobody_heard_yet_is_recorded_as_the_agent_stops() {
    block_on(async {
        let store = Arc::new(MemoryStore::default());
        let (app, mut probe) = FakeChannel::new("app");
        let mut ports = ports(app, Vec::new());
        ports.records = Arc::clone(&store) as _;
        ports.ends = Arc::new(EndedUnheard);
        ports.model = Arc::new(model(|request| match tool_result(&request) {
            Some(_) => say(last_heard(&request), "it goes on"),
            None => ModelReply {
                actions: vec![tool_call()],
                ..silence()
            },
        }));
        ports.toolbox = Arc::new(FnToolbox(Box::new(|_| {
            Box::pin(async {
                Ok(ToolOutput {
                    running: Some(Running {
                        id: String::from("c1"),
                        pc: None,
                    }),
                    ..ToolOutput::from("still running")
                })
            })
        })));
        let agent = Agent::spawn(config(Duration::from_secs(1)), ports)
            .await
            .expect("valid");
        owner_says(&probe, "m1", "build it");
        assert_eq!(next(&mut probe.delivered).await.1, "it goes on");

        let _ = agent.quit().await;

        let ends = stored(&store)
            .iter()
            .filter(|entry| matches!(entry, Entry::ToolReturned { result: Err(_), .. }))
            .count();
        assert_eq!(ends, 1, "{:?}", stored(&store));
    });
}
