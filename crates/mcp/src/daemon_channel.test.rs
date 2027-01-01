use crate::worded::Worded as _;
use std::sync::Mutex;

use serde_json::json;
use tokio::io::AsyncReadExt;

use dotori_core::tool::ToolName;
use dotori_link::door::Name;

use super::*;

#[derive(Default)]
struct Asked {
    searches: Mutex<Vec<Search>>,
    browses: Mutex<Vec<Browse>>,
}

struct OneConnector;

impl Connectors for OneConnector {
    fn listed(&self) -> Vec<Listed> {
        vec![Listed {
            name: String::from("notes__add"),
            description: String::from("Adds a note."),
            input_schema: json!({ "type": "object" }),
        }]
    }

    fn call(&self, called: Called) -> ToolFuture<'static> {
        Box::pin(async move { Ok(format!("{} got {}", called.name, called.arguments).into()) })
    }
}

async fn channel(asked: Arc<Asked>) -> Door {
    let (door, doorway) = dotori_link::door::open(Name::DaemonChannel).expect("opened");
    let searched = Arc::clone(&asked);
    let search: Searcher = Arc::new(move |search: Search| {
        searched.searches.lock().expect("held").push(search.clone());
        Box::pin(
            async move { Ok(format!("[record r0001] {} x{}", search.query, search.limit).into()) },
        )
    });
    let browse: Browser = Arc::new(move |browse: Browse| {
        asked.browses.lock().expect("held").push(browse.clone());
        Box::pin(async move { Ok(format!("ran {} on the browser's PC", browse.name).into()) })
    });
    tokio::spawn(serve(
        doorway.admit().expect("admitting"),
        search,
        browse,
        Arc::new(OneConnector),
    ));
    door
}

async fn raw(door: &Door, line: &str) -> String {
    let mut stream = door.dial().await.expect("dialed");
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
        Box::pin(async { Ok(Given::from("read here")) })
    }
}

#[tokio::test]
async fn the_channel_answers_only_a_dialer_that_proves_the_secret() {
    let asked = Arc::new(Asked::default());
    let door = channel(Arc::clone(&asked)).await;
    let search = r#"{"search": {"query": "회의", "limit": 10}}"#;
    let guess = Door {
        secret: dotori_secret::Secret::from("wrong-secret"),
        ..door.clone()
    };

    let wrong = guess.dial().await;
    let right = raw(&door, search).await;

    assert!(wrong.is_err());
    assert_eq!(
        right,
        "{\"Ok\":{\"text\":\"[record r0001] 회의 x10\",\"pictures\":[]}}\n"
    );
    assert_eq!(asked.searches.lock().expect("held").len(), 1);
}

#[tokio::test]
async fn the_channel_takes_nothing_but_an_ask() {
    let asked = Arc::new(Asked::default());
    let door = channel(Arc::clone(&asked)).await;

    let other = raw(&door, r#"{"forget": {"id": "r0001"}}"#).await;
    let more = raw(
        &door,
        r#"{"search": {"query": "회의", "limit": 10, "erase": true}}"#,
    )
    .await;
    let not_json = raw(&door, "hello").await;
    let too_many = raw(&door, r#"{"search": {"query": "회의", "limit": 51}}"#).await;

    assert_eq!(other, "");
    assert_eq!(more, "");
    assert_eq!(not_json, "");
    assert_eq!(too_many, "{\"Err\":\"`limit` must be from 1 to 50\"}\n");
    assert!(asked.searches.lock().expect("held").is_empty());
}

#[tokio::test]
async fn a_browser_tools_calls_go_through_the_daemon_with_their_tab() {
    let asked = Arc::new(Asked::default());
    let tool = ThroughDaemon {
        tool: Arc::new(Local),
        channel: channel(Arc::clone(&asked)).await,
        only_in_runs: false,
    };

    let main = tool.call(json!({ "url": "a" })).await;
    let run = tool
        .call_in(Tab::Run(String::from("run")), json!({ "url": "b" }))
        .await;

    let ran = Ok(Given::from("ran read_page on the browser's PC"));
    assert_eq!([main, run], [ran.clone(), ran]);
    let browse = |tab: Tab, url: &str| Browse {
        name: String::from("read_page"),
        arguments: json!({ "url": url }),
        tab,
    };
    assert_eq!(
        *asked.browses.lock().expect("held"),
        [
            browse(Tab::Main, "a"),
            browse(Tab::Run(String::from("run")), "b"),
        ]
    );
}

#[tokio::test]
async fn a_browser_call_its_caller_gave_up_on_is_dropped() {
    struct Dropped(Option<tokio::sync::oneshot::Sender<()>>);
    impl Drop for Dropped {
        fn drop(&mut self) {
            let _ = self.0.take().expect("once").send(());
        }
    }
    let (tx, dropped) = tokio::sync::oneshot::channel();
    let (began, begun) = tokio::sync::oneshot::channel();
    let held = Mutex::new(Some((Dropped(Some(tx)), began)));
    let (door, doorway) = dotori_link::door::open(Name::DaemonChannel).expect("opened");
    let search: Searcher = Arc::new(|_| Box::pin(async { Ok(Given::default()) }));
    let browse: Browser = Arc::new(move |_| {
        let (guard, began) = held.lock().expect("held").take().expect("one call");
        Box::pin(async move {
            let _guard = guard;
            let _ = began.send(());
            std::future::pending().await
        })
    });
    tokio::spawn(serve(
        doorway.admit().expect("admitting"),
        search,
        browse,
        Arc::new(OneConnector),
    ));
    let tool = ThroughDaemon {
        tool: Arc::new(Local),
        channel: door,
        only_in_runs: false,
    };
    let call = tokio::spawn(async move { tool.words(json!({})).await });
    begun.await.expect("began");

    call.abort();

    time::timeout(Duration::from_secs(10), dropped)
        .await
        .expect("dropped in time")
        .expect("dropped");
}

#[tokio::test]
async fn a_connector_on_another_pc_is_listed_and_called_through_the_daemon() {
    let door = channel(Arc::default()).await;

    let listed = ask(&door, "listing the connectors", Ask::Connectors)
        .await
        .expect("listed");
    let mut listed: Vec<Listed> = serde_json::from_str(&listed.text).expect("a list");
    let tool = OnAnotherPc::new(listed.remove(0), door).expect("a tool");

    assert_eq!(tool.name().to_string(), "notes__add");
    assert!(tool.only_in_runs());
    assert_eq!(
        tool.words(json!({ "text": "milk" })).await,
        Ok(String::from(r#"notes__add got {"text":"milk"}"#))
    );
}
