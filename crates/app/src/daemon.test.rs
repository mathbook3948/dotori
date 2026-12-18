use std::fs;
use std::future;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_core::clock::now_ms;
use serde_json::Value;
use serde_json::json;
use tokio::sync::oneshot;

use super::*;
use crate::settings::kept_at;
use crate::vault::Shown;

fn no_key_needed() -> Value {
    json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://127.0.0.1:1/v1",
            "model": "m"
        }
    })
}

fn home_needing_a_key(name: &str) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("a home");
    let home = Home { root };
    kept_at(
        &home.settings(),
        json!({"model": {"provider": "anthropic"}}),
    );
    home
}

#[test]
fn a_provider_is_chosen_by_id_or_the_first_one() {
    let provider = |id: &str, kind| Provider {
        id: id.to_owned(),
        kind,
        command: None,
        model: None,
        account: None,
    };
    let entries = vec![
        provider("claude-id", RunnerKind::ClaudeCode),
        provider("codex-id", RunnerKind::Codex),
    ];

    let first = Providers::entry_for(&entries, None).expect("the first one");
    let named = Providers::entry_for(&entries, Some("codex-id")).expect("the named one");
    let unknown = Providers::entry_for(&entries, Some("Codex")).expect_err("a label is no id");
    let none = Providers::entry_for(&[], None).expect_err("no provider");

    assert_eq!(first.id, "claude-id");
    assert_eq!(named.id, "codex-id");
    assert!(unknown.contains("list_providers"), "{unknown}");
    assert!(none.contains("no sub-session provider"), "{none}");
}

#[tokio::test]
async fn a_daemon_whose_key_went_missing_waits_and_starts_with_the_settings_saved_meanwhile() {
    let home = home_needing_a_key("waits");
    first_run::write(&PcStore::new(&home), FirstRun::Done).expect("first run");
    let vault = Vault::new(&home);
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();
    let mut waiting = std::pin::pin!(model_when_set_up(
        &home,
        &vault,
        None,
        None::<fn()>,
        &mut stop,
        &mut quit,
    ));

    tokio::select! {
        _ = &mut waiting => panic!("returned without a key"),
        () = time::sleep(Duration::from_millis(200)) => {}
    }

    kept_at(&home.settings(), no_key_needed());
    let started = time::timeout(Duration::from_secs(10), &mut waiting)
        .await
        .expect("started once the settings need no key")
        .expect("no error");

    assert!(matches!(started, Keyed::Ready(..)));
    let _ = fs::remove_dir_all(&home.root);
}

fn home_set_up_to(name: &str, settings: Value, first_run: FirstRun) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("a home");
    let home = Home { root };
    kept_at(&home.settings(), settings);
    first_run::write(&PcStore::new(&home), first_run).expect("first run");
    home
}

