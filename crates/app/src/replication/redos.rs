use std::sync::Arc;

use dotori_connectors::peer::hub::Heard;
use dotori_memory::Redo;
use serde_json::json;

use super::REDO;
use super::REDO_COUNT;
use super::REDONE;
use super::Replication;

impl Replication {
    pub(super) async fn pass_redo(&self, source: &str) {
        let memory = Arc::clone(&self.memory);
        match tokio::task::spawn_blocking(move || memory.redo_owed(REDO_COUNT)).await {
            Ok(Ok(owed)) if !owed.is_empty() => {
                self.linked
                    .hub
                    .send(source, json!({ "kind": REDO, "writes": owed }));
            }
            Ok(Err(error)) => {
                eprintln!("dotori: what the memory graph lost here waits: {error}");
            }
            _ => {}
        }
    }

    pub(super) async fn take_redo(self: Arc<Self>, heard: Heard) {
        let Some(writes) = heard
            .message
            .get("writes")
            .cloned()
            .and_then(|writes| serde_json::from_value::<Vec<Redo>>(writes).ok())
        else {
            return;
        };
        let memory = Arc::clone(&self.memory);
        match tokio::task::spawn_blocking(move || memory.take_redo(writes)).await {
            Ok(Ok(ids)) => {
                self.linked
                    .hub
                    .send(&heard.public_key, json!({ "kind": REDONE, "ids": ids }));
            }
            Ok(Err(error)) => eprintln!(
                "dotori: what the memory graph of {} lost was not kept: {error}",
                heard.device
            ),
            Err(_) => {}
        }
    }

    pub(super) async fn redone(self: Arc<Self>, heard: Heard) {
        let Some(ids) = heard
            .message
            .get("ids")
            .cloned()
            .and_then(|ids| serde_json::from_value::<Vec<String>>(ids).ok())
        else {
            return;
        };
        let memory = Arc::clone(&self.memory);
        if let Ok(Err(error)) = tokio::task::spawn_blocking(move || memory.drop_redo(&ids)).await {
            eprintln!("dotori: the memory graph still owes what another PC took: {error}");
        }
    }
}
