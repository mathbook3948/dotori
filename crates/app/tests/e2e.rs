#![allow(
    clippy::disallowed_methods,
    reason = "tests start programs as they are, with no window to keep closed"
)]

mod support;

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use dotori_core::carried::Room;
use dotori_core::llm::Failure;
use dotori_link::form::Closed;
use dotori_link::form::Form;
use dotori_link::quote::QuoteForm;
use dotori_link::quote::SpeakerForm;
use dotori_link::window::FromWindow;
use dotori_link::window::ToWindow;
use dotori_secret::Secret;
use tokio::time;

use support::daemon::Running;
use support::daemon::WAIT;
use support::daemon::Window;
use support::daemon::daemon;
use support::daemon::daemon_that_waits;
use support::daemon::impatient_daemon;
#[cfg(unix)]
use support::daemon::steady_daemon;
use support::home::add_part;
use support::home::chosen_now;
#[cfg(unix)]
use support::home::drop_model;
use support::home::home;
use support::home::instructions;
use support::home::keep;
use support::home::kept;
use support::home::part;
use support::home::record_held;
use support::home::recorded;
use support::home::routines_named;
use support::home::settings;
use support::model;
use support::model::Ask;
use support::model::Script;
use support::pcs::holds_main;
use support::pcs::join_from;
#[cfg(unix)]
use support::pcs::join_through;
#[cfg(unix)]
use support::pcs::one_sided_proxy;
use support::pcs::peer_port;
#[cfg(unix)]
use support::pcs::reaches_directly;
use support::pcs::ready;
#[cfg(unix)]
use support::pcs::settings_came;
use support::pcs::takes_settings_from;