#[tokio::test]
async fn the_daemon_does_not_start_after_the_key_step_alone() {
    let home = home_set_up_to("key-alone", no_key_needed(), FirstRun::At(Step::Look));
    let vault = Vault::new(&home);
    let asked = AtomicBool::new(false);
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();
    let mut waiting = std::pin::pin!(model_when_set_up(
        &home,
        &vault,
        None,
        Some(|| asked.store(true, Ordering::SeqCst)),
        &mut stop,
        &mut quit,
    ));

    tokio::select! {
        _ = &mut waiting => panic!("started before first run was done"),
        () = time::sleep(Duration::from_millis(200)) => {}
    }

    assert!(
        asked.load(Ordering::SeqCst),
        "a window is asked to walk the owner through"
    );
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn the_daemon_starts_once_first_run_is_done_with_the_name_and_channels_chosen() {
    let home = home_set_up_to("walked", no_key_needed(), FirstRun::At(Step::Look));
    let vault = Vault::new(&home);
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();
    let mut waiting = std::pin::pin!(model_when_set_up(
        &home,
        &vault,
        None,
        Some(|| {}),
        &mut stop,
        &mut quit,
    ));
    tokio::select! {
        _ = &mut waiting => panic!("started before first run was done"),
        () = time::sleep(Duration::from_millis(200)) => {}
    }

    let mut parts = no_key_needed();
    parts["telegram"] = json!({"owner": 12345});
    parts["assistant"] = json!({"name": "별"});
    kept_at(&home.settings(), parts);
    first_run::write(&PcStore::new(&home), FirstRun::Done).expect("done");
    let started = time::timeout(Duration::from_secs(10), &mut waiting)
        .await
        .expect("started once first run was done")
        .expect("no error");

    let Keyed::Ready(settings, _) = started else {
        panic!("stopped instead of starting");
    };
    assert_eq!(
        settings
            .assistant
            .and_then(|assistant| assistant.name)
            .as_deref(),
        Some("별")
    );
    assert_eq!(
        settings.telegram.and_then(|telegram| telegram.owner),
        Some(12345)
    );
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn an_install_from_before_first_run_with_a_key_starts_at_once() {
    let home = home_set_up_to("upgraded", no_key_needed(), FirstRun::Unbegun);
    let vault = Vault::new(&home);
    let asked = AtomicBool::new(false);
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();

    let started = time::timeout(
        Duration::from_secs(1),
        model_when_set_up(
            &home,
            &vault,
            None,
            Some(|| asked.store(true, Ordering::SeqCst)),
            &mut stop,
            &mut quit,
        ),
    )
    .await
    .expect("started at once")
    .expect("no error");

    assert!(matches!(started, Keyed::Ready(..)));
    assert!(
        !asked.load(Ordering::SeqCst),
        "no window walks an install already set up"
    );
    assert_eq!(first_run::read(&PcStore::new(&home)), FirstRun::Done);
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn a_first_run_without_a_key_is_begun_at_the_greeting() {
    let home = home_needing_a_key("begun");
    let vault = Vault::new(&home);
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();
    let waiting = model_when_set_up(&home, &vault, None, Some(|| {}), &mut stop, &mut quit);

    let _ = time::timeout(Duration::from_millis(200), waiting).await;

    assert_eq!(
        first_run::read(&PcStore::new(&home)),
        FirstRun::At(Step::Welcome)
    );
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn quitting_ends_the_wait_for_a_key() {
    let home = home_needing_a_key("quits");
    let vault = Vault::new(&home);
    let (quit_now, quitting) = oneshot::channel::<()>();
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = Box::pin(async {
        let _ = quitting.await;
    });

    let (ended, ()) = tokio::join!(
        time::timeout(
            Duration::from_secs(10),
            model_when_set_up(&home, &vault, None, None::<fn()>, &mut stop, &mut quit)
        ),
        async {
            time::sleep(Duration::from_millis(200)).await;
            let _ = quit_now.send(());
        }
    );

    assert!(matches!(ended, Ok(Ok(Keyed::Stopped(Ok(()))))));
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn a_stop_signal_ends_the_wait_with_what_it_reports() {
    let home = home_needing_a_key("stops");
    let vault = Vault::new(&home);
    let mut stop = Box::pin(async {
        time::sleep(Duration::from_millis(200)).await;
        Err(String::from("no signal handler"))
    });
    let mut quit = future::pending::<()>();

    let ended = time::timeout(
        Duration::from_secs(10),
        model_when_set_up(&home, &vault, None, None::<fn()>, &mut stop, &mut quit),
    )
    .await
    .expect("ended");

    assert!(matches!(ended, Ok(Keyed::Stopped(Err(message))) if message == "no signal handler"));
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn settings_that_cannot_be_read_end_the_wait_with_an_error() {
    let root = std::env::temp_dir().join(format!("dotori-broken-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("a home");
    let home = Home { root };
    fs::create_dir_all(home.settings().parent().expect("a folder")).expect("a data folder");
    fs::write(home.settings(), "[model\n").expect("settings");
    let vault = Vault::new(&home);
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();

    let ended = model_when_set_up(&home, &vault, None, None::<fn()>, &mut stop, &mut quit).await;

    assert!(ended.is_err());
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn a_daemon_in_first_run_starts_with_the_model_and_key_another_pc_sends_at_any_time() {
    let key = crate::settings::ANTHROPIC_KEY;
    let other = home_set_up_to(
        "joined-other",
        json!({"model": {"provider": "anthropic", "model": "claude-from-the-other-pc"}}),
        FirstRun::Done,
    );
    let other_vault = Vault::without_keychain(&other.root);
    other_vault
        .set(key, "sk-from-the-other-pc", now_ms())
        .expect("kept there");
    let home = home_needing_a_key("joined");
    first_run::write(&PcStore::new(&home), FirstRun::At(Step::Welcome)).expect("first run");
    let vault = Arc::new(Vault::without_keychain(&home.root));
    let (send, heard) = mpsc::unbounded_channel();
    let mut rest = take_shared(
        heard,
        PcStore::new(&home),
        Arc::new(SettingsCopies::new(home.settings())),
        Arc::clone(&vault),
    );
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();
    let mut waiting = std::pin::pin!(model_when_set_up(
        &home,
        &vault,
        None,
        None::<fn()>,
        &mut stop,
        &mut quit,
    ));
    tokio::select! {
        _ = &mut waiting => panic!("started without a key"),
        () = time::sleep(Duration::from_millis(200)) => {}
    }

    let from = |message: serde_json::Value| Heard {
        public_key: String::from("aa"),
        device: String::from("other"),
        message,
    };
    let shared =
        crate::settings_copies::Shared::of(&Settings::load(&other.settings()).expect("there"));
    let times = crate::settings_copies::Times {
        model: 1,
        ..Default::default()
    };
    send.send(from(serde_json::json!({ "kind": "linked" })))
        .expect("sent");
    send.send(from(
        serde_json::json!({ "kind": "settings", "times": times, "shared": shared }),
    ))
    .expect("sent");
    send.send(from(
        serde_json::json!({ "kind": "vault", "secrets": other_vault.copy().expect("copied") }),
    ))
    .expect("sent");
    time::sleep(Duration::from_millis(200)).await;
    first_run::write(&PcStore::new(&home), FirstRun::Done).expect("the owner starts chatting");
    let started = time::timeout(Duration::from_secs(10), &mut waiting)
        .await
        .expect("started once the model and key arrived")
        .expect("no error");

    let Keyed::Ready(settings, _) = started else {
        panic!("stopped instead of starting");
    };
    assert_eq!(
        settings.model,
        Settings::load(&other.settings()).expect("there").model
    );
    assert_eq!(
        vault.get(key).expect("read").shown(),
        Some("sk-from-the-other-pc")
    );
    let passed = rest.recv().await.expect("passed on");
    assert_eq!(passed.message["kind"], "linked");
    assert!(
        rest.try_recv().is_err(),
        "the settings and keys are taken, not heard again"
    );
    let _ = fs::remove_dir_all(&home.root);
    let _ = fs::remove_dir_all(&other.root);
}

#[tokio::test]
async fn a_pc_that_joined_another_serves_at_once_and_its_model_says_what_is_missing() {
    let home = home_needing_a_key("joined-serves");
    first_run::write(&PcStore::new(&home), FirstRun::Joined).expect("joined");
    let vault = Vault::without_keychain(&home.root);
    let asked = AtomicBool::new(false);
    let mut stop = future::pending::<Result<(), String>>();
    let mut quit = future::pending::<()>();

    let started = time::timeout(
        Duration::from_secs(1),
        model_when_set_up(
            &home,
            &vault,
            None,
            Some(|| asked.store(true, Ordering::SeqCst)),
            &mut stop,
            &mut quit,
        ),
    )
    .await
    .expect("started at once")
    .expect("no error");

    let Keyed::Ready(_, model) = started else {
        panic!("stopped instead of starting");
    };
    let summary = dotori_core::llm::SummaryRequest {
        previous: None,
        conversation: Vec::new(),
        time_zone: None,
        branch: None,
    };
    assert!(model.summarize(summary).await.is_err());
    assert!(
        !asked.load(Ordering::SeqCst),
        "no window walks a PC that joined another"
    );
    assert_eq!(first_run::read(&PcStore::new(&home)), FirstRun::Joined);
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn a_pc_in_first_run_drops_what_it_hears_about_leases_and_passes_on_the_rest() {
    let home = home_needing_a_key("lease-talk");
    first_run::write(&PcStore::new(&home), FirstRun::At(Step::Welcome)).expect("first run");
    let (send, heard) = mpsc::unbounded_channel();
    let mut rest = take_shared(
        heard,
        PcStore::new(&home),
        Arc::new(SettingsCopies::new(home.settings())),
        Arc::new(Vault::without_keychain(&home.root)),
    );
    let from = |kind: &str| Heard {
        public_key: String::from("aa"),
        device: String::from("other"),
        message: serde_json::json!({ "kind": kind }),
    };
    for kind in ["leases", "released", "linked"] {
        send.send(from(kind)).expect("sent");
    }
    assert_eq!(
        rest.recv().await.expect("passed on").message["kind"],
        "linked"
    );

    for state in [FirstRun::Joined, FirstRun::Done] {
        first_run::write(&PcStore::new(&home), state).expect("serving");
        send.send(from("leases")).expect("sent");
        assert_eq!(
            rest.recv().await.expect("passed on").message["kind"],
            "leases"
        );
    }
    let _ = fs::remove_dir_all(&home.root);
}

#[cfg(target_os = "linux")]
#[test]
fn the_process_is_closed_to_other_programs_of_its_user() {
    use std::os::unix::fs::MetadataExt;

    use super::keep_to_itself;

    keep_to_itself();

    assert_eq!(
        rustix::process::dumpable_behavior().expect("read"),
        rustix::process::DumpableBehavior::NotDumpable
    );
    let environment = std::fs::metadata("/proc/self/environ").expect("there");
    assert_eq!(environment.uid(), 0, "only root may read its environment");
}

fn home_with_settings(name: &str, settings: Value) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("a home");
    let home = Home { root };
    kept_at(&home.settings(), settings);
    home
}

#[tokio::test]
async fn a_pc_listens_while_the_others_may_reach_it_and_stops_when_turned_away() {
    let home = home_with_settings("rebind", json!({"peers": {"off": true}}));
    let settings = Settings::load(&home.settings()).expect("settings");
    let (hub, _rest) = peers::start(&home, &settings).await.expect("started");
    assert_eq!(hub.listening(), None);
    let local = |port: u16| Some(SocketAddr::from(([127, 0, 0, 1], port)));

    listen_at(&hub, local(0)).await.expect("listening");
    let bound = hub.listening().expect("bound");
    listen_at(&hub, local(0)).await.expect("still listening");
    assert_eq!(
        hub.listening(),
        Some(bound),
        "a PC already listening stays where it is"
    );

    listen_when_asked(&hub, Settings::load(&home.settings())).await;
    assert_eq!(hub.listening(), None);

    listen_at(&hub, local(bound.port()))
        .await
        .expect("listening again");
    assert_eq!(hub.listening(), Some(bound));
    let _ = fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn the_address_given_to_the_others_is_found_again_without_a_change_in_the_settings() {
    let home = home_with_settings("address", json!({"peers": {"off": true}}));
    let settings = Settings::load(&home.settings()).expect("settings");
    let (hub, _rest) = peers::start(&home, &settings).await.expect("started");
    hub.set_address(Some(String::from("192.168.0.9:5000")));

    let following = Following(tokio::spawn(follow_settings(
        home.clone(),
        crate::settings::changes(&home.settings()),
        Some(Arc::clone(&hub)),
    )));
    for _ in 0..200 {
        if hub.address().is_none() {
            break;
        }
        time::sleep(Duration::from_millis(50)).await;
    }

    assert_eq!(
        hub.address(),
        None,
        "a PC the others may not reach gives no address"
    );
    drop(following);
    let _ = fs::remove_dir_all(&home.root);
}
