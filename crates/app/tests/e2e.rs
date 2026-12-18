#![allow(
    clippy::disallowed_methods,
    reason = "tests start programs as they are, with no window to keep closed"
)]

mod support;

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use dotori_connectors::channel::app::FromWindow;
use dotori_connectors::channel::app::Hello;
use dotori_connectors::channel::app::ToWindow;
use dotori_connectors::channel::form::Closed;
use dotori_connectors::channel::form::Form;
use dotori_connectors::quote::QuoteForm;
use dotori_connectors::quote::SpeakerForm;
use dotori_core::llm::Failure;
use dotori_secret::Secret;
use serde_json::Value;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::io::Lines;
use tokio::net::TcpStream;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::process::Child;
use tokio::process::Command;
use tokio::time;

use support::model;
use support::model::Script;

const WAIT: Duration = Duration::from_secs(120);
const OFFLINE: &str = "http://127.0.0.1:9";

struct Running {
    daemon: Child,
    home: PathBuf,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.daemon.start_kill();
        if std::thread::panicking()
            && let Ok(log) = std::fs::read_to_string(self.home.join("daemon.log"))
        {
            eprintln!("daemon.log:\n{log}");
        }
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.home).is_ok() || !self.home.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The port and token the daemon keeps in this PC's store while it runs.
fn daemon_door(store: &Path) -> Option<(u16, String)> {
    if !store.exists() {
        return None;
    }
    rusqlite::Connection::open(store)
        .and_then(|store| {
            store.query_row(
                "SELECT port, token FROM doors WHERE name = 'daemon'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .ok()
}

struct Window {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
}

impl Window {
    async fn open(home: &Path) -> Self {
        Self::greet(home, false).await
    }

    /// A connection that only asks dotori to quit, as an update does.
    async fn ask_to_quit(home: &Path) -> Self {
        Self::greet(home, true).await
    }

    async fn greet(home: &Path, quit: bool) -> Self {
        let store = home.join("pc.sqlite3");
        let stream = time::timeout(WAIT, async {
            loop {
                if let Some((port, token)) = daemon_door(&store)
                    && let Ok(stream) = TcpStream::connect(("127.0.0.1", port)).await
                {
                    return (stream, token);
                }
                time::sleep(Duration::from_millis(200)).await;
            }
        })
        .await
        .expect("the daemon opens its door in time");
        let (stream, token) = stream;
        let (read, write) = stream.into_split();
        let mut window = Self {
            lines: BufReader::new(read).lines(),
            write,
        };
        let token = Secret::new(token);
        window
            .send(&Hello {
                token,
                build: None,
                quit,
            })
            .await;
        window
    }

    async fn send(&mut self, message: &impl serde::Serialize) {
        let mut line = serde_json::to_string(message).expect("json");
        line.push('\n');
        self.write
            .write_all(line.as_bytes())
            .await
            .expect("sent to the daemon");
    }

    async fn say(&mut self, text: &str) {
        self.send(&FromWindow::Say {
            quote: None,
            files: Vec::new(),
            text: text.to_owned(),
        })
        .await;
    }

    async fn until<T>(&mut self, what: &str, mut pick: impl FnMut(&ToWindow) -> Option<T>) -> T {
        time::timeout(WAIT, async {
            loop {
                let line = self
                    .lines
                    .next_line()
                    .await
                    .expect("read from the daemon")
                    .expect("the daemon keeps the window open");
                if let Ok(event) = serde_json::from_str::<ToWindow>(&line)
                    && let Some(found) = pick(&event)
                {
                    return found;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{what} in time"))
    }

    async fn greeted(&mut self) {
        let (mut live, mut greeted) = (false, false);
        self.until("the backlog to end and the first greeting", |event| {
            match event {
                ToWindow::Live => live = true,
                ToWindow::Traffic {
                    channel, who, text, ..
                } if channel == "greeting" && who == "dotori" && text == model::GREETED => {
                    greeted = true;
                }
                _ => {}
            }
            (live && greeted).then_some(())
        })
        .await;
    }

    async fn reply(&mut self, expected: &str) {
        self.until(&format!("the reply {expected:?}"), |event| match event {
            ToWindow::Reply { text, .. } if text == expected => Some(()),
            _ => None,
        })
        .await;
    }

    async fn asked_to_run(&mut self, command: &str) -> u64 {
        self.until("a request to run the command", |event| match event {
            ToWindow::Ask {
                id, tool, input, ..
            } if tool.ends_with("run_shell") && input.contains(command) => Some(*id),
            _ => None,
        })
        .await
    }

    async fn decide(&mut self, id: u64, ok: bool) {
        self.send(&FromWindow::Decide {
            id,
            ok,
            app_wide: false,
        })
        .await;
        self.until("the decision shown", |event| match event {
            ToWindow::Decided {
                id: decided,
                ok: shown,
            } if *decided == id && *shown == ok => Some(()),
            _ => None,
        })
        .await;
    }
}

fn home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("dotori-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a home");
    home
}

fn settings(home: &Path, model: std::net::SocketAddr) {
    let parts = [
        (
            "model",
            serde_json::json!({
                "provider": "openai-compatible",
                "base_url": format!("http://{model}/v1"),
                "model": "fake",
            }),
        ),
        (
            "browser",
            serde_json::json!({ "path": "no-browser-in-e2e" }),
        ),
        (
            "memory",
            serde_json::json!({
                "embeddings": { "base_url": format!("http://{model}/v1"), "model": "fake" },
            }),
        ),
    ];
    std::fs::create_dir_all(home.join("data")).expect("a data folder");
    let mut store =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS parts (name TEXT PRIMARY KEY, value TEXT NOT NULL); \
             CREATE TABLE IF NOT EXISTS part_times (name TEXT PRIMARY KEY, changed_ms INTEGER NOT NULL); \
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL); \
             PRAGMA user_version = 1;",
        )
        .expect("made");
    let written = store
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .expect("writing");
    for (name, value) in parts {
        written
            .execute(
                "INSERT OR REPLACE INTO parts (name, value) VALUES (?1, ?2)",
                [name, &value.to_string()],
            )
            .expect("kept");
    }
    written
        .execute(
            "INSERT INTO meta (key, value) VALUES ('changes', 1) \
             ON CONFLICT (key) DO UPDATE SET value = meta.value + 1",
            [],
        )
        .expect("counted");
    written.commit().expect("written");
}

fn daemon(home: &Path) -> Child {
    let log = std::fs::File::create(home.join("daemon.log")).expect("a log");
    Command::new(env!("CARGO_BIN_EXE_dotori"))
        .env("DOTORI_TEST_WITHOUT_TRAY", "1")
        .env("DOTORI_HOME", home)
        .env("HTTPS_PROXY", OFFLINE)
        .env("HTTP_PROXY", OFFLINE)
        .env("ALL_PROXY", OFFLINE)
        .env("NO_PROXY", "127.0.0.1,localhost")
        .stdin(Stdio::null())
        .stdout(log.try_clone().expect("a log"))
        .stderr(log)
        .kill_on_drop(true)
        .spawn()
        .expect("the daemon starts")
}

fn instructions(home: &Path) -> Option<Value> {
    let settings =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    let kept: Option<String> = settings
        .query_row(
            "SELECT value FROM parts WHERE name = 'instructions'",
            [],
            |row| row.get(0),
        )
        .ok();
    kept.map(|kept| serde_json::from_str(&kept).expect("json"))
}

fn recorded(home: &Path) -> Vec<String> {
    let mut texts = Vec::new();
    for file in std::fs::read_dir(home.join("data").join("record")).expect("a record") {
        let file = file.expect("a file").path();
        if file.extension().and_then(|extension| extension.to_str()) != Some("sqlite3") {
            continue;
        }
        let record = rusqlite::Connection::open(&file).expect("a record");
        let mut lines = record.prepare("SELECT line FROM records").expect("lines");
        texts.extend(
            lines
                .query_map([], |row| row.get::<_, String>(0))
                .expect("read")
                .map(|line| line.expect("a line")),
        );
    }
    texts
}

fn routines_named(home: &Path, name: &str) -> i64 {
    let named = format!("\"name\": \"{name}\"");
    let Ok(files) = std::fs::read_dir(home.join("data").join("routines")) else {
        return 0;
    };
    let count = files
        .filter_map(Result::ok)
        .filter(|file| {
            file.path()
                .extension()
                .is_some_and(|extension| extension == "js")
        })
        .filter(|file| {
            std::fs::read_to_string(file.path()).is_ok_and(|source| source.contains(&named))
        })
        .count();
    i64::try_from(count).unwrap_or(i64::MAX)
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
    })
    .await;
    let home = home("decide");
    settings(&home, model);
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
        "read_desktop",
        "act_on_desktop",
    ] {
        assert!(
            named.iter().any(|name| name == owner),
            "the main session has {owner}: {named:?}"
        );
    }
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
                } if *id == connector => Some(()),
                _ => None,
            },
        )
        .await;
    window.reply(model::CONNECTOR_ADDED).await;

    window.say("할 일 루틴 만들어 줘").await;
    let grant = window
        .until(
            "a card that asks to let the routine use the token",
            |event| match event {
                ToWindow::Form {
                    id,
                    form: Form::Grant { .. },
                    ..
                } => Some(*id),
                _ => None,
            },
        )
        .await;
    window
        .send(&FromWindow::Fill {
            id: grant,
            values: Some(BTreeMap::new()),
        })
        .await;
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

