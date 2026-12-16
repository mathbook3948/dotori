use std::sync::Mutex;

use serde_json::json;
use tokio::io::AsyncReadExt;

use dotori_core::tool::ToolName;

use super::*;

const TOKEN: &str = "right-token";

#[derive(Default)]
struct Asked {
    searches: Mutex<Vec<Search>>,
    browses: Mutex<Vec<Browse>>,
}

async fn channel(asked: Arc<Asked>) -> DaemonChannel {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let port = listener.local_addr().expect("address").port();
    let searched = Arc::clone(&asked);
    let search: Searcher = Arc::new(move |search: Search| {
        searched.searches.lock().expect("held").push(search.clone());
        Box::pin(async move { Ok(format!("[record r0001] {} x{}", search.query, search.limit)) })
    });
    let browse: Browser = Arc::new(move |browse: Browse| {
        asked.browses.lock().expect("held").push(browse.clone());
        Box::pin(async move { Ok(format!("ran {} on the browser's PC", browse.name)) })
    });
    tokio::spawn(serve(
        listener,
        Secret::new(String::from(TOKEN)),
        search,
        browse,
    ));
    DaemonChannel {
        port,
        token: Secret::new(String::from(TOKEN)),
    }
}

async fn raw(port: u16, line: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connected");
    stream
        .write_all(format!("{line}\n").as_bytes())
        .await
        .expect("sent");
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.expect("read");
    reply
}

struct Local;

impl Tool for Local {
    fn name(&self) -> ToolName {
        ToolName::own("read_page")
    }

    fn description(&self) -> &str {
        "Reads the page."
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn call(&self, _arguments: Value) -> ToolFuture<'_> {
        Box::pin(async { Ok(String::from("read here")) })
    }
}

#[tokio::test]
async fn the_channel_answers_only_the_right_token() {
    let asked = Arc::new(Asked::default());
    let port = channel(Arc::clone(&asked)).await.port;
    let search = r#""ask": {"search": {"query": "회의", "limit": 10}}"#;

    let wrong = raw(port, &format!(r#"{{"token": "wrong-token", {search}}}"#)).await;
    let none = raw(port, &format!("{{{search}}}")).await;
    let right = raw(port, &format!(r#"{{"token": "{TOKEN}", {search}}}"#)).await;

    assert_eq!(wrong, "");
    assert_eq!(none, "");
    assert_eq!(right, "{\"Ok\":\"[record r0001] 회의 x10\"}\n");
    assert_eq!(asked.searches.lock().expect("held").len(), 1);
}

#[tokio::test]
async fn the_channel_takes_nothing_but_an_ask() {
    let asked = Arc::new(Asked::default());
    let port = channel(Arc::clone(&asked)).await.port;

    let other = raw(
        port,
        &format!(r#"{{"token": "{TOKEN}", "ask": {{"forget": {{"id": "r0001"}}}}}}"#),
    )
    .await;
    let more = raw(
        port,
        &format!(
            r#"{{"token": "{TOKEN}", "ask": {{"search": {{"query": "회의", "limit": 10, "erase": true}}}}}}"#
        ),
    )
    .await;
    let not_json = raw(port, TOKEN).await;
    let too_many = raw(
        port,
        &format!(
            r#"{{"token": "{TOKEN}", "ask": {{"search": {{"query": "회의", "limit": 51}}}}}}"#
        ),
    )
    .await;

    assert_eq!(other, "");
    assert_eq!(more, "");
    assert_eq!(not_json, "");
    assert_eq!(too_many, "{\"Err\":\"`limit` must be from 1 to 50\"}\n");
    assert!(asked.searches.lock().expect("held").is_empty());
}

#[tokio::test]
async fn a_browser_tool_runs_here_while_this_pc_holds_the_browser_and_else_through_the_daemon() {
    let asked = Arc::new(Asked::default());
    let holds = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let tool = ThroughDaemon {
        tool: Arc::new(Local),
        channel: channel(Arc::clone(&asked)).await,
        here: {
            let holds = Arc::clone(&holds);
            Arc::new(move || holds.load(std::sync::atomic::Ordering::SeqCst))
        },
    };

    let here = tool.call(json!({ "url": "a" })).await;
    holds.store(false, std::sync::atomic::Ordering::SeqCst);
    let there = tool
        .call_in(Tab::Run(String::from("run")), json!({ "url": "b" }))
        .await;

    assert_eq!(here, Ok(String::from("read here")));
    assert_eq!(there, Ok(String::from("ran read_page on the browser's PC")));
    assert_eq!(
        *asked.browses.lock().expect("held"),
        [Browse {
            name: String::from("read_page"),
            arguments: json!({ "url": "b" }),
            tab: Tab::Run(String::from("run")),
        }]
    );
}
