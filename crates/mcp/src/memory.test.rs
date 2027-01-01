use crate::worded::Worded as _;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_link::door;
use dotori_link::door::Name;
use tokio::net::TcpListener;

use super::*;

struct NoConnectors;

impl Connectors for NoConnectors {
    fn listed(&self) -> Vec<Listed> {
        Vec::new()
    }

    fn call(&self, _called: Called) -> ToolFuture<'static> {
        Box::pin(async { Err(String::from("no connectors")) })
    }
}
use crate::ToolFuture;
use crate::daemon_channel::Browser;
use crate::daemon_channel::Called;
use crate::daemon_channel::Connectors;
use crate::daemon_channel::Listed;
use crate::daemon_channel::Searcher;
use crate::daemon_channel::serve;

async fn channel(asked: Arc<Mutex<Vec<Search>>>) -> Door {
    let (door, doorway) = door::open(Name::DaemonChannel).expect("opened");
    let search: Searcher = Arc::new(move |search: Search| {
        asked.lock().expect("held").push(search.clone());
        Box::pin(async move {
            if search.query == "fail" {
                Err(String::from("the index could not catch up"))
            } else {
                Ok(format!("[record r0001] {} x{}", search.query, search.limit).into())
            }
        })
    });
    let browse: Browser = Arc::new(|_| Box::pin(async { Err(String::from("no browser")) }));
    tokio::spawn(serve(
        doorway.admit().expect("admitting"),
        search,
        browse,
        Arc::new(NoConnectors),
    ));
    door
}

#[tokio::test]
async fn search_memory_forwards_to_the_channel_and_shows_its_hits() {
    let asked = Arc::default();
    let tool = MemorySearch::new(channel(Arc::clone(&asked)).await);

    let found = tool
        .words(json!({ "query": "회의" }))
        .await
        .expect("searched");
    let limited = tool
        .words(json!({ "query": "meeting", "limit": 3 }))
        .await
        .expect("searched");

    assert_eq!(found, "[record r0001] 회의 x10");
    assert_eq!(limited, "[record r0001] meeting x3");
    assert_eq!(
        *asked.lock().expect("held"),
        vec![
            Search {
                query: String::from("회의"),
                limit: DEFAULT_LIMIT
            },
            Search {
                query: String::from("meeting"),
                limit: 3
            },
        ]
    );
}

#[tokio::test]
async fn a_failed_search_is_a_tool_error_with_the_daemons_reason() {
    let tool = MemorySearch::new(channel(Arc::default()).await);

    let failed = tool.words(json!({ "query": "fail" })).await;

    assert_eq!(failed, Err(String::from("the index could not catch up")));
}

#[tokio::test]
async fn search_memory_checks_its_arguments_before_asking() {
    let asked: Arc<Mutex<Vec<Search>>> = Arc::default();
    let tool = MemorySearch::new(channel(Arc::clone(&asked)).await);

    let no_query = tool.words(json!({ "limit": 3 })).await;
    let too_many = tool.words(json!({ "query": "회의", "limit": 51 })).await;

    assert_eq!(no_query, Err(String::from("`query` is required")));
    assert_eq!(too_many, Err(String::from("`limit` must be from 1 to 50")));
    assert!(asked.lock().expect("held").is_empty());
}

#[tokio::test]
async fn search_memory_says_when_dotori_cannot_be_reached() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let (door, _) = door::open(Name::DaemonChannel).expect("opened");
    let tool = MemorySearch::new(Door {
        port: listener.local_addr().expect("address").port(),
        ..door
    });
    drop(listener);

    let failed = tool
        .words(json!({ "query": "회의" }))
        .await
        .expect_err("no daemon");

    assert!(
        failed.starts_with("memory search cannot reach dotori"),
        "{failed}"
    );
}
