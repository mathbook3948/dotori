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

#[test]
fn the_search_index_and_the_notes_from_before_the_graph_are_deleted() {
    let folder = std::env::temp_dir().join(format!("dotori-old-index-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    let home = Home {
        root: folder.clone(),
    };
    for old in [
        "search.sqlite3",
        "search.sqlite3-wal",
        "notes.sqlite3",
        "notes.sqlite3-wal",
        "notes.sqlite3-shm",
    ] {
        std::fs::write(folder.join(old), "old").expect("written");
    }
    std::fs::write(home.graph(), "kept").expect("written");

    delete_old_memory(&home);
    delete_old_memory(&home);

    let mut left: Vec<String> = std::fs::read_dir(&folder)
        .expect("listed")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["graph.rhizodb"]);
    let _ = std::fs::remove_dir_all(folder);
}