#[tokio::test(flavor = "multi_thread")]
async fn a_model_changed_in_the_settings_answers_the_next_message_without_a_restart() {
    let script = |tools: &std::sync::Arc<std::sync::Mutex<Vec<String>>>| Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        tools: std::sync::Arc::clone(tools),
        results: std::sync::Arc::default(),
    };
    let (first_heard, second_heard) = (std::sync::Arc::default(), std::sync::Arc::default());
    let first = model::start(script(&first_heard)).await;
    let second = model::start(script(&second_heard)).await;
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
                ToWindow::Live => live = true,
                ToWindow::Traffic { channel, text, .. }
                    if channel == "greeting" && text == model::GREETED =>
                {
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
    time::sleep(Duration::from_secs(3)).await;
    window.say("다시 안녕").await;
    window.reply(model::OTHER).await;

    assert!(
        heard_second(&second_heard),
        "the next message went to the model the settings name now"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_conversation_is_summarized_and_what_the_owner_said_in_it_is_extracted() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::new(),
        think: Duration::from_millis(50),
        tools: std::sync::Arc::default(),
        results: std::sync::Arc::default(),
    })
    .await;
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
                ToWindow::Live => live = true,
                ToWindow::Traffic { channel, text, .. }
                    if channel == "greeting" && text == model::GREETED =>
                {
                    greeted = true;
                }
                _ => {}
            }
            (live && greeted).then_some(())
        })
        .await;

    window.say("나 커피는 아이스로 마셔").await;
    window.reply(model::LISTED).await;
    for n in 0..3 {
        window.say(&format!("{n}{}", "a".repeat(90_000))).await;
        window.reply(model::OTHER).await;
    }

    let carried = format!("{}{}", model::CARRIED, model::summary(4));
    let mut carrying = false;
    for _ in 0..20 {
        window.say("앞의 대화를 요약한 것이 있어?").await;
        carrying = window
            .until("a reply to the question", |event| match event {
                ToWindow::Reply { text, .. } if text == model::OTHER => Some(false),
                ToWindow::Reply { text, .. } if *text == carried => Some(true),
                _ => None,
            })
            .await;
        if carrying {
            break;
        }
        time::sleep(Duration::from_millis(500)).await;
    }
    assert!(carrying, "no request carried the summary");

    for _ in 0..20 {
        window.say("내가 커피 어떻게 마시지?").await;
        let recalled = window
            .until("a reply about coffee", |event| match event {
                ToWindow::Reply { text, .. } if text == model::LISTED => Some(false),
                ToWindow::Reply { text, .. } if text == model::RECALLED => Some(true),
                _ => None,
            })
            .await;
        if recalled {
            assert!(
                !recorded(&home)
                    .iter()
                    .any(|text| text.contains("add_facts")),
                "the raw record keeps nothing of extraction"
            );
            return;
        }
        time::sleep(Duration::from_millis(500)).await;
    }
    panic!("the summary did not lead extraction to keep what the owner said about coffee");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_that_fails_tells_the_window_and_answers_when_the_owner_tries_again() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        tools: std::sync::Arc::default(),
        results: std::sync::Arc::default(),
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
                ToWindow::Live => live = true,
                ToWindow::Traffic { channel, text, .. }
                    if channel == "greeting" && text == model::GREETED =>
                {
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
    window.send(&FromWindow::Retry).await;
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
        tools: std::sync::Arc::default(),
        results: std::sync::Arc::default(),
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
            matches!(event, ToWindow::Live).then_some(())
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

#[tokio::test(flavor = "multi_thread")]
async fn an_ask_to_quit_ends_dotori_and_closes_its_windows() {
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(200),
        tools: std::sync::Arc::default(),
        results: std::sync::Arc::default(),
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
            matches!(event, ToWindow::Live).then_some(())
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

fn kept(home: &Path, key: &str) -> Option<String> {
    let store = home.join("pc.sqlite3");
    if !store.exists() {
        return None;
    }
    let store = rusqlite::Connection::open(store).ok()?;
    store.busy_timeout(WAIT).ok()?;
    store
        .query_row("SELECT value FROM kept WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .ok()
}

fn keep(home: &Path, key: &str, value: &str) {
    let store = rusqlite::Connection::open(home.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT INTO kept (key, value) VALUES (?1, ?2) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )
        .expect("kept");
}

async fn until_kept(home: &Path, key: &str) -> String {
    time::timeout(WAIT, async {
        loop {
            if let Some(value) = kept(home, key) {
                return value;
            }
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{key} kept in time"))
}

fn part(home: &Path, name: &str) -> Option<String> {
    let settings = rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).ok()?;
    settings
        .query_row("SELECT value FROM parts WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .ok()
}

fn add_part(home: &Path, name: &str, value: &Value) {
    let store =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT OR REPLACE INTO parts (name, value) VALUES (?1, ?2)",
            [name, &value.to_string()],
        )
        .expect("kept");
    store
        .execute(
            "UPDATE meta SET value = value + 1 WHERE key = 'changes'",
            [],
        )
        .expect("counted");
}

/// Marks every part of the settings at `home` as chosen now, as the settings window does, so
/// another PC takes them.
fn chosen_now(home: &Path) {
    let store =
        rusqlite::Connection::open(home.join("data").join("settings.sqlite3")).expect("settings");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_millis();
    store
        .execute(
            "INSERT OR REPLACE INTO part_times (name, changed_ms) SELECT name, ?1 FROM parts",
            [i64::try_from(now).expect("a time")],
        )
        .expect("timed");
}

/// Held by each test whose PC listens for the others, since every PC listens on the same port.
static LISTENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Joins the PC at `first` from the PC at `later`, as the greeting's link does: `first` hands
/// out a code, and `later` takes it and keeps `first` among its PCs.
async fn join_from(first: &Path, later: &Path) {
    use dotori_connectors::peer::Code;
    use dotori_connectors::peer::Identity;
    use dotori_connectors::peer::Invite;
    use dotori_connectors::peer::PORT;
    use dotori_connectors::peer::hub::KeptInMemory;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::now;
    use dotori_connectors::peer::wire::Hello;

    let inviting = Identity::read(&until_kept(first, "peer_key").await).expect("a key pair");
    let (invite, secret) = Invite::new(now() + 600).expect("an invite");
    let store = rusqlite::Connection::open(first.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT INTO invite (only, secret, until_ms) VALUES (1, ?1, ?2)",
            rusqlite::params![
                invite.secret.expose(),
                i64::try_from(invite.until * 1000).expect("a time")
            ],
        )
        .expect("an invite kept");
    let code = Code {
        public_key: inviting.public,
        secret,
        addresses: vec![format!("127.0.0.1:{PORT}")],
    };
    let joining = Identity::read(&until_kept(later, "peer_key").await).expect("a key pair");
    let hello = Hello {
        device: until_kept(later, "device").await,
        name: String::from("later"),
        address: None,
    };
    let book = KeptInMemory::default();
    let peer = join(&joining, &hello, &code, &code.addresses, &book)
        .await
        .expect("joined");
    let store = rusqlite::Connection::open(later.join("pc.sqlite3")).expect("the PC's store");
    store.busy_timeout(WAIT).expect("waits");
    store
        .execute(
            "INSERT INTO peers (key, device, name, address, since_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                peer.public_key,
                peer.device,
                peer.name,
                peer.address,
                i64::try_from(peer.since * 1000).expect("a time")
            ],
        )
        .expect("the PC kept");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_joins_shows_the_conversation_so_far_at_once() {
    let _listening = LISTENING.lock().await;
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        tools: std::sync::Arc::default(),
        results: std::sync::Arc::default(),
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

fn holds_main(home: &Path) -> bool {
    let log = std::fs::read_to_string(home.join("daemon.log")).unwrap_or_default();
    log.lines()
        .rfind(|line| line.ends_with("runs the assistant now"))
        .is_some_and(|line| line.contains("this PC"))
}

async fn ready(window: &mut Window) {
    window
        .until("the backlog to end", |event| {
            matches!(event, ToWindow::Live).then_some(())
        })
        .await;
}

async fn takes_settings_from(first: &Path, later: &Path) {
    join_from(first, later).await;
    time::timeout(WAIT, async {
        while !part(later, "model").is_some_and(|model| model.contains("fake")) {
            time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the model comes over in time");
    keep(later, "first_run", "done");
}

#[tokio::test(flavor = "multi_thread")]
async fn two_pcs_linked_only_through_a_third_see_each_others_conversation() {
    let _listening = LISTENING.lock().await;
    let model = model::start(Script {
        command: String::from("echo e2e"),
        purpose: String::from("확인 문구를 출력해요"),
        think: Duration::from_millis(50),
        tools: std::sync::Arc::default(),
        results: std::sync::Arc::default(),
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
            let holding: Vec<&PathBuf> = ends.iter().filter(|end| holds_main(end)).collect();
            if holding.len() == 1 {
                return holding[0].clone();
            }
            time::sleep(Duration::from_millis(500)).await;
        }
    })
    .await
    .expect("one end answers once the middle links them again");
    let other = ends
        .iter()
        .find(|end| **end != answering)
        .expect("the other end");

    let mut there = Window::open(&answering).await;
    ready(&mut there).await;
    let mut here = Window::open(other).await;
    ready(&mut here).await;
    there.say("안녕").await;
    there.reply(model::OTHER).await;
    here.until(
        "the reply on the PC linked only through the middle",
        |event| matches!(event, ToWindow::Reply { text, .. } if text == model::OTHER).then_some(()),
    )
    .await;
    let quote = QuoteForm::new(SpeakerForm::Dotori, model::OTHER, 0);
    here.send(&FromWindow::Say {
        text: String::from("그거 다시"),
        files: Vec::new(),
        quote: Some(quote.clone()),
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
