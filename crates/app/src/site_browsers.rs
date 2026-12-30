//! Telling the linked PCs which sites the browser here was on, so each of them sends a site to
//! the PC that is logged in to it.

use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::main_session::Linked;
use crate::pc_store::PcStore;
use crate::pc_store::Visited;

const KIND: &str = "site_browsers";
const SITES: &str = "sites";
const LOOK: Duration = Duration::from_secs(2);

fn message(sites: &[Visited]) -> Value {
    json!({ "kind": KIND, SITES: sites })
}

/// Tells the linked PCs each site the browser here was on since the last look, as the MCP server
/// writes them down.
pub(crate) async fn share(linked: Linked, store: PcStore) {
    let mut told = here(&store).unwrap_or_default();
    let mut every = time::interval(LOOK);
    loop {
        every.tick().await;
        let Some(sites) = here(&store) else {
            continue;
        };
        let news: Vec<Visited> = sites
            .iter()
            .filter(|visited| !told.contains(visited))
            .cloned()
            .collect();
        if !news.is_empty() {
            linked.hub.broadcast(&message(&news));
            told = sites;
        }
    }
}

/// Tells a PC that just linked every site the browser here was on, and keeps those another PC
/// tells. Says whether `heard` was about that.
pub(crate) fn hear(linked: &Linked, store: &PcStore, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            if let Some(sites) = here(store) {
                linked.hub.send(&heard.public_key, message(&sites));
            }
            false
        }
        Some(KIND) => {
            let sites = heard.message.get(SITES).cloned().unwrap_or_default();
            let kept = serde_json::from_value::<Vec<Visited>>(sites)
                .map_err(|error| error.to_string())
                .and_then(|sites| store.keep_sites_of(&heard.public_key, &sites));
            if let Err(error) = kept {
                eprintln!("dotori: the sites another PC's browser was on were not kept: {error}");
            }
            true
        }
        _ => false,
    }
}

fn here(store: &PcStore) -> Option<Vec<Visited>> {
    store
        .sites_here()
        .inspect_err(|error| {
            eprintln!("dotori: the sites the browser here was on could not be read: {error}");
        })
        .ok()
}

#[cfg(test)]
#[path = "site_browsers.test.rs"]
mod tests;
