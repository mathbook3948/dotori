//! Telling the linked PCs which sites the browser here was on, so each of them sends a site to
//! the PC that is logged in to it.

use std::collections::HashSet;
use std::time::Duration;

use dotori_connectors::peer::hub::Heard;
use dotori_core::clock::now_ms;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::main_session::Linked;
use crate::pc_store::PcStore;
use crate::pc_store::Visited;

const KIND: &str = "site_browsers";
const SITES: &str = "sites";
const LOOK: Duration = Duration::from_secs(2);
const CLOCK_BACK_MS: i64 = 60_000;

fn message(sites: &[Visited]) -> Value {
    json!({ "kind": KIND, SITES: sites })
}

/// Tells the linked PCs each site the browser here was on since the last look, as the MCP server
/// writes them down, and every site to a PC reached again, also through another one.
pub(crate) async fn share(linked: Linked, store: PcStore) {
    let mut looked = now_ms();
    let mut told = here(&store, looked - CLOCK_BACK_MS).unwrap_or_default();
    let mut reached = HashSet::new();
    let mut every = time::interval(LOOK);
    loop {
        every.tick().await;
        let now: HashSet<String> = linked
            .hub
            .linked()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        for pc in now.difference(&reached) {
            tell_all(&linked, &store, pc);
        }
        reached = now;
        let at = now_ms();
        let Some(sites) = here(&store, looked.min(at) - CLOCK_BACK_MS) else {
            continue;
        };
        let news: Vec<Visited> = sites
            .iter()
            .filter(|visited| !told.contains(visited))
            .cloned()
            .collect();
        if !news.is_empty() {
            linked.hub.broadcast(&message(&news));
        }
        told = sites;
        looked = at;
    }
}

/// Tells a PC that just linked every site the browser here was on, and keeps those another PC
/// tells. Says whether `heard` was about that.
pub(crate) fn hear(linked: &Linked, store: &PcStore, heard: &Heard) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            tell_all(linked, store, &heard.public_key);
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

fn tell_all(linked: &Linked, store: &PcStore, pc: &str) {
    if let Some(sites) = here(store, i64::MIN) {
        linked.hub.send(pc, message(&sites));
    }
}

fn here(store: &PcStore, since_ms: i64) -> Option<Vec<Visited>> {
    store
        .sites_here(since_ms)
        .inspect_err(|error| {
            eprintln!("dotori: the sites the browser here was on could not be read: {error}");
        })
        .ok()
}

#[cfg(test)]
#[path = "site_browsers.test.rs"]
mod tests;
