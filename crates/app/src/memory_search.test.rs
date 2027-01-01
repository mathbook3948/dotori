use dotori_mcp::Tool;
use dotori_mcp::ToolFuture;
use dotori_mcp::daemon_channel::Called;
use dotori_mcp::daemon_channel::Listed;
use dotori_mcp::memory::DEFAULT_LIMIT;
use dotori_mcp::memory::MemorySearch;
use dotori_memory::HITS;
use dotori_secret::Secret;
use serde_json::json;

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

#[tokio::test]
async fn search_memory_in_the_mcp_server_finds_through_the_daemons_memory() {
    let folder = dotori_testing::place("memory-search");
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
    let channel = answer(memory, browse, Arc::new(NoConnectors))
        .await
        .expect("listening");
    let tool = MemorySearch::new(channel.clone());

    let forwarded = tool
        .call(json!({ "query": "회의" }))
        .await
        .expect("searched");
    let refused = MemorySearch::new(Door {
        secret: Secret::from("not the token"),
        ..channel
    })
    .call(json!({ "query": "회의" }))
    .await;

    assert_eq!(forwarded.text, direct);
    assert_eq!(forwarded.text, "Nothing is recorded yet.");
    assert!(
        refused
            .as_ref()
            .is_err_and(|error| error.starts_with("memory search cannot reach dotori")),
        "{refused:?}"
    );
}

#[test]
fn the_search_evaluation_scores_as_many_hits_as_search_memory_shows() {
    assert_eq!(HITS, DEFAULT_LIMIT as usize);
}
