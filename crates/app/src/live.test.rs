use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::lease::RENEW;
use dotori_connectors::peer::lease::TTL;
use dotori_core::llm::ModelReply;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use dotori_link::Identity;

use serde_json::Value;
use serde_json::json;

use crate::handoff::Handoff;
use crate::room_cards::RoomCards;
use crate::settings::kept_at;

use super::*;

struct Named(&'static str, Mutex<Vec<&'static str>>);

impl Model for Named {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.1.lock().expect("unpoisoned").push(self.0);
        Box::pin(async { Err(ModelError::other("only the call is counted")) })
    }

    fn summarize(&self, _: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let name = self.0;
        Box::pin(async move { Ok(String::from(name)) })
    }
}

struct Roomy(Room);

impl Model for Roomy {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(async { Err(ModelError::other("unused")) })
    }

    fn room(&self) -> Room {
        self.0
    }
}

fn request() -> ModelRequest {
    ModelRequest {
        conversation: Vec::new(),
        tools: Vec::new(),
        context: None,
        attached: Vec::new(),
        time_zone: None,
        topic: None,
    }
}

fn summary_request() -> SummaryRequest {
    SummaryRequest {
        previous: None,
        conversation: Vec::new(),
        time_zone: None,
        branch: None,
    }
}

#[tokio::test]
async fn a_model_the_settings_cannot_build_fails_each_request_with_why() {
    let model = Unbuilt(ModelError::other("set ANTHROPIC_API_KEY"));

    let failed = model.complete(request()).await.expect_err("no model");

    assert_eq!(failed.detail, "set ANTHROPIC_API_KEY");
}

#[tokio::test]
async fn a_model_the_settings_cannot_build_fails_a_summary_with_why_too() {
    let model = Unbuilt(ModelError::other("set ANTHROPIC_API_KEY"));

    let failed = model
        .summarize(summary_request())
        .await
        .expect_err("no model");

    assert_eq!(failed.detail, "set ANTHROPIC_API_KEY");
}

#[tokio::test]
async fn the_next_summary_is_asked_of_the_model_swapped_in() {
    let first = Arc::new(Named("first", Mutex::new(Vec::new())));
    let second = Arc::new(Named("second", Mutex::new(Vec::new())));
    let live = LiveModel::new(Arc::clone(&first) as Arc<dyn Model>);

    let before = live.summarize(summary_request()).await.expect("summary");
    live.swap(Arc::clone(&second) as Arc<dyn Model>);
    let after = live.summarize(summary_request()).await.expect("summary");

    assert_eq!((before.as_str(), after.as_str()), ("first", "second"));
}

#[tokio::test]
async fn the_next_request_goes_to_the_model_swapped_in() {
    let first = Arc::new(Named("first", Mutex::new(Vec::new())));
    let second = Arc::new(Named("second", Mutex::new(Vec::new())));
    let live = LiveModel::new(Arc::clone(&first) as Arc<dyn Model>);

    let _ = live.complete(request()).await;
    live.swap(Arc::clone(&second) as Arc<dyn Model>);
    let _ = live.complete(request()).await;

    assert_eq!(*first.1.lock().expect("unpoisoned"), ["first"]);
    assert_eq!(*second.1.lock().expect("unpoisoned"), ["second"]);
}

#[test]
fn the_room_follows_the_model_swapped_in() {
    let wide = Room::for_window(400_000, 16_000);
    let live = LiveModel::new(Arc::new(Roomy(Room::DEFAULT)));
    assert_eq!(live.room(), Room::DEFAULT);

    live.swap(Arc::new(Roomy(wide)));

    assert_eq!(live.room(), wide);
}

#[test]
fn turning_a_channel_on_changes_its_fingerprint_alone_and_the_model_changes_none() {
    let root = std::env::temp_dir().join(format!("dotori-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let vault = Vault::without_keychain(&root);
    let parse = |parts: Value| serde_json::from_value::<Settings>(parts).expect("settings");

    let alone = channels_of(&parse(json!({})), &vault);
    let other_model = channels_of(
        &parse(json!({"model": {"provider": "anthropic", "model": "claude-opus-5-5"}})),
        &vault,
    );
    let telegram = channels_of(&parse(json!({"telegram": {"owner": 42}})), &vault);

    assert_eq!(alone, other_model);
    let differ: Vec<&str> = alone
        .iter()
        .zip(&telegram)
        .filter(|(before, after)| before != after)
        .map(|(before, _)| before.0)
        .collect();
    assert_eq!(differ, [TELEGRAM]);
    let _ = std::fs::remove_dir_all(&root);
}

struct Idle;

impl SubSessionRunner for Idle {
    fn run(&self, _: SubSessionSpec) -> BoxFuture<'_, dotori_core::sub_session::SubSessionReply> {
        Box::pin(async { SubSessionOutcome::Finished(String::new()).into() })
    }
}

fn settings() -> Value {
    json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://127.0.0.1:1/v1",
            "model": "m"
        }
    })
}