/// Waits until dotori has asked the model of `script` for `what` as many as `times` times.
async fn asked(script: &Script, what: Ask, times: usize) {
    let mut asked = script.asked.subscribe();
    time::timeout(
        WAIT,
        asked.wait_for(|asked| asked.iter().filter(|ask| **ask == what).count() >= times),
    )
    .await
    .unwrap_or_else(|_| panic!("{what:?} asked for {times} times in time"))
    .expect("the script lives");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_talks_to_dotori_and_decides_on_a_command() {
    let command = "echo e2e";
    let tools = std::sync::Arc::default();
    let results = std::sync::Arc::<std::sync::Mutex<Vec<String>>>::default();
    let model = model::start(Script {
        command: command.to_owned(),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(200),
        tools: std::sync::Arc::clone(&tools),
        results: std::sync::Arc::clone(&results),
        ..Script::default()
    })
    .await;
    let home = home("decide");
    settings(&home, model);
    add_part(&home, "commands_ask", &serde_json::json!(true));
    let _running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;

    window
        .say("내일 오전 10시 30분에 치과 예약 있어. 아침 8시에 알려 줘")
        .await;
    window
        .until("dotori at work", |event| {
            matches!(event, ToWindow::Working { busy: true }).then_some(())
        })
        .await;
    window.reply(model::REMINDED).await;
    let named: Vec<String> = tools.lock().expect("tools").clone();
    assert!(named.len() > 5, "dotori offers its tools: {named:?}");
    for owner in [
        "ask_owner_in_browser",
        "ask_owner_to_fill",
        "fill_login",
        "upload_files",
        "read_tools",
        "call_tool",
    ] {
        assert!(
            named.iter().any(|name| name == owner),
            "the main session has {owner}: {named:?}"
        );
    }
    assert!(
        !named.iter().any(|name| name == "save_routine"),
        "a tool the model read and called joins no later request's list: {named:?}"
    );
    let misnamed: Vec<&String> = named
        .iter()
        .filter(|name| dotori_core::tool::ToolName::listed(name).is_none())
        .collect();
    assert!(
        misnamed.is_empty(),
        "tools must be named verb_object: {misnamed:?}"
    );
    assert_eq!(routines_named(&home, "치과 알림"), 1);

    window.say("이번 주 일정 정리해 줘").await;
    window.reply(model::LISTED).await;

    window.say("보고서 파일로 보내 줘").await;
    let report = model::report().to_string_lossy().into_owned();
    window
        .until("the report sent as a file", |event| match event {
            ToWindow::Reply { text, files, .. }
                if text == model::SENT_FILE && *files == [report.clone()] =>
            {
                Some(())
            }
            _ => None,
        })
        .await;

    window.say("Todoist 토큰 맡길게").await;
    let form = window
        .until("a card that asks for the token", |event| match event {
            ToWindow::Form { id, .. } => Some(*id),
            _ => None,
        })
        .await;
    window
        .send(&FromWindow::Fill {
            id: form,
            values: Some(BTreeMap::from([(
                String::from("value"),
                Secret::from("tok-e2e-123"),
            )])),
        })
        .await;
    window
        .until("the card closed with the token kept", |event| match event {
            ToWindow::FormClosed {
                id,
                closed: Closed::Kept,
                ..
            } if *id == form => Some(()),
            _ => None,
        })
        .await;
    window.reply(model::SECRET_KEPT).await;

    window.say("로컬 MCP 서버를 커넥터로 연결해 줘").await;
    let connector = window
        .until("a card that adds the connector", |event| match event {
            ToWindow::Form {
                id,
                form: Form::Connector { token: true, .. },
                ..
            } => Some(*id),
            _ => None,
        })
        .await;
    window
        .send(&FromWindow::Fill {
            id: connector,
            values: Some(BTreeMap::from([(
                String::from("value"),
                Secret::from("tok-e2e-connector"),
            )])),
        })
        .await;
    window
        .until(
            "the card closed with the connector added",
            |event| match event {
                ToWindow::FormClosed {
                    id,
                    closed: Closed::Kept,
                    ..
                } if *id == connector => Some(()),
                _ => None,
            },
        )
        .await;
    window.reply(model::CONNECTOR_ADDED).await;

    window.say("할 일 루틴 만들어 줘").await;
    let routine = window.asked_to_set_up("할 일").await;
    window.decide(routine, true).await;
    window.reply(model::ROUTINE_ALLOWED).await;
    assert!(
        !recorded(&home)
            .iter()
            .any(|text| text.contains("tok-e2e-123") || text.contains("tok-e2e-connector")),
        "the raw record never holds the token"
    );

    window.say("나 커피는 아이스로 마셔. 기억해 줘").await;
    window.reply(model::KEPT).await;
    window.say("내가 커피 어떻게 마시지?").await;
    window.reply(model::RECALLED).await;
    let searched = results.lock().expect("results").clone();
    assert_eq!(
        searched
            .iter()
            .filter(|tool| *tool == "search_memory")
            .count(),
        1,
        "the kept fact came attached to the question, so only the week was searched: {searched:?}"
    );
    assert!(
        !recorded(&home)
            .iter()
            .any(|text| text.contains("Related memory")),
        "the raw record keeps no attached memory"
    );

    window.say("앞으로 나를 민수 님이라고 불러 줘").await;
    window.reply(model::INSTRUCTED).await;
    assert_eq!(
        instructions(&home),
        Some(serde_json::json!(model::INSTRUCTION))
    );
    window.say("안녕").await;
    window.reply(model::ADDRESSED).await;

    window.say("확인 명령 실행해 줘").await;
    let allowed = window.asked_to_run(command).await;
    window.decide(allowed, true).await;
    window.reply(model::RAN).await;

    window.say("한 번 더 실행해 줘").await;
    let declined = window.asked_to_run(command).await;
    window.decide(declined, false).await;
    window.reply(model::SKIPPED).await;
    let after: Vec<String> = results.lock().expect("results").clone();
    assert!(
        !after.iter().any(|tool| tool == "run_shell"),
        "a call that only asked the owner waits for the decision without the model: {after:?}"
    );
}

async fn told_after(name: &str, command: &str, told: &str) {
    let model = model::start(Script {
        command: String::from(command),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(200),
        ..Script::default()
    })
    .await;
    let home = home(name);
    settings(&home, model);
    let _running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;

    window.say("확인 명령 실행해 줘").await;
    window.reply(told).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_only_reads_runs_without_asking() {
    told_after("reads", "echo e2e", model::RAN).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_the_judge_allows_runs_without_asking() {
    told_after("allowed", "echo e2e > allowed.txt", model::RAN).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_the_judge_blocks_does_not_run_and_the_assistant_says_so() {
    told_after("blocked", "echo e2e > blocked.txt", model::STOPPED).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_changed_in_the_settings_answers_the_next_message_without_a_restart() {
    let script = |tools: &std::sync::Arc<std::sync::Mutex<Vec<String>>>| Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        tools: std::sync::Arc::clone(tools),
        ..Script::default()
    };
    let (first_heard, second_heard) = (std::sync::Arc::default(), std::sync::Arc::default());
    let first = model::start(script(&first_heard)).await;
    let next = script(&second_heard);
    let second = model::start(next.clone()).await;
    let home = home("live-model");
    settings(&home, first);
    let _running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    let (mut live, mut greeted) = (false, false);
    window
        .until("the backlog to end and the first greeting", |event| {
            match event {
                ToWindow::Live { .. } => live = true,
                ToWindow::Reply { text, .. } if text == model::GREETED => {
                    greeted = true;
                }
                _ => {}
            }
            (live && greeted).then_some(())
        })
        .await;
    window.say("안녕").await;
    window.reply(model::OTHER).await;
    let heard_second = |heard: &std::sync::Arc<std::sync::Mutex<Vec<String>>>| {
        !heard.lock().expect("heard").is_empty()
    };
    assert!(heard_second(&first_heard));
    assert!(!heard_second(&second_heard));

    settings(&home, second);
    asked(&next, Ask::Models, 1).await;
    window.say("다시 안녕").await;
    window.reply(model::OTHER).await;

    assert!(
        heard_second(&second_heard),
        "the next message went to the model the settings name now"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_conversation_is_summarized_and_what_the_owner_said_in_it_is_extracted() {
    let script = Script {
        command: String::from("echo e2e"),
        think: Duration::from_millis(50),
        ..Script::default()
    };
    let model = model::start(script.clone()).await;
    let home = home("summary");
    settings(&home, model);
    let _running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    let (mut live, mut greeted) = (false, false);
    window
        .until("the backlog to end and the first greeting", |event| {
            match event {
                ToWindow::Live { .. } => live = true,
                ToWindow::Reply { text, .. } if text == model::GREETED => {
                    greeted = true;
                }
                _ => {}
            }
            (live && greeted).then_some(())
        })
        .await;

    window.say("나 커피는 아이스로 마셔").await;
    window.reply(model::LISTED).await;
    let long = "가".repeat(Room::DEFAULT.kept() / 5);
    for n in 0..3 {
        window.say(&format!("{n}{long}")).await;
        window.reply(model::OTHER).await;
    }

    time::timeout(WAIT, async {
        while !recorded(&home)
            .iter()
            .any(|line| line.contains(&model::summary(4)))
        {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the conversation is summarized in time");
    let coffee_kept_before_the_next_part = 2;
    asked(&script, Ask::Facts, coffee_kept_before_the_next_part).await;

    window.say("앞의 대화를 요약한 것이 있어?").await;
    window
        .reply(&format!("{}{}", model::CARRIED, model::summary(4)))
        .await;
    window.say("내가 커피 어떻게 마시지?").await;
    window.reply(model::RECALLED).await;
    assert!(
        !recorded(&home)
            .iter()
            .any(|text| text.contains("add_facts")),
        "the raw record keeps nothing of extraction"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_that_fails_tells_the_window_and_answers_when_the_owner_tries_again() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let home = home("retry");
    settings(&home, model);
    let _running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    let (mut live, mut greeted) = (false, false);
    window
        .until("the backlog to end and the first greeting", |event| {
            match event {
                ToWindow::Live { .. } => live = true,
                ToWindow::Reply { text, .. } if text == model::GREETED => {
                    greeted = true;
                }
                _ => {}
            }
            (live && greeted).then_some(())
        })
        .await;

    window.say(model::BREAKS).await;
    let detail = window
        .until("the failure", |event| match event {
            ToWindow::ModelFailed {
                failure: Failure::Missing,
                detail,
                ..
            } => Some(detail.clone()),
            _ => None,
        })
        .await;
    assert!(detail.contains("404"), "{detail}");
    window.send(&FromWindow::Retry { topic: None }).await;
    window
        .until("the retry", |event| {
            matches!(event, ToWindow::Retried).then_some(())
        })
        .await;

    window.reply(model::OTHER).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_stopping_dotori_tells_the_window_before_hanging_up() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(200),
        ..Script::default()
    })
    .await;
    let home = home("stop");
    settings(&home, model);
    let running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window
        .until("the backlog to end", |event| {
            matches!(event, ToWindow::Live { .. }).then_some(())
        })
        .await;
    let pid = running.daemon.id().expect("running");

    let stopped = std::process::Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status()
        .expect("kill runs");
    assert!(stopped.success());

    window
        .until("word that dotori quits", |event| {
            matches!(event, ToWindow::Quitting).then_some(())
        })
        .await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_process_on_the_port_of_a_dotori_that_died_never_hears_a_window() {
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;

    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(200),
        ..Script::default()
    })
    .await;
    let home = home("died");
    settings(&home, model);
    let mut running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window
        .until("the backlog to end", |event| {
            matches!(event, ToWindow::Live { .. }).then_some(())
        })
        .await;
    drop(window);
    let stale = support::daemon::daemon_door(&home.join("pc.sqlite3")).expect("a door");
    running.daemon.start_kill().expect("killed");
    running.daemon.wait().await.expect("ended");
    let squatter = tokio::net::TcpListener::bind(("127.0.0.1", stale.port))
        .await
        .expect("the port is free again");
    let heard = tokio::spawn(async move {
        let (mut stream, _) = squatter.accept().await.expect("dialed");
        let _ = stream.write_all(&[0u8; 64]).await;
        let mut bytes = Vec::new();
        let _ = time::timeout(Duration::from_secs(1), stream.read_to_end(&mut bytes)).await;
        bytes.len()
    });

    let dialed = stale.dial().await;
    assert_eq!(
        dialed.expect_err("refused").kind(),
        std::io::ErrorKind::PermissionDenied
    );
    assert_eq!(
        heard.await.expect("ran"),
        32,
        "it heard a nonce and nothing else"
    );

    running.daemon = daemon(&home);
    let mut window = Window::open(&home).await;
    window
        .until("the backlog to end", |event| {
            matches!(event, ToWindow::Live { .. }).then_some(())
        })
        .await;
    assert_ne!(
        support::daemon::daemon_door(&home.join("pc.sqlite3")),
        Some(stale)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ask_to_quit_ends_dotori_and_closes_its_windows() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(200),
        ..Script::default()
    })
    .await;
    let home = home("asked-to-quit");
    settings(&home, model);
    let mut running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window
        .until("the backlog to end", |event| {
            matches!(event, ToWindow::Live { .. }).then_some(())
        })
        .await;

    let mut asking = Window::ask_to_quit(&home).await;

    asking
        .until("word that dotori quits", |event| {
            matches!(event, ToWindow::Quitting).then_some(())
        })
        .await;
    window
        .until("word that dotori quits", |event| {
            matches!(event, ToWindow::Quitting).then_some(())
        })
        .await;
    drop(asking);
    drop(window);
    let ended = time::timeout(WAIT, async {
        loop {
            if let Some(status) = running.daemon.try_wait().expect("waited") {
                return status;
            }
            time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("dotori ended in time");
    assert!(ended.success(), "{ended}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_joins_shows_the_conversation_so_far_at_once() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let first = home("joined-first");
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let _first = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    let mut window = Window::open(&first).await;
    window.greeted().await;
    window.say("안녕").await;
    window.reply(model::OTHER).await;

    let later = home("joined-later");
    let _later = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };
    join_from(&first, &later).await;
    time::timeout(WAIT, async {
        while !part(&later, "model").is_some_and(|model| model.contains("fake")) {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the model comes over in time");
    keep(&later, "first_run", "done");

    let mut joined = Window::open(&later).await;
    joined
        .until("the conversation so far on the PC that joined", |event| {
            matches!(event, ToWindow::Reply { text, .. } if text == model::OTHER).then_some(())
        })
        .await;
}

/// What `dotori join` printed with `typed` at its prompt, and whether it did what it was for.
#[cfg(target_os = "linux")]
async fn joined_by_typing(home: &Path, typed: &str) -> (bool, String) {
    use tokio::io::AsyncWriteExt;

    let mut join = support::daemon::program(home)
        .arg("join")
        .env("DOTORI_TEST_AS_ROOT", "1")
        .env("DOTORI_LANGUAGE", "en")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("dotori join starts");
    let mut stdin = join.stdin.take().expect("its input");
    let _ = stdin.write_all(format!("{typed}\n").as_bytes()).await;
    drop(stdin);
    let ended = time::timeout(WAIT, join.wait_with_output())
        .await
        .expect("dotori join ends in time")
        .expect("dotori join ended");
    let printed = [ended.stdout, ended.stderr].concat();
    (
        ended.status.success(),
        String::from_utf8_lossy(&printed).into_owned(),
    )
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn a_server_joins_from_the_terminal_and_answers_once_the_pc_it_joined_is_off() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let desk = home("server-desk");
    settings(&desk, model);
    add_part(&desk, "peers", &serde_json::json!({}));
    chosen_now(&desk);
    let mut desk_running = Running {
        daemon: daemon(&desk),
        home: desk.clone(),
    };
    Window::open(&desk).await.greeted().await;

    let server = home("server");
    let early = support::daemon::server(&server)
        .wait()
        .await
        .expect("dotori serve ended");
    assert!(!early.success(), "a server that joined no PC does not run");
    let (joined, printed) = joined_by_typing(&server, "not a code").await;
    assert!(!joined, "{printed}");
    let code = support::pcs::invite_from(&desk).await;
    let (joined, printed) = joined_by_typing(&server, code.write().expose()).await;
    assert!(joined, "{printed}");
    assert!(!printed.contains(code.write().expose()), "{printed}");
    assert!(
        server.join("data").join("pc.key").exists(),
        "a server keeps its key in a file"
    );
    let (again, printed) = joined_by_typing(&server, "").await;
    assert!(again, "joining again is harmless: {printed}");

    let mut serving = Running {
        daemon: support::daemon::server(&server),
        home: server.clone(),
    };
    time::timeout(WAIT, async {
        while !part(&server, "model").is_some_and(|model| model.contains("fake")) {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the model comes over in time");
    let _ = desk_running.daemon.start_kill();
    let _ = desk_running.daemon.wait().await;
    time::timeout(WAIT, async {
        while !holds_main(&server) {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the server takes over in time");
    let wrote_move = time::timeout(WAIT, async {
        while !moves_of(&server, "main").contains(&(Some(String::from("silent")), true)) {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .is_ok();
    assert!(
        wrote_move,
        "the server wrote down that it took the main job from a PC gone silent: {:?}",
        moves_of(&server, "main")
    );
    let mut window = Window::open(&server).await;
    ready(&mut window).await;
    window.say("안녕").await;
    window.reply(model::OTHER).await;

    let pid = serving.daemon.id().expect("it runs").to_string();
    let told = std::process::Command::new("kill")
        .arg(pid)
        .status()
        .expect("kill runs");
    assert!(told.success());
    let ended = time::timeout(WAIT, serving.daemon.wait())
        .await
        .expect("the server ends in time")
        .expect("the server ended");
    assert!(ended.success(), "{ended}");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_linked_only_through_a_third_see_each_others_conversation() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let middle = home("chain-middle");
    settings(&middle, model);
    add_part(&middle, "peers", &serde_json::json!({}));
    chosen_now(&middle);
    let mut middle_running = Running {
        daemon: daemon(&middle),
        home: middle.clone(),
    };
    ready(&mut Window::open(&middle).await).await;
    let ends: Vec<PathBuf> = ["chain-one", "chain-two"].into_iter().map(home).collect();
    let mut running = Vec::new();
    for end in &ends {
        running.push(Running {
            daemon: daemon(end),
            home: end.clone(),
        });
        takes_settings_from(&middle, end).await;
    }

    let _ = middle_running.daemon.start_kill();
    let _ = middle_running.daemon.wait().await;
    time::timeout(WAIT, async {
        while !ends.iter().all(|end| holds_main(end)) {
            time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("each end runs the assistant alone");
    middle_running.daemon = daemon(&middle);
    let answering = time::timeout(WAIT, async {
        loop {
            let all = || std::iter::once(&middle).chain(&ends);
            let holding: Vec<&PathBuf> = all().filter(|home| holds_main(home)).collect();
            if holding.len() == 1 {
                return holding[0].clone();
            }
            time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("one PC answers once the middle links them all again");
    let (one, other) = if ends[1] == answering {
        (&ends[1], &ends[0])
    } else {
        (&ends[0], &ends[1])
    };

    let mut there = Window::open(one).await;
    ready(&mut there).await;
    let mut here = Window::open(other).await;
    ready(&mut here).await;
    there.say("안녕").await;
    there.reply(model::OTHER).await;
    here.until("the owner's words typed on the other end", |event| {
        matches!(event, ToWindow::Owner { text, .. } if text == "안녕").then_some(())
    })
    .await;
    here.until(
        "the reply on the PC linked only through the middle",
        |event| matches!(event, ToWindow::Reply { text, .. } if text == model::OTHER).then_some(()),
    )
    .await;
    let quote = QuoteForm::new(SpeakerForm::Dotori, model::OTHER, 0);
    here.send(&FromWindow::Say {
        text: String::from("그거 다시"),
        files: Vec::new(),
        carried: Vec::new(),
        quote: Some(quote.clone()),
        id: None,
        topic: None,
    })
    .await;
    let shown = there
        .until(
            "the answer typed on the other end, with the line it answers",
            |event| match event {
                ToWindow::Owner {
                    text,
                    quote: Some(shown),
                    ..
                } if text == "그거 다시" => Some(shown.clone()),
                _ => None,
            },
        )
        .await;
    assert_eq!(shown, quote);
    drop(running);
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("a folder to copy") {
        let entry = entry.expect("an entry");
        let to = to.join(entry.file_name());
        if entry.file_type().expect("a type").is_dir() {
            copy_folder(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).expect("copied");
        }
    }
}

/// A home that the PC `pc` of two linked test PCs left with dotori `version`, which made it with
/// its own end-to-end test: a routine, a token in the vault, a kept fact, the owner's
/// instructions, and a connector that asks every time, kept on the first and copied to the later.
fn left_by(version: &str, pc: &str) -> PathBuf {
    let made = home(&format!("left-by-{version}-{pc}"));
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(version)
        .join(pc);
    copy_folder(&fixture, &made);
    made
}

#[cfg(target_os = "linux")]
fn moves_of(home: &Path, job: &str) -> Vec<(Option<String>, bool)> {
    let store = rusqlite::Connection::open(home.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    let mut moves = store
        .prepare(
            "SELECT why, now IS NOT NULL FROM job_moves WHERE job = ?1 AND at_ms > 0 ORDER BY seq",
        )
        .expect("a query");
    moves
        .query_map([job], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("read")
        .collect::<rusqlite::Result<_>>()
        .expect("read")
}

fn kept_keys(home: &Path) -> (i64, Vec<String>) {
    let store = rusqlite::Connection::open(home.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    let version = store
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("a format");
    let mut keys = store
        .prepare("SELECT key FROM kept ORDER BY key")
        .expect("a query");
    let keys = keys
        .query_map([], |row| row.get(0))
        .expect("read")
        .collect::<rusqlite::Result<Vec<String>>>()
        .expect("read");
    (version, keys)
}

#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_dotori_0_1_6_left_open_with_all_they_kept_and_link_again() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let first = left_by("0.1.6", "first");
    let later = left_by("0.1.6", "later");
    for home in [&first, &later] {
        settings(home, model);
    }
    rusqlite::Connection::open(later.join("pc.sqlite3"))
        .expect("the PC's store")
        .execute(
            "UPDATE peers SET address = ?1",
            [format!("127.0.0.1:{}", peer_port(&first))],
        )
        .expect("the first PC at the address it has now");
    let _first = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    let _later = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };

    let mut window = Window::open(&first).await;
    window
        .until("the conversation so far", |event| {
            matches!(event, ToWindow::Reply { text, .. } if text == model::INSTRUCTED).then_some(())
        })
        .await;
    ready(&mut window).await;
    until("the PCs link and settle on one assistant", || {
        settled(&first, &later)
    })
    .await;
    assert_eq!(
        instructions(&first),
        Some(serde_json::json!(model::INSTRUCTION))
    );
    assert_eq!(routines_named(&first, "치과 알림"), 1);
    window.say("내가 커피 어떻게 마시지?").await;
    window.reply(model::RECALLED).await;
    window.say("할 일 루틴 만들어 줘").await;
    let routine = window.asked_to_set_up("할 일").await;
    window.decide(routine, true).await;
    window.reply(model::ROUTINE_ALLOWED).await;
    until("the routine is kept on the first PC", || {
        routines_named(&first, "할 일") == 1
    })
    .await;
    window.say("안녕").await;
    window.reply(model::ADDRESSED).await;
    assert!(
        part(&first, "mcp").is_some_and(|connectors| connectors.contains("\"ask\":\"every\"")),
        "a connector that asked every time still does: {:?}",
        part(&first, "mcp")
    );

    let mut joined = Window::open(&later).await;
    joined
        .until("the reply said on the first PC", |event| {
            matches!(event, ToWindow::Reply { text, .. } if text == model::ADDRESSED).then_some(())
        })
        .await;
    for home in [&first, &later] {
        let (version, keys) = kept_keys(home);
        assert_eq!(version, 6, "{}", home.display());
        assert!(
            !keys.iter().any(|key| key == "peer_key"),
            "the link key is sealed: {keys:?}"
        );
    }
}

fn settled(first: &Path, later: &Path) -> bool {
    let linked = |home: &Path| {
        rusqlite::Connection::open(home.join("pc.sqlite3"))
            .and_then(|store| {
                store.busy_timeout(WAIT)?;
                store.query_row(
                    "SELECT count(*) FROM links WHERE state = 'linked'",
                    [],
                    |row| row.get::<_, i64>(0),
                )
            })
            .is_ok_and(|count| count > 0)
    };
    linked(first) && linked(later) && (holds_main(first) != holds_main(later))
}

/// Stops the daemon where it is, as a PC the others lost does, or lets it go on.
#[cfg(unix)]
fn signal(running: &Running, signal: &str) {
    let id = running.daemon.id().expect("a running daemon").to_string();
    let sent = std::process::Command::new("kill")
        .args([signal, &id])
        .status()
        .expect("kill runs");
    assert!(sent.success());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn dotori_started_with_every_signal_held_back_hears_a_command_end_and_a_wish_to_stop() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        ..Script::default()
    })
    .await;
    let home = home("held-back");
    settings(&home, model);
    let runtime = tokio::runtime::Handle::current();
    let started = dotori_testing::holding_signals(|| {
        let _on = runtime.enter();
        daemon(&home)
    });
    let mut running = Running {
        daemon: started,
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;

    window.say("확인 명령 실행해 줘").await;
    time::timeout(WAIT / 3, window.reply(model::RAN))
        .await
        .expect("a command that ended is told before its limit of 110 seconds");

    signal(&running, "-TERM");
    let ended = time::timeout(WAIT / 3, running.daemon.wait())
        .await
        .expect("dotori ends when asked")
        .expect("ended");
    assert!(ended.success(), "{ended}");
}

/// How the jobs of sub-sessions ended, as the record at `home` tells.
#[cfg(unix)]
fn outcomes(home: &Path) -> Vec<String> {
    let files = std::fs::read_dir(home.join("data").join("record")).expect("records");
    files
        .map(|file| file.expect("a file").path())
        .filter(|file| file.extension().is_some_and(|kind| kind == "sqlite3"))
        .flat_map(|file| {
            let record = rusqlite::Connection::open(file).expect("a record");
            record.busy_timeout(WAIT).expect("waits");
            let mut lines = record
                .prepare("SELECT line FROM records WHERE kind = 'sub_task_returned'")
                .expect("results");
            lines
                .query_map([], |row| row.get(0))
                .expect("read")
                .map(|line| line.expect("a result"))
                .collect::<Vec<String>>()
        })
        .collect()
}

/// The PCs that ran a routine, as far as the record at `home` tells, once for each run.
#[cfg(unix)]
fn runs_by(home: &Path) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(home.join("data").join("record")) else {
        return Vec::new();
    };
    files
        .map(|file| file.expect("a file").path())
        .filter(|file| file.extension().is_some_and(|kind| kind == "sqlite3"))
        .flat_map(|file| {
            let record = rusqlite::Connection::open(file).expect("a record");
            record.busy_timeout(WAIT).expect("waits");
            let mut runs = record
                .prepare("SELECT device FROM records WHERE kind = 'heard' AND channel = 'routine'")
                .expect("runs");
            runs.query_map([], |row| row.get(0))
                .expect("read")
                .map(|device| device.expect("a device"))
                .collect::<Vec<String>>()
        })
        .collect()
}

/// When the PC at `home` last ran its one routine, as far as it knows.
#[cfg(unix)]
fn last_run(home: &Path) -> i64 {
    let store =
        rusqlite::Connection::open(home.join("data").join("routines.sqlite3")).expect("routines");
    store.busy_timeout(WAIT).expect("waits");
    store
        .query_row("SELECT max(fired_ms) FROM runs", [], |row| row.get(0))
        .expect("a run")
}

#[cfg(unix)]
fn recorded_runs(home: &Path) -> i64 {
    let path = home.join("data").join("routines.sqlite3");
    if !path.exists() {
        return 0;
    }
    rusqlite::Connection::open(path)
        .and_then(|store| {
            store.busy_timeout(WAIT)?;
            store.query_row("SELECT count(*) FROM runs", [], |row| row.get(0))
        })
        .unwrap_or(0)
}

/// Makes the one routine at `home` due for a time that came before it was made, so that no test
/// waits for the clock to reach a routine's time.
#[cfg(unix)]
fn made_long_ago(home: &Path) {
    let store =
        rusqlite::Connection::open(home.join("data").join("routines.sqlite3")).expect("routines");
    store.busy_timeout(WAIT).expect("waits");
    assert_eq!(
        store.execute("UPDATE runs SET since_ms = 0", []),
        Ok(1),
        "one routine"
    );
}

/// Waits until `done`, looking every so often.
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    time::timeout(WAIT, async {
        while !done() {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what} in time"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_starts_apart_does_not_run_a_routine_the_other_pc_ran_while_it_was_off() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let first = home("routine-first");
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let running = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    ready(&mut Window::open(&first).await).await;
    let later = home("routine-later");
    let mut later_running = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };
    takes_settings_from(&first, &later).await;
    until("the PCs settle on the first", || {
        holds_main(&first) && !holds_main(&later)
    })
    .await;
    let passed = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(2);
    let time = passed
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%H:%M");
    let slot = passed.as_millisecond() / 60_000 * 60_000;
    let folder = first.join("data").join("routines");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("briefing.js"),
        format!(
            "const meta = {{ \"name\": \"briefing\", \"description\": \"d\", \
             \"schedule\": {{ \"at\": \"{time}\" }}, \"task\": \"안녕\" }};\n"
        ),
    )
    .expect("written");
    until("the routine comes over", || {
        routines_named(&later, "briefing") == 1
            && recorded_runs(&later) == 1
            && recorded_runs(&first) == 1
    })
    .await;

    later_running.daemon.kill().await.expect("killed");
    made_long_ago(&later);
    made_long_ago(&first);
    until("the first PC runs the routine", || {
        runs_by(&first).len() == 1
    })
    .await;
    signal(&running, "-STOP");
    let ran = runs_by(&first);
    later_running.daemon = daemon(&later);
    until("the PC that starts runs the assistant alone", || {
        holds_main(&later)
    })
    .await;
    time::sleep(Duration::from_secs(3)).await;
    let apart = runs_by(&later);
    signal(&running, "-CONT");
    assert!(
        apart.is_empty(),
        "it cannot know whether the first PC ran it: {apart:?}"
    );

    until("the PC that started learns of the run", || {
        last_run(&later) == slot && runs_by(&later) == ran
    })
    .await;
    assert_eq!(runs_by(&first), ran);
}

/// A command that writes a line to a file beside `home` each time it runs, and then takes
/// `seconds`. Commands do not see `home` itself.
#[cfg(unix)]
fn counted(home: &Path, seconds: u32) -> (PathBuf, String) {
    let ran = home.with_extension("ran");
    let _ = std::fs::remove_file(&ran);
    let command = format!("echo ran >> '{}'; sleep {seconds}", ran.display());
    (ran, command)
}

fn times(ran: &Path) -> usize {
    std::fs::read_to_string(ran).map_or(0, |lines| lines.lines().count())
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_cut_off_while_a_command_ran_goes_on_after_a_restart_and_runs_it_once() {
    let home = home("cut-off");
    let (ran, command) = counted(&home, 20);
    let model = model::start(Script {
        command,
        purpose: String::from("확인 문구를 써요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    settings(&home, model);
    let mut running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;
    window.say("확인 명령 실행해 줘").await;
    until("the command starts", || times(&ran) == 1).await;

    running.daemon.kill().await.expect("killed");
    running.daemon = daemon(&home);

    Window::open(&home).await.reply(model::UNKNOWN).await;
    assert_eq!(times(&ran), 1);
}

/// A command that writes a line to the file `ran`, goes on until the file `ends` is there, and
/// then runs `last`.
#[cfg(unix)]
fn goes_on_until(ran: &Path, ends: &Path, last: &str) -> String {
    format!(
        "echo ran >> '{}'; until [ -e '{}' ]; do sleep 0.1; done; {last}",
        ran.display(),
        ends.display()
    )
}

/// A command that writes a line to the file `ran`, goes on until the file `ends` is there, and
/// then runs `last`. `ping` is what waits, as `timeout` refuses to without a console.
#[cfg(windows)]
fn goes_on_until(ran: &Path, ends: &Path, last: &str) -> String {
    format!(
        "echo ran>>\"{}\"& for /L %i in (0,0,1) do @if exist \"{}\" ({last}& exit 0) else ping -n 2 127.0.0.1 >nul",
        ran.display(),
        ends.display()
    )
}

/// Two PCs, of which the first ran the main session when it started a command that goes on until
/// `ends` is there.
struct CutOff {
    first: Running,
    window: Window,
    later: Running,
    there: Window,
    /// The model the first PC had. Without one it let the main session go, as a PC does that
    /// joined others and has not taken a model yet.
    model: String,
    ran: PathBuf,
    ends: PathBuf,
}

fn lets_main_go(home: &Path) {
    keep(home, "first_run", "joined");
    add_part(
        home,
        "model",
        &serde_json::json!({ "provider": "anthropic", "model": "no-key-in-e2e" }),
    );
}

impl CutOff {
    /// The command runs, and the first PC still has the main session.
    async fn soon(name: &str) -> Self {
        Self::soon_on(name, daemon).await
    }

    async fn soon_on(name: &str, starts: fn(&Path) -> tokio::process::Child) -> Self {
        let first = home(&format!("{name}-first"));
        let ran = first.with_extension("ran");
        let ends = first.with_extension("ends");
        for left in [&ran, &ends] {
            let _ = std::fs::remove_file(left);
        }
        let model = model::start(Script {
            command: goes_on_until(&ran, &ends, "echo over"),
            purpose: String::from("확인 문구를 써요"),
            pc: Some(String::from("first-pc")),
            think: Duration::from_millis(50),
            ..Script::default()
        })
        .await;
        settings(&first, model);
        add_part(&first, "peers", &serde_json::json!({}));
        add_part(&first, "pc", &serde_json::json!({ "name": "first-pc" }));
        chosen_now(&first);
        let first = Running {
            daemon: starts(&first),
            home: first,
        };
        let mut window = Window::open(&first.home).await;
        window.greeted().await;
        let later = home(&format!("{name}-later"));
        let later = Running {
            daemon: starts(&later),
            home: later,
        };
        takes_settings_from(&first.home, &later.home).await;
        until("the PCs settle on the first", || {
            holds_main(&first.home) && !holds_main(&later.home)
        })
        .await;
        let mut there = Window::open(&later.home).await;
        ready(&mut there).await;
        window.say("확인 명령 실행해 줘").await;
        until("the command starts", || times(&ran) == 1).await;
        until("the call is on both PCs", || {
            recorded(&later.home)
                .iter()
                .any(|line| line.contains("run_shell"))
        })
        .await;

        let model = part(&first.home, "model").expect("a model");
        Self {
            first,
            window,
            later,
            there,
            model,
            ran,
            ends,
        }
    }

    /// The first PC let the main session go while the command runs on.
    async fn by_a_move(name: &str) -> Self {
        let mut cut = Self::soon(name).await;
        lets_main_go(&cut.first.home);
        cut.there.reply(model::UNKNOWN).await;
        cut
    }

    fn command_ends(&self) {
        std::fs::write(&self.ends, "").expect("written");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_cut_off_by_a_move_goes_on_on_the_other_pc_which_hears_how_the_command_ended() {
    let mut cut = CutOff::by_a_move("cut-off").await;

    cut.command_ends();

    cut.there.reply(model::CAME_LATE).await;
    assert!(holds_main(&cut.later.home));
    assert_eq!(times(&cut.ran), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_takes_the_main_session_back_tells_how_the_command_it_cut_off_ended() {
    let mut cut = CutOff::by_a_move("cut-off-back").await;
    until("the first PC has what the other said", || {
        recorded(&cut.first.home)
            .iter()
            .any(|line| line.contains(model::UNKNOWN))
    })
    .await;
    let model = serde_json::from_str(&cut.model).expect("a model");
    add_part(&cut.first.home, "model", &model);
    until("the first PC has its model again", || {
        kept(&cut.first.home, "first_run").as_deref() == Some("done")
    })
    .await;
    cut.later.daemon.kill().await.expect("killed");

    cut.command_ends();

    cut.window.reply(model::CAME_LATE).await;
    assert_eq!(times(&cut.ran), 1);
}

/// Two PCs that leave a long command running, with one that goes on until `ends` is there on the
/// first, which runs the main session.
struct GoesOn {
    first: Running,
    later: Running,
    there: Window,
    ran: PathBuf,
    ends: PathBuf,
}

impl GoesOn {
    async fn on_two_pcs(name: &str) -> Self {
        let first = home(&format!("{name}-first"));
        let (ran, ends, script) = until_told(&first);
        let model = model::start(Script {
            pc: Some(String::from("first-pc")),
            ..script
        })
        .await;
        settings(&first, model);
        add_part(&first, "peers", &serde_json::json!({}));
        add_part(&first, "pc", &serde_json::json!({ "name": "first-pc" }));
        chosen_now(&first);
        let first = Running {
            daemon: impatient_daemon(&first),
            home: first,
        };
        let mut window = Window::open(&first.home).await;
        window.greeted().await;
        let later = home(&format!("{name}-later"));
        let later = Running {
            daemon: impatient_daemon(&later),
            home: later,
        };
        takes_settings_from(&first.home, &later.home).await;
        until("the PCs settle on the first", || {
            holds_main(&first.home) && !holds_main(&later.home)
        })
        .await;
        let mut there = Window::open(&later.home).await;
        ready(&mut there).await;
        window.say("확인 명령 실행해 줘").await;
        window.reply(model::GOES_ON).await;
        there.reply(model::GOES_ON).await;
        until("the command starts", || times(&ran) == 1).await;
        Self {
            first,
            later,
            there,
            ran,
            ends,
        }
    }

    async fn main_moves(&self) {
        lets_main_go(&self.first.home);
        until("the main session moves", || holds_main(&self.later.home)).await;
    }
}

/// A command that writes a line to the first file beside `home` when it starts and when it ends,
/// which it does once the second file is there, and the script of a model that runs it.
fn until_told(home: &Path) -> (PathBuf, PathBuf, Script) {
    let (ran, ends) = (home.with_extension("ran"), home.with_extension("ends"));
    for left in [&ran, &ends] {
        let _ = std::fs::remove_file(left);
    }
    let script = Script {
        command: goes_on_until(&ran, &ends, &format!("echo ended>>\"{}\"", ran.display())),
        purpose: String::from("확인 문구를 써요"),
        think: Duration::from_millis(50),
        ..Script::default()
    };
    (ran, ends, script)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_command_goes_on_while_the_owner_is_answered_and_its_end_is_told() {
    let home = home("goes-on");
    let (ran, ends, script) = until_told(&home);
    let model = model::start(script).await;
    settings(&home, model);
    let _running = Running {
        daemon: impatient_daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;
    window.say("확인 명령 실행해 줘").await;
    window.reply(model::GOES_ON).await;
    window.say("잠깐 딴 얘기 하자").await;
    window.reply(model::OTHER).await;

    std::fs::write(&ends, "").expect("written");

    window.reply(model::CAME_LATE).await;
    assert_eq!(times(&ran), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_command_ends_with_dotori_and_the_next_start_tells_so() {
    let home = home("goes-on-quit");
    let (ran, ends, script) = until_told(&home);
    let model = model::start(script).await;
    settings(&home, model);
    let mut running = Running {
        daemon: impatient_daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;
    window.say("확인 명령 실행해 줘").await;
    window.reply(model::GOES_ON).await;
    until("the command starts", || times(&ran) == 1).await;

    let _asking = Window::ask_to_quit(&home).await;
    time::timeout(Duration::from_secs(20), running.daemon.wait())
        .await
        .expect("quits without waiting for the command")
        .expect("quit");
    running.daemon = impatient_daemon(&home);

    Window::open(&home).await.reply(model::STOPPED_UNDER).await;
    stopped_before_its_end(&ran, &ends).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_command_goes_on_when_the_main_session_moves_and_its_end_is_told_there() {
    let mut pcs = GoesOn::on_two_pcs("goes-on-move").await;
    pcs.main_moves().await;

    std::fs::write(&pcs.ends, "").expect("written");

    pcs.there.reply(model::CAME_LATE).await;
    assert!(holds_main(&pcs.later.home));
    assert_eq!(times(&pcs.ran), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_command_whose_pc_restarted_after_the_main_session_left_it_is_told_as_ended() {
    let mut pcs = GoesOn::on_two_pcs("goes-on-gone").await;
    pcs.main_moves().await;

    pcs.first.daemon.kill().await.expect("killed");
    pcs.first.daemon = impatient_daemon(&pcs.first.home);

    pcs.there.reply(model::STOPPED_UNDER).await;
    assert_eq!(times(&pcs.ran), 1);
    std::fs::write(&pcs.ends, "").expect("written");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_quits_stops_a_long_command_once_the_call_has_waited_and_tells_the_next_pc() {
    let mut cut = CutOff::soon_on("goes-on-quits", |home| daemon_that_waits(home, "6000")).await;

    let _asking = Window::ask_to_quit(&cut.first.home).await;
    cut.there.reply(model::UNKNOWN).await;
    cut.there.say("안녕").await;
    cut.there.reply(model::OTHER).await;
    time::timeout(Duration::from_secs(20), cut.first.daemon.wait())
        .await
        .expect("quits once the call has waited")
        .expect("quit");

    cut.there.reply(model::STOPPED_UNDER).await;
    assert_eq!(told_it_quit(&cut.later.home), 1);
    assert_eq!(times(&cut.ran), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_quits_stops_what_it_left_running_and_the_next_pc_hears_so_while_it_is_off() {
    let mut pcs = GoesOn::on_two_pcs("goes-on-off").await;

    let _asking = Window::ask_to_quit(&pcs.first.home).await;
    time::timeout(Duration::from_secs(20), pcs.first.daemon.wait())
        .await
        .expect("quits without waiting for the command")
        .expect("quit");

    pcs.there.reply(model::STOPPED_UNDER).await;
    assert_eq!(told_it_quit(&pcs.later.home), 1);
    stopped_before_its_end(&pcs.ran, &pcs.ends).await;
}

/// Fails when the command of [`until_told`] is still there to see `ends`, which it looks for once
/// a second on Windows.
async fn stopped_before_its_end(ran: &Path, ends: &Path) {
    std::fs::write(ends, "").expect("written");
    time::sleep(Duration::from_secs(3)).await;
    assert_eq!(times(ran), 1, "the command went on without dotori");
}

fn told_it_quit(home: &Path) -> usize {
    recorded(home)
        .iter()
        .filter(|line| line.contains("dotori on that PC quit"))
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_command_the_owner_allowed_on_a_card_is_told_once_it_ended() {
    let home = home("goes-on-card");
    let (ran, ends, script) = until_told(&home);
    let command = script.command.clone();
    let model = model::start(script).await;
    settings(&home, model);
    add_part(&home, "commands_ask", &serde_json::json!(true));
    let _running = Running {
        daemon: impatient_daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;
    window.say("확인 명령 실행해 줘").await;
    let card = window.asked_to_run(&command).await;
    window.decide(card, true).await;
    until("the command starts", || times(&ran) == 1).await;
    time::sleep(Duration::from_secs(1)).await;

    std::fs::write(&ends, "").expect("written");

    window.reply(model::RAN).await;
    assert_eq!(times(&ran), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_quits_while_a_command_runs_lets_the_next_pc_answer_at_once() {
    let mut cut = CutOff::soon("cut-off-quit").await;

    let _asking = Window::ask_to_quit(&cut.first.home).await;
    cut.there.reply(model::UNKNOWN).await;
    cut.there.say("안녕").await;
    cut.there.reply(model::OTHER).await;
    assert!(
        cut.first.daemon.try_wait().expect("asked").is_none(),
        "the command still runs on the PC that quits"
    );

    cut.command_ends();

    cut.there.reply(model::CAME_LATE).await;
    cut.first.daemon.wait().await.expect("ended");
    assert_eq!(times(&cut.ran), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_gets_the_main_session_back_answers_while_its_command_still_runs() {
    let mut cut = CutOff::by_a_move("cut-off-again").await;
    until("the first PC has what the other said", || {
        recorded(&cut.first.home)
            .iter()
            .any(|line| line.contains(model::UNKNOWN))
    })
    .await;
    let model = serde_json::from_str(&cut.model).expect("a model");
    add_part(&cut.first.home, "model", &model);
    until("the first PC has its model again", || {
        kept(&cut.first.home, "first_run").as_deref() == Some("done")
    })
    .await;
    cut.later.daemon.kill().await.expect("killed");

    cut.window.say("안녕").await;
    cut.window.reply(model::OTHER).await;

    cut.command_ends();

    cut.window.reply(model::CAME_LATE).await;
    assert_eq!(times(&cut.ran), 1);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn cards_wait_again_after_a_restart_and_the_work_goes_on_once_the_owner_answers() {
    let home = home("cards");
    let (ran, command) = counted(&home, 0);
    let model = model::start(Script {
        command: command.clone(),
        purpose: String::from("확인 문구를 써요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    settings(&home, model);
    add_part(&home, "commands_ask", &serde_json::json!(true));
    let mut running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;
    window.say("Todoist 토큰 맡길게").await;
    let form = window.asked_to_type().await;
    window.say("확인 명령 실행해 줘").await;
    let card = window.asked_to_run(&command).await;

    running.daemon.kill().await.expect("killed");
    running.daemon = daemon(&home);

    let mut window = Window::open(&home).await;
    assert_eq!(window.asked_to_run(&command).await, card);
    window.decide(card, true).await;
    window.reply(model::RAN).await;
    assert_eq!(times(&ran), 1);

    let mut window = Window::open(&home).await;
    assert_eq!(window.asked_to_type().await, form);
    window
        .send(&FromWindow::Fill {
            id: form,
            values: Some(BTreeMap::from([(
                String::from("value"),
                Secret::from("tok-e2e-123"),
            )])),
        })
        .await;
    window.reply(model::SECRET_KEPT).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_command_the_owner_allowed_before_dotori_stopped_does_not_run_again() {
    let home = home("cards-ran");
    let (ran, command) = counted(&home, 20);
    let model = model::start(Script {
        command: command.clone(),
        purpose: String::from("확인 문구를 써요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    settings(&home, model);
    add_part(&home, "commands_ask", &serde_json::json!(true));
    let mut running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    let mut window = Window::open(&home).await;
    window.greeted().await;
    window.say("확인 명령 실행해 줘").await;
    let card = window.asked_to_run(&command).await;
    window.decide(card, true).await;
    until("the command starts", || times(&ran) == 1).await;

    running.daemon.kill().await.expect("killed");
    running.daemon = daemon(&home);

    Window::open(&home).await.reply(model::UNKNOWN).await;
    assert_eq!(times(&ran), 1);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_card_waits_on_the_pc_that_runs_the_main_session_next() {
    let first = home("cards-first");
    let model = model::start(Script {
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let running = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    let mut window = Window::open(&first).await;
    window.greeted().await;
    let later = home("cards-later");
    let _later_running = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };
    takes_settings_from(&first, &later).await;
    until("the PCs settle on the first", || {
        holds_main(&first) && !holds_main(&later)
    })
    .await;
    let mut there = Window::open(&later).await;
    ready(&mut there).await;

    window.say("Todoist 토큰 맡길게").await;
    let form = window.asked_to_type().await;
    assert_eq!(there.asked_to_type().await, form);
    until("the card is on both PCs", || {
        recorded(&later)
            .iter()
            .any(|line| line.contains("\"step\":\"asked\""))
    })
    .await;
    signal(&running, "-STOP");
    until("the main session moves", || holds_main(&later)).await;

    there
        .send(&FromWindow::Fill {
            id: form,
            values: Some(BTreeMap::from([(
                String::from("value"),
                Secret::from("tok-e2e-123"),
            )])),
        })
        .await;
    there.reply(model::SECRET_KEPT).await;

    there.say("할 일 루틴 만들어 줘").await;
    let routine = there.asked_to_set_up("할 일").await;
    signal(&running, "-CONT");
    there.decide(routine, true).await;
    there.reply(model::ROUTINE_ALLOWED).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_goes_on_where_the_main_session_goes_when_its_pc_quits() {
    a_card_outlives_its_pc("cards-quit", None, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_goes_on_also_when_its_pc_quits_right_after_the_main_session_left_it() {
    a_card_outlives_its_pc("cards-left", None, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_goes_on_also_when_the_next_pc_stores_its_record_late() {
    a_card_outlives_its_pc("cards-late", Some(Duration::from_millis(2500)), false).await;
}

async fn a_card_outlives_its_pc(name: &str, stored_after: Option<Duration>, moved_before: bool) {
    let first = home(name);
    let model = model::start(Script {
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let mut running = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    let mut window = Window::open(&first).await;
    window.greeted().await;
    let later = home(&format!("{name}-later"));
    let _later_running = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };
    takes_settings_from(&first, &later).await;
    until("the PCs settle on the first", || {
        holds_main(&first) && !holds_main(&later)
    })
    .await;
    let mut there = Window::open(&later).await;
    ready(&mut there).await;

    window.say("Todoist 토큰 맡길게").await;
    let form = window.asked_to_type().await;
    window
        .send(&FromWindow::Fill {
            id: form,
            values: Some(BTreeMap::from([(
                String::from("value"),
                Secret::from("tok-e2e-123"),
            )])),
        })
        .await;
    window.reply(model::SECRET_KEPT).await;
    until("the secret is on both PCs", || {
        rusqlite::Connection::open(later.join("data").join("vault.sqlite3"))
            .and_then(|vault| {
                vault.query_row(
                    "SELECT count(*) FROM secrets WHERE name = 'secret:todoist'",
                    [],
                    |row| row.get::<_, i64>(0),
                )
            })
            .is_ok_and(|count| count == 1)
    })
    .await;
    window.say("할 일 루틴 만들어 줘").await;
    let card = window.asked_to_set_up("할 일").await;
    assert_eq!(there.asked_to_set_up("할 일").await, card);
    if let Some(after) = stored_after {
        let held = record_held(&later);
        tokio::spawn(async move {
            time::sleep(after).await;
            drop(held);
        });
    }
    if moved_before {
        lets_main_go(&first);
        until("the first PC lets go", || !holds_main(&first)).await;
    }
    let _asking = Window::ask_to_quit(&first).await;
    running.daemon.wait().await.expect("ended");
    until("the main session moves", || holds_main(&later)).await;

    there.decide(card, true).await;
    there.reply(model::ROUTINE_ALLOWED).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn words_said_to_a_pc_that_just_lost_the_assistant_are_answered() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let first = home("words-first");
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let first_running = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    Window::open(&first).await.greeted().await;
    let later = home("words-later");
    let later_running = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };
    takes_settings_from(&first, &later).await;
    until("the PCs settle on one assistant", || {
        settled(&first, &later)
    })
    .await;
    let (main, home, other) = if holds_main(&first) {
        (&first_running, &first, &later)
    } else {
        (&later_running, &later, &first)
    };
    let mut window = Window::open(home).await;
    ready(&mut window).await;

    signal(main, "-STOP");
    until("the other PC takes the assistant over", || {
        holds_main(other)
    })
    .await;
    window.say("안녕").await;
    signal(main, "-CONT");

    window.reply(model::OTHER).await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn words_said_as_the_pc_that_answers_dies_are_answered_by_the_next() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let first = home("dies-first");
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let mut first_running = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    Window::open(&first).await.greeted().await;
    let later = home("dies-later");
    let _later_running = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };
    takes_settings_from(&first, &later).await;
    until("the PCs settle on the first", || {
        holds_main(&first) && !holds_main(&later)
    })
    .await;
    let mut window = Window::open(&later).await;
    ready(&mut window).await;

    signal(&first_running, "-STOP");
    window.say("안녕").await;
    time::sleep(Duration::from_millis(300)).await;
    first_running.daemon.kill().await.expect("killed");

    window.reply(model::OTHER).await;
}

/// Makes the PC at `home` run jobs with a stand-in for Claude Code that finishes each at once
/// and writes down that it ran in `ran` in the folder it gives. That folder is beside `home`, as
/// the sandbox a job runs in hides `home` itself.
#[cfg(unix)]
fn runs_jobs(home: &Path) -> PathBuf {
    runs_jobs_after(home, "")
}

/// Like `runs_jobs`, with a stand-in that runs the shell lines `first` before it finishes a job.
#[cfg(unix)]
fn runs_jobs_after(home: &Path, first: &str) -> PathBuf {
    let beside = home.with_extension("agent");
    let _ = std::fs::remove_dir_all(&beside);
    std::fs::create_dir_all(&beside).expect("a folder for the agent");
    let ran = beside.join("ran");
    let agent = beside.join("agent.sh");
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = --version ]; then echo '2.1.0 (Claude Code)'; exit; fi\n\
         while read -r line; do\n\
         case $line in *'\"type\":\"user\"'*) ;; *) continue ;; esac\n\
         echo ran >> '{}'\n\
         {first}\n\
         echo '{}'\n\
         done\n",
        ran.display(),
        serde_json::json!({
            "type": "result", "subtype": "success", "is_error": false, "result": "맑아요."
        }),
    );
    dotori_testing::program(&agent, &script);
    add_part(
        home,
        "sub_sessions",
        &serde_json::json!({ "providers": [{
            "id": "0192f0c8-0000-7000-8000-00000000000a",
            "label": "Work",
            "kind": "claude-code",
            "command": agent,
        }] }),
    );
    beside
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_owner_hears_how_far_a_job_got_while_it_still_runs() {
    let model = model::start(Script::default()).await;
    let main = home("how-far");
    settings(&main, model);
    let go = main.with_extension("agent").join("go");
    let step = serde_json::json!({
        "type": "assistant",
        "message": { "content": [{
            "type": "tool_use", "id": "t1", "name": "Bash",
            "input": { "command": "print-the-forecast" }
        }] }
    });
    let agent = runs_jobs_after(
        &main,
        &format!(
            "echo '{step}'; while [ ! -e '{}' ]; do sleep 0.1; done",
            go.display()
        ),
    );
    let _running = Running {
        daemon: steady_daemon(&main),
        home: main.clone(),
    };
    let mut window = Window::open(&main).await;
    window.greeted().await;

    window.say("이번 주 날씨 맡겨 줘").await;
    window
        .until("the job's first step", |event| match event {
            ToWindow::JobNow { now } if now.count == 1 => Some(()),
            _ => None,
        })
        .await;
    window.say("지금 어디까지 됐어?").await;
    let told = window
        .until("how far it got", |event| match event {
            ToWindow::Reply { text, .. } => text.strip_prefix(model::HOW_FAR).map(str::to_owned),
            _ => None,
        })
        .await;
    std::fs::write(&go, "").expect("the job may finish");
    window.reply(model::HANDED_BACK).await;

    let listed = told.lines().find(|line| line.starts_with('{'));
    let told: serde_json::Value =
        serde_json::from_str(listed.expect("a listing")).expect("the jobs");
    let job = &told["jobs"][0];
    assert_eq!(job["title"], model::HANDED_TITLE);
    assert_eq!(job["channel"], "default");
    assert_eq!(job["status"], "running");
    assert_eq!(job["steps_so_far"], 1);
    assert!(!told.to_string().contains("print-the-forecast"), "{told}");
    let _ = std::fs::remove_dir_all(&agent);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_job_runs_on_a_pc_that_does_not_know_its_line_here_is_gone() {
    let model = model::start(Script {
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let main = home("cut-main");
    settings(&main, model);
    add_part(&main, "peers", &serde_json::json!({}));
    chosen_now(&main);
    let _main_running = Running {
        daemon: steady_daemon(&main),
        home: main.clone(),
    };
    let mut window = Window::open(&main).await;
    window.greeted().await;
    let between = home("cut-between");
    settings(&between, model);
    drop_model(&between);
    add_part(&between, "peers", &serde_json::json!({}));
    let _between_running = Running {
        daemon: steady_daemon(&between),
        home: between.clone(),
    };
    takes_settings_from(&main, &between).await;
    let runner = home("cut-runner");
    settings(&runner, model);
    drop_model(&runner);
    let agent = runs_jobs(&runner);
    let _runner_running = Running {
        daemon: steady_daemon(&runner),
        home: runner.clone(),
    };
    let (cut, cuts) = tokio::sync::watch::channel(false);
    let proxied = one_sided_proxy(format!("127.0.0.1:{}", peer_port(&main)), cuts).await;
    join_through(&proxied, &main, &runner).await;
    settings_came(&runner).await;
    let key = |home: &Path| {
        let home = home.to_path_buf();
        async move { dotori_link::hex(&support::home::identity(&home).await.public) }
    };
    let (main_key, between_key, runner_key) =
        (key(&main).await, key(&between).await, key(&runner).await);
    until("the three PCs link", || {
        reaches_directly(&main, &runner_key) == Some(true)
            && reaches_directly(&main, &between_key) == Some(true)
            && reaches_directly(&runner, &between_key) == Some(true)
            && reaches_directly(&runner, &main_key) == Some(true)
            && holds_main(&main)
            && !holds_main(&between)
            && !holds_main(&runner)
            && std::fs::read_to_string(runner.join("daemon.log"))
                .is_ok_and(|log| log.contains("dotori: running"))
    })
    .await;
    time::sleep(Duration::from_secs(1)).await;

    cut.send_replace(true);
    until("the main PC reaches the other through the third", || {
        reaches_directly(&main, &runner_key) == Some(false)
    })
    .await;
    window.say("이번 주 날씨 맡겨 줘").await;
    let ended = window
        .until("the job to end", |event| match event {
            ToWindow::JobNow { now } => now.ended,
            _ => None,
        })
        .await;
    window.reply(model::HANDED_BACK).await;

    assert!(ended.finished, "{:?}", outcomes(&main));
    let runs = std::fs::read_to_string(agent.join("ran")).expect("the agent ran");
    assert_eq!(runs.lines().count(), 1, "it ran once");
    let _ = std::fs::remove_dir_all(&agent);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_document_on_another_pc_is_read_there_without_a_sub_session() {
    let script = Script {
        think: Duration::from_millis(50),
        ..Script::default()
    };
    let model = model::start(script.clone()).await;
    let first = home("document-first");
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    add_part(&first, "pc", &serde_json::json!({ "name": "first-pc" }));
    chosen_now(&first);
    let first = Running {
        daemon: daemon(&first),
        home: first,
    };
    Window::open(&first.home).await.greeted().await;
    let later = home("document-later");
    let later = Running {
        daemon: daemon(&later),
        home: later,
    };
    takes_settings_from(&first.home, &later.home).await;
    until("the PCs settle on the first", || {
        holds_main(&first.home) && !holds_main(&later.home)
    })
    .await;
    let mut there = Window::open(&later.home).await;
    ready(&mut there).await;

    let document = Path::new(env!("CARGO_MANIFEST_DIR")).join("../document/fixtures/pages.docx");
    there
        .say_with("이 문서 읽어 줘", vec![document.display().to_string()])
        .await;
    let read = there
        .until("what the document says", |event| match event {
            ToWindow::Reply { text, .. } => text.strip_prefix(model::READ).map(str::to_owned),
            _ => None,
        })
        .await;

    assert!(read.contains("--- 1쪽 ---"), "{read}");
    let kept = |home: &Path| home.join("cache").join("documents.sqlite3").exists();
    assert!(kept(&later.home), "the PC that has the document parsed it");
    assert!(!kept(&first.home), "the main PC did not");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_on_another_pc_is_sent_from_there_also_after_the_main_session_moved() {
    let model = model::start(Script {
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let first = home("send-first");
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    add_part(&first, "pc", &serde_json::json!({ "name": "first-pc" }));
    chosen_now(&first);
    let first = Running {
        daemon: daemon(&first),
        home: first,
    };
    let mut window = Window::open(&first.home).await;
    window.greeted().await;
    let later = home("send-later");
    let later = Running {
        daemon: daemon(&later),
        home: later,
    };
    takes_settings_from(&first.home, &later.home).await;
    until("the PCs settle on the first", || {
        holds_main(&first.home) && !holds_main(&later.home)
    })
    .await;
    let mut there = Window::open(&later.home).await;
    ready(&mut there).await;
    let file = |name: &str| {
        let path = std::env::temp_dir().join(format!("dotori-e2e-{}-{name}", std::process::id()));
        std::fs::write(&path, name).expect("written");
        path.display().to_string()
    };
    let copied = |home: &Path, sent: &[String], holds: &str| {
        let [sent] = sent else {
            panic!("one file: {sent:?}");
        };
        assert!(Path::new(sent).starts_with(home), "{sent}");
        assert_eq!(std::fs::read_to_string(sent).expect("copied"), holds);
    };

    there
        .say_with("이 파일 돌려줘", vec![file("one.txt")])
        .await;
    copied(&first.home, &window.file_back().await, "one.txt");

    window
        .say_with("이 파일 돌려줘", vec![file("two.txt")])
        .await;
    window.file_back().await;
    there.file_back().await;
    there.file_back().await;
    lets_main_go(&first.home);
    until("the later PC runs the main session", || {
        holds_main(&later.home)
    })
    .await;
    there.say("아까 그 파일 돌려줘").await;
    copied(&later.home, &there.file_back().await, "two.txt");
}

/// A program connector that writes each note it is asked to keep in the file it is started with.
#[cfg(unix)]
const NOTES: &str = r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if "id" not in message:
        continue
    method = message["method"]
    if method == "initialize":
        result = {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "notes"}}
    elif method == "tools/list":
        result = {"tools": [{"name": "add", "description": "Keeps a note.", "inputSchema": {"type": "object"}}]}
    elif method != "tools/call":
        result = {}
    else:
        with open(sys.argv[1], "a") as kept:
            kept.write(json.dumps(message["params"]["arguments"]) + "\n")
        result = {"content": [{"type": "text", "text": "kept by the program"}]}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}) + "\n")
    sys.stdout.flush()
"#;

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_program_connector_works_on_its_pc_wherever_the_main_session_runs() {
    let first = home("notes-first");
    let kept_notes = first.with_extension("notes");
    let _ = std::fs::remove_file(&kept_notes);
    let model = model::start(Script {
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let _first_running = Running {
        daemon: daemon(&first),
        home: first.clone(),
    };
    let mut window = Window::open(&first).await;
    window.greeted().await;
    let later = home("notes-later");
    let _later_running = Running {
        daemon: daemon(&later),
        home: later.clone(),
    };
    takes_settings_from(&first, &later).await;
    until("the PCs settle on the first", || {
        holds_main(&first) && !holds_main(&later)
    })
    .await;
    let mut there = Window::open(&later).await;
    ready(&mut there).await;

    add_part(
        &later,
        "mcp",
        &serde_json::json!([{
            "name": "notes",
            "command": "python3",
            "args": ["-c", NOTES, kept_notes],
            "ask": "every",
        }]),
    );
    let card = time::timeout(WAIT, async {
        loop {
            there.say("우유 메모해 줘").await;
            let card = window.asked_to_note().await;
            assert_eq!(there.asked_to_note().await, card);
            if let Some(card) = card {
                return card;
            }
            time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("the main PC knows the tool in time");
    assert!(!kept_notes.exists(), "it waits for the owner");
    window.decide(card, true).await;
    window.reply(model::NOTED).await;
    assert_eq!(times(&kept_notes), 1);

    window.say("우유 메모 또 해 줘").await;
    let card = there.asked_to_note().await.expect("a card");
    until("the card is on both PCs", || {
        recorded(&later)
            .iter()
            .filter(|line| line.contains("\"step\":\"asked\""))
            .count()
            == 2
    })
    .await;
    lets_main_go(&first);
    until("the main session moves", || holds_main(&later)).await;
    there.decide(card, true).await;
    there.reply(model::NOTED).await;
    assert_eq!(
        times(&kept_notes),
        2,
        "the card went on to the same connector"
    );
}

/// Where the size of what dotori sends before any conversation is kept: the system prompt and each
/// tool, in characters.
#[cfg(target_os = "linux")]
const PROMPT_SIZE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/prompt_size.json");
/// Set to write the size as it is now to [`PROMPT_SIZE`], once a change to it is meant.
#[cfg(target_os = "linux")]
const KEEP_PROMPT_SIZE: &str = "DOTORI_KEEP_PROMPT_SIZE";

#[cfg(target_os = "linux")]
fn prompt_size(request: &serde_json::Value) -> BTreeMap<String, usize> {
    let count = |value: &serde_json::Value| value.to_string().chars().count();
    let tools = request["tools"].as_array().into_iter().flatten();
    let mut sizes: BTreeMap<String, usize> = tools
        .map(|tool| {
            let name = tool["function"]["name"].as_str().expect("a tool's name");
            (name.to_owned(), count(tool))
        })
        .collect();
    sizes.insert(
        String::from("(system prompt)"),
        count(&request["messages"][0]["content"]),
    );
    sizes
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn what_is_sent_before_any_conversation_stays_as_small_as_it_was() {
    let first = std::sync::Arc::<std::sync::OnceLock<serde_json::Value>>::default();
    let model = model::start(Script {
        first: std::sync::Arc::clone(&first),
        ..Script::default()
    })
    .await;
    let home = home("size");
    settings(&home, model);
    add_part(
        &home,
        "sub_sessions",
        &serde_json::json!({ "providers": [{
            "id": "0192f0c8-0000-7000-8000-00000000d0e1",
            "label": "Agent",
            "kind": "claude-code",
            "command": "/bin/true",
        }] }),
    );
    let _running = Running {
        daemon: daemon(&home),
        home: home.clone(),
    };
    Window::open(&home).await.greeted().await;

    let request = first.get().expect("the greeting asked the model");
    assert_eq!(request["messages"][0]["role"], "system");
    let now = prompt_size(request);
    assert!(
        now.contains_key("delegate"),
        "a tool every setup has: {now:?}"
    );
    if std::env::var_os(KEEP_PROMPT_SIZE).is_some() {
        let kept = serde_json::to_string_pretty(&now).expect("JSON");
        std::fs::write(PROMPT_SIZE, format!("{kept}\n")).expect("kept");
        return;
    }
    let kept: BTreeMap<String, usize> =
        serde_json::from_str(&std::fs::read_to_string(PROMPT_SIZE).expect("the kept size"))
            .expect("sizes by name");
    let total = |sizes: &BTreeMap<String, usize>| sizes.values().sum::<usize>();
    let (before, after) = (total(&kept), total(&now));
    let names: std::collections::BTreeSet<&String> = kept.keys().chain(now.keys()).collect();
    let moved: Vec<String> = names
        .into_iter()
        .filter(|name| kept.get(*name) != now.get(*name))
        .map(|name| {
            let size = |sizes: &BTreeMap<String, usize>| sizes.get(name).copied().unwrap_or(0);
            format!("  {name}: {} -> {}", size(&kept), size(&now))
        })
        .collect();
    assert!(
        before.abs_diff(after) * 100 <= before,
        "The system prompt and the tools, which go with every request, went from {before} to \
         {after} characters:\n{}\nShorten them if you can. If the change is meant, keep the new \
         size and commit it:\n  {KEEP_PROMPT_SIZE}=1 cargo test -p dotori --test e2e \
         what_is_sent_before",
        moved.join("\n")
    );
}

/// Ends the daemon and waits until it is gone, as a PC turned off.
async fn turn_off(running: &mut Running) {
    let _ = running.daemon.start_kill();
    let _ = running.daemon.wait().await;
}

fn says(home: &Path, words: &str) -> bool {
    recorded(home).iter().any(|line| line.contains(words))
}

/// Waits until the daemon at `running` quit by itself, and starts it again as its tray does.
async fn starts_over(running: &mut Running) {
    let ended = time::timeout(WAIT, running.daemon.wait())
        .await
        .expect("it quits in time")
        .expect("it ended");
    assert!(ended.success(), "{ended}");
    assert!(kept(&running.home, "behind").is_some());
    running.daemon = daemon(&running.home);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_restored_on_one_pc_takes_the_place_of_what_the_others_hold() {
    const KEPT: &str = "백업하기 전에 한 말";
    const UNDONE: &str = "백업한 뒤에 한 말";
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        ..Script::default()
    })
    .await;
    let [first, later, off] = ["restored-first", "restored-later", "restored-off"].map(home);
    settings(&first, model);
    add_part(&first, "peers", &serde_json::json!({}));
    chosen_now(&first);
    let running = |home: &PathBuf| Running {
        daemon: daemon(home),
        home: home.clone(),
    };
    let mut first_runs = running(&first);
    let mut later_runs = running(&later);
    let mut off_runs = running(&off);
    Window::open(&first).await.greeted().await;
    takes_settings_from(&first, &later).await;
    takes_settings_from(&first, &off).await;
    let mut window = Window::open(&first).await;
    ready(&mut window).await;
    window.say(KEPT).await;
    window.reply(model::OTHER).await;
    until("every PC holds what was said", || {
        [&first, &later, &off].iter().all(|home| says(home, KEPT))
    })
    .await;

    turn_off(&mut first_runs).await;
    let backup = home("restored-backup");
    copy_folder(&first.join("data"), &backup);
    first_runs.daemon = daemon(&first);
    let mut window = Window::open(&first).await;
    ready(&mut window).await;
    window.say(UNDONE).await;
    window.reply(model::OTHER).await;
    until("the others hold it too", || {
        [&later, &off].iter().all(|home| says(home, UNDONE))
    })
    .await;
    turn_off(&mut off_runs).await;
    turn_off(&mut first_runs).await;
    let generation = r#"{"count":1,"at_ms":1700000000000,"id":"one"}"#;
    copy_folder(&backup, &first.join("restoring").join("waits"));
    keep(&first, "restoring", generation);
    first_runs.daemon = daemon(&first);
    until("the PC the backup was restored on has it", || {
        kept(&first, "generation").is_some_and(|held| held == generation)
    })
    .await;

    starts_over(&mut later_runs).await;
    until("the PC that ran has the restored data", || {
        kept(&later, "generation").is_some_and(|held| held == generation)
            && kept(&later, "refilling").is_none()
    })
    .await;
    assert!(says(&later, KEPT) && !says(&later, UNDONE));
    #[cfg(target_os = "linux")]
    {
        keep(&off, "server", "on");
        off_runs.daemon = support::daemon::server(&off);
    }
    #[cfg(not(target_os = "linux"))]
    {
        off_runs.daemon = daemon(&off);
        starts_over(&mut off_runs).await;
    }
    until("the PC that was off has the restored data", || {
        kept(&off, "generation").is_some_and(|held| held == generation)
            && kept(&off, "refilling").is_none()
    })
    .await;
    assert!(says(&off, KEPT) && !says(&off, UNDONE));
    #[cfg(target_os = "linux")]
    assert!(
        matches!(off_runs.daemon.try_wait(), Ok(None)),
        "a server starts over as the same process, which its service watches"
    );
    assert!(!says(&first, UNDONE));
    until("both may run the assistant again", || {
        [&later, &off]
            .iter()
            .all(|home| kept(home, "first_run").as_deref() == Some("done"))
    })
    .await;
    for home in [&first, &later, &off] {
        assert!(home.join("put-aside").exists());
    }

    turn_off(&mut first_runs).await;
    let mut window = Window::open(&off).await;
    window
        .until("what was said before the backup", |event| {
            matches!(event, ToWindow::Owner { text, .. } if text.contains(KEPT)).then_some(())
        })
        .await;
    ready(&mut window).await;
    window.say("안녕").await;
    window.reply(model::OTHER).await;
    let _ = std::fs::remove_dir_all(&backup);
}
