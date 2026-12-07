//! Memory search in the daemon: the embedding follows the settings, and the daemon's channel
//! answers the `search_memory` of the MCP server, and its sub-sessions' browser calls.

use std::sync::Arc;

use dotori_mcp::daemon_channel::Browser;
use dotori_mcp::daemon_channel::DaemonChannel;
use dotori_mcp::daemon_channel::Search;
use dotori_mcp::daemon_channel::Searcher;
use dotori_memory::Embedding;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use tokio::net::TcpListener;

use crate::door;
use crate::home::Home;
use crate::language;
use crate::settings::Settings;
use crate::vault;
use crate::vault::Vault;

/// Opens memory with the embedding the settings choose, and answers searches, and the browser
/// calls `browse` runs, on a channel of its own on 127.0.0.1, apart from the app channel. The MCP
/// server is handed the channel. The
/// search index from before the graph and the notes are deleted. Memory that `follows` writes
/// nothing until this PC takes over the main session.
pub(crate) async fn start(
    home: &Home,
    vault: &Arc<Vault>,
    settings: &Settings,
    follows: bool,
    browse: Browser,
) -> Result<(Arc<Memory>, DaemonChannel), String> {
    delete_old_memory(home);
    let memory = Memory::new(MemoryConfig {
        record: home.record(),
        graph: home.graph(),
        dictionaries: home.dictionaries(),
        embedding: search_embedding(settings, vault, home),
        follows,
        read_only: false,
    });
    let channel = answer(Arc::clone(&memory), browse).await?;
    Ok((memory, channel))
}

fn delete_old_memory(home: &Home) {
    for old in home.old_memory() {
        if let Err(error) = std::fs::remove_file(&old)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("dotori: {}: {error}", old.display());
        }
    }
}

async fn answer(memory: Arc<Memory>, browse: Browser) -> Result<DaemonChannel, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| error.to_string())?;
    let channel = DaemonChannel {
        port: listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port(),
        token: door::token()?,
    };
    let search: Searcher = Arc::new(move |search: Search| {
        let memory = Arc::clone(&memory);
        Box::pin(async move { memory.search(search.query, search.limit).await })
    });
    tokio::spawn(dotori_mcp::daemon_channel::serve(
        listener,
        channel.token.clone(),
        search,
        browse,
    ));
    Ok(channel)
}

/// The embedding the settings choose for memory search, if they choose one that works.
pub(crate) fn search_embedding(
    settings: &Settings,
    vault: &Vault,
    home: &Home,
) -> Option<Embedding> {
    settings
        .search_embedding(vault::lookup(vault), language::current(), home.models())
        .map(Some)
        .unwrap_or_else(|error| {
            eprintln!("dotori: memory search matches words only: {error}");
            None
        })
}

#[cfg(test)]
#[path = "memory_search.test.rs"]
mod tests;
