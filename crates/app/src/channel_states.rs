//! How each chat channel is connected, as the daemon that runs them last saw it, so the settings
//! window can show it.

use std::collections::BTreeMap;

use dotori_connectors::channel::link::Link;
use dotori_core::id::ChannelId;
use tokio::sync::watch;

use crate::pc_store::PcStore;

/// Keeps each channel's link in `store` now and whenever it changes.
pub(crate) fn follow(store: &PcStore, links: Vec<(ChannelId, watch::Receiver<Link>)>) {
    for (kind, mut link) in links {
        let store = store.clone();
        tokio::spawn(async move {
            loop {
                let now = *link.borrow_and_update();
                let (store, kind) = (store.clone(), kind.clone());
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(error) = store.keep_channel_state(kind.as_str(), now) {
                        eprintln!(
                            "dotori: how {} is connected was not kept: {error}",
                            kind.as_str()
                        );
                    }
                })
                .await;
                if link.changed().await.is_err() {
                    return;
                }
            }
        });
    }
}

/// How each channel is connected, by its kind.
pub(crate) fn read(store: &PcStore) -> BTreeMap<String, Link> {
    store.channel_states().unwrap_or_else(|error| {
        eprintln!("dotori: how the chat channels are connected cannot be read: {error}");
        BTreeMap::new()
    })
}

#[cfg(test)]
#[path = "channel_states.test.rs"]
mod tests;