fn named_desk() -> Value {
    let mut parts = settings();
    parts["pc"] = json!({"name": "desk"});
    parts
}

fn followed(name: &str, relayed_at: Option<Looked>, reloads: &Arc<AtomicUsize>) -> Followed {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root };
    kept_at(&home.settings(), settings());
    let reloads = Arc::clone(reloads);
    Followed {
        vault: Arc::new(Vault::new(&home)),
        home,
        main: LiveModel::new(Arc::new(Unbuilt(ModelError::other("")))),
        sub_sessions: Arc::new(HandedOff::new(
            Arc::new(Handoff::default()),
            Arc::new(Idle),
            Arc::default(),
        )),
        build_sub_sessions: Box::new(|_| Arc::new(Idle)),
        slots: Arc::new(ChannelSlots::new().expect("slots")),
        relayed_at,
        reload: Some(Arc::new(move |_| {
            reloads.fetch_add(1, Ordering::SeqCst);
        })),
        memory: None,
        keeper: Arc::default(),
        fleet: Arc::default(),
        meter: None,
        asking: None,
    }
}

async fn waited_for(reloads: &AtomicUsize, count: usize) -> bool {
    for _ in 0..40 {
        if reloads.load(Ordering::SeqCst) >= count {
            return true;
        }
        time::sleep(Duration::from_millis(100)).await;
    }
    false
}

#[tokio::test]
async fn a_change_made_while_the_servers_connected_is_relayed_again_and_none_made_is_not() {
    let reloads = Arc::new(AtomicUsize::new(0));
    let unchanged = followed("live-same", None, &reloads);
    let before = looked(&unchanged.home.settings(), &unchanged.vault);
    let home = unchanged.home.clone();
    let following = tokio::spawn(follow(Followed {
        relayed_at: Some(before),
        ..unchanged
    }));

    time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        reloads.load(Ordering::SeqCst),
        0,
        "nothing changed since the servers were relayed"
    );

    kept_at(&home.settings(), named_desk());
    assert!(waited_for(&reloads, 1).await, "a later change is relayed");
    following.abort();

    let reloads = Arc::new(AtomicUsize::new(0));
    let stale = followed("live-late", None, &reloads);
    let before = looked(&stale.home.settings(), &stale.vault);
    kept_at(&stale.home.settings(), named_desk());
    let following = tokio::spawn(follow(Followed {
        relayed_at: Some(before),
        ..stale
    }));
    assert!(
        waited_for(&reloads, 1).await,
        "a change made after the stamps were taken is relayed"
    );
    following.abort();
}

#[tokio::test]
async fn cards_name_this_pc_as_the_settings_call_it_now() {
    let app = Arc::new(AppChannel::bind().expect("bound").0);
    let asking = Arc::new(Asking::new(
        Settings::default().asked(),
        Arc::new(crate::idle::NoTools),
        Arc::clone(&app),
        RoomCards::new(app).0,
    ));
    asking.on_pc(String::from("attic"));
    let followed = Followed {
        asking: Some(Arc::clone(&asking)),
        ..followed("live-named", None, &Arc::default())
    };
    kept_at(&followed.home.settings(), named_desk());
    let settings = Settings::load(&followed.home.settings()).expect("settings");

    apply(&followed, &settings, false);

    assert_eq!(asking.here().as_deref(), Some("desk"));
}

#[test]
fn a_look_whose_settings_did_not_read_is_read_again_and_told_of_once() {
    let mut looks = Looks::default();
    let (first, second) = ((Some(1), Some(1)), (Some(2), Some(1)));
    assert!(looks.differs(first));
    assert!(!looks.took(first, true));
    assert!(!looks.differs(first));

    assert!(looks.differs(second));
    assert!(looks.took(second, false), "told of the first time");
    assert!(looks.differs(second), "it is read again at the next look");
    assert!(!looks.took(second, false), "and not told of again");
    assert!(!looks.took(second, true));
    assert!(!looks.differs(second));
}

