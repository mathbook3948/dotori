//! How each relayed MCP server is doing, as the processes that relay them last saw it. The MCP
//! server keeps the servers every session shares and the daemon those that ask the owner, each
//! under its own name in this PC's store, and the settings window reads both.

use std::collections::BTreeMap;

use dotori_mcp::relay::State;
use dotori_mcp::relay::States;

use crate::pc_store::PcStore;
use crate::pc_store::Relayer;

/// Keeps `states` as those `relayer` relays, replacing what it kept before.
pub(crate) fn write(store: &PcStore, relayer: Relayer, states: &[(String, State)]) {
    if let Err(error) = store.keep_connector_states(relayer, states) {
        eprintln!("dotori: how the MCP servers are doing was not kept: {error}");
    }
}

/// Keeps `states` again whenever they change, so a login a server turns away during a tool call
/// shows in the settings window without waiting for the next connect.
pub(crate) fn follow(
    store: PcStore,
    relayer: Relayer,
    states: States,
) -> tokio::task::JoinHandle<()> {
    let mut changes = states.subscribe();
    tokio::spawn(async move {
        while changes.changed().await.is_ok() {
            let store = store.clone();
            let now = states.get();
            let _ = tokio::task::spawn_blocking(move || write(&store, relayer, &now)).await;
        }
    })
}

/// Every server's state the relaying processes kept, by the server's name.
pub(crate) fn read(store: &PcStore) -> BTreeMap<String, State> {
    store.connector_states().unwrap_or_else(|error| {
        eprintln!("dotori: how the MCP servers are doing cannot be read: {error}");
        BTreeMap::new()
    })
}

/// The most urgent state among a connector's servers: login needed before failure before connected.
pub(crate) fn worst<'a>(states: impl Iterator<Item = &'a State>) -> Option<&'a State> {
    states.max_by_key(|state| match state {
        State::NeedsLogin => 2,
        State::Failed(_) => 1,
        State::Connected { .. } => 0,
    })
}

#[cfg(test)]
#[path = "connector_states.test.rs"]
mod tests;
