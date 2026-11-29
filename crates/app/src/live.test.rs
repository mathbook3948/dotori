use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_core::llm::ModelReply;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;

use crate::handoff::Handoff;

use super::*;

struct Named(&'static str, Mutex<Vec<&'static str>>);

impl Model for Named {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.1.lock().expect("unpoisoned").push(self.0);
        Box::pin(async {
            Err(ModelError {
                detail: String::from("only the call is counted"),
            })
        })
    }

    fn summarize(&self, _: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let name = self.0;
        Box::pin(async move { Ok(String::from(name)) })
    }
}

struct Roomy(Room);

impl Model for Roomy {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(async {
            Err(ModelError {
                detail: String::from("unused"),
            })
        })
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
        time_zone: None,
    }
}

fn summary_request() -> SummaryRequest {
    SummaryRequest {
        previous: None,
        conversation: Vec::new(),
        time_zone: None,
    }
}

#[tokio::test]
async fn a_model_the_settings_cannot_build_fails_each_request_with_why() {
    let model = Unbuilt(String::from("set ANTHROPIC_API_KEY"));

    let failed = model.complete(request()).await.expect_err("no model");

    assert_eq!(failed.detail, "set ANTHROPIC_API_KEY");
}

#[tokio::test]
async fn a_model_the_settings_cannot_build_fails_a_summary_with_why_too() {
    let model = Unbuilt(String::from("set ANTHROPIC_API_KEY"));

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
    let vault = Vault::new(&root);
    let parse = |text: &str| toml::from_str::<Settings>(text).expect("settings");

    let alone = channels_of(&parse(""), &vault);
    let other_model = channels_of(
        &parse("[model]\nprovider = \"anthropic\"\nmodel = \"claude-opus-5-5\"\n"),
        &vault,
    );
    let telegram = channels_of(&parse("[telegram]\nowner = 42\n"), &vault);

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
    fn run(&self, _: SubSessionSpec) -> BoxFuture<'_, SubSessionOutcome> {
        Box::pin(async { SubSessionOutcome::Finished(String::new()) })
    }
}

const SETTINGS: &str = "[model]\nprovider = \"openai-compatible\"\nbase_url = \"http://127.0.0.1:1/v1\"\nmodel = \"m\"\n";

fn followed(name: &str, relayed_at: Option<Looked>, reloads: &Arc<AtomicUsize>) -> Followed {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    std::fs::write(root.join("settings.toml"), SETTINGS).expect("settings");
    let home = Home { root };
    let reloads = Arc::clone(reloads);
    Followed {
        vault: Arc::new(Vault::new(&home.root)),
        home,
        main: LiveModel::new(Arc::new(Unbuilt(String::new()))),
        sub: LiveModel::new(Arc::new(Unbuilt(String::new()))),
        sub_sessions: Arc::new(HandedOff::new(Arc::new(Handoff::default()), Arc::new(Idle))),
        build_sub_sessions: Box::new(|_| Arc::new(Idle)),
        slots: Arc::new(ChannelSlots::new().expect("slots")),
        relayed_at,
        reload: Some(Arc::new(move |_| {
            reloads.fetch_add(1, Ordering::SeqCst);
        })),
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

    std::fs::write(
        home.settings(),
        format!("{SETTINGS}\n[pc]\nname = \"desk\"\n"),
    )
    .expect("edited");
    assert!(waited_for(&reloads, 1).await, "a later change is relayed");
    following.abort();

    let reloads = Arc::new(AtomicUsize::new(0));
    let stale = followed("live-late", None, &reloads);
    let before = looked(&stale.home.settings(), &stale.vault);
    std::fs::write(
        stale.home.settings(),
        format!("{SETTINGS}\n[pc]\nname = \"desk\"\n"),
    )
    .expect("edited while connecting");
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

#[test]
fn a_confirm_entry_no_server_offers_closes_its_server_while_a_matched_one_asks_for_that_tool_alone()
{
    let settings: Settings = toml::from_str(&format!(
        "{SETTINGS}\n[[mcp]]\nname = \"mail\"\nurl = \"http://x\"\nconfirm = [\"send\"]\n\n[[mcp]]\nname = \"cal\"\nurl = \"http://y\"\nconfirm = [\"drop\"]\n"
    ))
    .expect("settings");

    let asked = asked_among(
        &settings,
        ["mail__send", "mail__read", "cal__list"].into_iter(),
    );

    assert!(asked.needs("mail__send"));
    assert!(!asked.needs("mail__read"), "only the named tool asks");
    assert!(
        asked.needs("cal__list"),
        "a typo leaves the whole server asking"
    );
    assert!(
        asked.needs(crate::forget::FORGET),
        "the tools that always ask still do"
    );
}