#[test]
fn a_server_that_asks_lets_its_reading_tools_through_but_the_tools_that_always_ask_still_wait() {
    let settings: Settings = serde_json::from_value(json!({
        "mcp": [
            {"name": "mail", "url": "http://x", "ask": "changes"},
            {"name": "cal", "url": "http://y"}
        ]
    }))
    .expect("settings");

    let asked = asked(&settings);

    assert!(asked.needs("mail__send", false));
    assert!(!asked.needs("mail__read", true));
    assert!(!asked.needs("cal__list", false));
    assert!(
        asked.needs(crate::forget::FORGET, true),
        "a tool that always asks still does, whatever it is said to do"
    );
}

#[test]
fn commands_and_file_changes_go_to_the_judge_unless_the_owner_makes_them_ask() {
    let by_default = asked(&Settings::default());
    let made_to_ask = asked(&Settings {
        commands_ask: true,
        ..Settings::default()
    });

    for tool in crate::confirm::COMMANDS {
        assert!(!by_default.needs(tool, false), "{tool} does not ask");
        assert!(by_default.judges(tool, false), "{tool} is judged");
        assert!(!made_to_ask.judges(tool, false), "{tool} only asks");
        assert!(made_to_ask.needs(tool, false), "{tool} asks once told to");
    }
    assert!(by_default.needs(crate::forget::FORGET, false));
}

#[test]
fn a_pc_that_joined_another_finishes_first_run_once_what_it_took_makes_a_model() {
    let reloads = Arc::new(AtomicUsize::new(0));
    let joined = followed("live-joined", None, &reloads);
    let store = PcStore::new(&joined.home);
    first_run::write(&store, FirstRun::Joined).expect("joined");

    kept_at(
        &joined.home.settings(),
        json!({"model": {"provider": "anthropic"}}),
    );
    apply(
        &joined,
        &Settings::load(&joined.home.settings()).expect("loaded"),
        false,
    );
    assert_eq!(first_run::read(&store), FirstRun::Joined, "no key came yet");

    kept_at(&joined.home.settings(), settings());
    apply(
        &joined,
        &Settings::load(&joined.home.settings()).expect("loaded"),
        false,
    );
    assert_eq!(first_run::read(&store), FirstRun::Done);
    let _ = std::fs::remove_dir_all(&joined.home.root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_joined_another_leaves_the_main_session_free_until_what_it_took_makes_a_model() {
    let reloads = Arc::new(AtomicUsize::new(0));
    let joined = followed("live-joined-main", None, &reloads);
    let store = PcStore::new(&joined.home);
    first_run::write(&store, FirstRun::Joined).expect("joined");
    let (hub, _heard) = Hub::start(HubConfig {
        identity: Identity::generate().expect("key"),
        device: String::from("joined"),
        name: String::from("joined"),
        address: None,
        listen: None,
        keep: Arc::new(KeptInMemory::default()),
    })
    .await
    .expect("started");
    let keeper = Keeper::start(Arc::clone(&hub), hub.own().to_owned(), &[]);
    let _ = joined.keeper.set(Arc::clone(&keeper));

    kept_at(
        &joined.home.settings(),
        json!({"model": {"provider": "anthropic"}}),
    );
    let standing = apply(
        &joined,
        &Settings::load(&joined.home.settings()).expect("loaded"),
        false,
    );
    claim_main(&joined, standing);
    time::sleep(RENEW * 2).await;
    assert!(
        !keeper.holds(MAIN_JOB),
        "no PC holds the main session, yet one without a model leaves it"
    );

    kept_at(&joined.home.settings(), settings());
    let standing = apply(
        &joined,
        &Settings::load(&joined.home.settings()).expect("loaded"),
        false,
    );
    claim_main(&joined, standing);
    let mut waited = Duration::ZERO;
    while !keeper.holds(MAIN_JOB) {
        assert!(
            waited < TTL * 2,
            "the main session is taken once a model is made"
        );
        time::sleep(Duration::from_millis(100)).await;
        waited += Duration::from_millis(100);
    }
    let _ = std::fs::remove_dir_all(&joined.home.root);
}

#[test]
fn a_pc_whose_settings_make_no_model_leaves_the_main_session_to_one_that_can() {
    let standing = |joining, built| Standing { joining, built };

    assert!(standing(false, true).claims(true));
    assert!(!standing(false, false).claims(true));
    assert!(standing(false, false).claims(false));
    assert!(!standing(true, true).claims(false));
}

#[tokio::test]
async fn an_agent_on_no_pc_fails_every_call_as_no_agent() {
    let model = unbuilt(&crate::settings::ModelError::NoAgent(
        crate::settings::RunnerKind::Codex,
    ));

    let failed = model
        .summarize(SummaryRequest {
            previous: None,
            conversation: Vec::new(),
            time_zone: None,
            branch: None,
        })
        .await
        .expect_err("no model");

    assert_eq!(failed.failure, Failure::NoAgent);
}
