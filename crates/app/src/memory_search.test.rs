use dotori_mcp::Tool;
use dotori_mcp::memory::DEFAULT_LIMIT;
use dotori_mcp::memory::MemorySearch;
use dotori_memory::HITS;
use dotori_secret::Secret;
use serde_json::json;

use super::*;

#[tokio::test]
async fn search_memory_in_the_mcp_server_finds_through_the_daemons_memory() {
    let folder = std::env::temp_dir().join(format!("dotori-memory-search-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let memory = Memory::new(MemoryConfig {
        record: folder.join("record"),
        graph: folder.join("graph.rhizodb"),
        dictionaries: folder.join("dictionaries"),
        embedding: None,
        follows: false,
        read_only: false,
    });
    let direct = memory
        .search(String::from("회의"), DEFAULT_LIMIT)
        .await
        .expect("searched");
    let browse: Browser = Arc::new(|_| Box::pin(async { Err(String::from("no browser")) }));
    let channel = answer(memory, browse).await.expect("listening");
    let tool = MemorySearch::new(channel.clone());

    let forwarded = tool
        .call(json!({ "query": "회의" }))
        .await
        .expect("searched");
    let refused = MemorySearch::new(DaemonChannel {
        token: Secret::from("not the token"),
        ..channel
    })
    .call(json!({ "query": "회의" }))
    .await;

    assert_eq!(forwarded, direct);
    assert_eq!(forwarded, "Nothing is recorded yet.");
    assert!(
        refused
            .as_ref()
            .is_err_and(|error| error.starts_with("memory search cannot reach dotori")),
        "{refused:?}"
    );
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_search_evaluation_scores_as_many_hits_as_search_memory_shows() {
    assert_eq!(HITS, DEFAULT_LIMIT as usize);
}
