use std::sync::Mutex;

use super::*;

const TOKEN: &str = "right-token";

async fn channel(asked: Arc<Mutex<Vec<Search>>>) -> SearchChannel {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let port = listener.local_addr().expect("address").port();
    let search: Searcher = Arc::new(move |search: Search| {
        asked.lock().expect("held").push(search.clone());
        Box::pin(async move {
            if search.query == "fail" {
                Err(String::from("the index could not catch up"))
            } else {
                Ok(format!("[record r0001] {} x{}", search.query, search.limit))
            }
        })
    });
    tokio::spawn(serve(listener, String::from(TOKEN), search));
    SearchChannel {
        port,
        token: String::from(TOKEN),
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

#[tokio::test]
async fn search_memory_forwards_to_the_channel_and_shows_its_hits() {
    let asked = Arc::default();
    let tool = MemorySearch::new(channel(Arc::clone(&asked)).await);

    let found = tool
        .call(json!({ "query": "회의" }))
        .await
        .expect("searched");
    let limited = tool
        .call(json!({ "query": "meeting", "limit": 3 }))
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

    let failed = tool.call(json!({ "query": "fail" })).await;

    assert_eq!(failed, Err(String::from("the index could not catch up")));
}

#[tokio::test]
async fn search_memory_checks_its_arguments_before_asking() {
    let asked: Arc<Mutex<Vec<Search>>> = Arc::default();
    let tool = MemorySearch::new(channel(Arc::clone(&asked)).await);

    let no_query = tool.call(json!({ "limit": 3 })).await;
    let too_many = tool.call(json!({ "query": "회의", "limit": 51 })).await;

    assert_eq!(no_query, Err(String::from("`query` is required")));
    assert_eq!(too_many, Err(String::from("`limit` must be from 1 to 50")));
    assert!(asked.lock().expect("held").is_empty());
}

#[tokio::test]
async fn search_memory_says_when_dotori_cannot_be_reached() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
    let port = listener.local_addr().expect("address").port();
    drop(listener);
    let tool = MemorySearch::new(SearchChannel {
        port,
        token: String::from(TOKEN),
    });

    let failed = tool
        .call(json!({ "query": "회의" }))
        .await
        .expect_err("no daemon");

    assert!(
        failed.starts_with("memory search cannot reach dotori"),
        "{failed}"
    );
}

#[tokio::test]
async fn the_channel_answers_only_the_right_token() {
    let asked: Arc<Mutex<Vec<Search>>> = Arc::default();
    let port = channel(Arc::clone(&asked)).await.port;

    let wrong = raw(
        port,
        r#"{"token": "wrong-token", "query": "회의", "limit": 10}"#,
    )
    .await;
    let none = raw(port, r#"{"query": "회의", "limit": 10}"#).await;
    let right = raw(
        port,
        &format!(r#"{{"token": "{TOKEN}", "query": "회의", "limit": 10}}"#),
    )
    .await;

    assert_eq!(wrong, "");
    assert_eq!(none, "");
    assert_eq!(right, "{\"Ok\":\"[record r0001] 회의 x10\"}\n");
    assert_eq!(asked.lock().expect("held").len(), 1);
}

#[tokio::test]
async fn the_channel_takes_nothing_but_a_search() {
    let asked: Arc<Mutex<Vec<Search>>> = Arc::default();
    let port = channel(Arc::clone(&asked)).await.port;

    let other = raw(
        port,
        &format!(r#"{{"token": "{TOKEN}", "method": "forget", "id": "r0001"}}"#),
    )
    .await;
    let more = raw(
        port,
        &format!(r#"{{"token": "{TOKEN}", "query": "회의", "limit": 10, "erase": true}}"#),
    )
    .await;
    let not_json = raw(port, TOKEN).await;
    let too_many = raw(
        port,
        &format!(r#"{{"token": "{TOKEN}", "query": "회의", "limit": 51}}"#),
    )
    .await;

    assert_eq!(other, "");
    assert_eq!(more, "");
    assert_eq!(not_json, "");
    assert_eq!(too_many, "{\"Err\":\"`limit` must be from 1 to 50\"}\n");
    assert!(asked.lock().expect("held").is_empty());
}
