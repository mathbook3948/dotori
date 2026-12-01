//! Memory search in the daemon: the embedding follows the settings, and the search channel answers
//! the `search_memory` of the MCP server.

use std::sync::Arc;
use std::time::Duration;

use dotori_mcp::memory::Search;
use dotori_mcp::memory::SearchChannel;
use dotori_mcp::memory::Searcher;
use dotori_memory::Embedding;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use tokio::net::TcpListener;
use tokio::time;

use crate::door;
use crate::home::Home;
use crate::language;
use crate::live;
use crate::settings::Settings;
use crate::vault;
use crate::vault::Vault;

const FOLLOW_EVERY: Duration = Duration::from_secs(1);

/// Opens memory, follows the embedding the settings choose, and answers searches on a channel of
/// its own on 127.0.0.1, apart from the app channel. The MCP server is handed the channel. The
/// search index from before the graph and the notes are deleted. Memory that `follows` writes
/// nothing until this PC takes over the main session.
pub(crate) async fn start(
    home: &Home,
    vault: &Arc<Vault>,
    settings: &Settings,
    follows: bool,
) -> Result<(Arc<Memory>, SearchChannel), String> {
    delete_old_memory(home);
    language::choose(language::saved(&home.settings()));
    let memory = Memory::new(MemoryConfig {
        record: home.record(),
        graph: home.graph(),
        dictionaries: home.dictionaries(),
        embedding: search_embedding(settings, vault, home),
        follows,
        read_only: false,
    });
    tokio::spawn(follow_embedding(
        Arc::clone(&memory),
        home.clone(),
        Arc::clone(vault),
    ));
    let channel = answer(Arc::clone(&memory)).await?;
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

async fn answer(memory: Arc<Memory>) -> Result<SearchChannel, String> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| error.to_string())?;
    let channel = SearchChannel {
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
    tokio::spawn(dotori_mcp::memory::serve(
        listener,
        channel.token.clone(),
        search,
    ));
    Ok(channel)
}

fn search_embedding(settings: &Settings, vault: &Vault, home: &Home) -> Option<Embedding> {
    settings
        .search_embedding(vault::lookup(vault), language::current(), home.models())
        .map(Some)
        .unwrap_or_else(|error| {
            eprintln!("dotori: memory search matches words only: {error}");
            None
        })
}

async fn follow_embedding(memory: Arc<Memory>, home: Home, vault: Arc<Vault>) {
    let path = home.settings();
    let mut seen = None;
    loop {
        time::sleep(FOLLOW_EVERY).await;
        let now = {
            let path = path.clone();
            let vault = Arc::clone(&vault);
            tokio::task::spawn_blocking(move || live::looked(&path, &vault))
                .await
                .ok()
        };
        if now.is_none() || now == seen {
            continue;
        }
        seen = now;
        let (home, vault) = (home.clone(), Arc::clone(&vault));
        let embedding = tokio::task::spawn_blocking(move || {
            let settings = match Settings::load(&home.settings()) {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!(
                        "dotori: the changed settings do not read, so memory search keeps its embedding: {error}"
                    );
                    return None;
                }
            };
            language::choose(language::saved(&home.settings()));
            Some(search_embedding(&settings, &vault, &home))
        })
        .await
        .ok()
        .flatten();
        if let Some(embedding) = embedding {
            memory.use_embedding(embedding);
        }
    }
}

#[cfg(test)]
#[path = "memory_search.test.rs"]
mod tests;
