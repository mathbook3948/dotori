//! What the memory screen asks of the daemon: taking back tidying and erasing facts.

use std::sync::Arc;

use dotori_connectors::channel::app::Split;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::Toolbox;
use dotori_memory::Memory;
use serde_json::json;
use tokio::sync::mpsc;

use crate::confirm::Guarded;

/// Takes back what tidying did, as the memory screen asks.
pub(super) async fn take_back_splits(
    mut asked: mpsc::UnboundedReceiver<Split>,
    memory: Arc<Memory>,
) {
    while let Some(asked) = asked.recv().await {
        let memory = Arc::clone(&memory);
        let split = tokio::task::spawn_blocking(move || match asked {
            Split::Fact(id) => memory.split_fact(&id),
            Split::Alias(id) => memory.split_alias(&id),
            Split::Group { entity, group } => memory.leave_group(&entity, &group),
            Split::GroupName(id) => memory.split_group_name(&id),
        })
        .await;
        if let Err(error) = split
            .map_err(|error| error.to_string())
            .and_then(|split| split)
        {
            eprintln!("dotori: the memory screen could not take back what tidying did: {error}");
        }
    }
}

/// Erases the facts the memory screen offers, through the guarded forget tool.
pub(super) async fn erase_offered(
    mut asked: mpsc::UnboundedReceiver<String>,
    guarded: Arc<Guarded>,
    memory: Arc<Memory>,
) {
    while let Some(id) = asked.recv().await {
        let wanted = id.clone();
        let lookup = Arc::clone(&memory);
        let found =
            tokio::task::spawn_blocking(move || lookup.facts(std::slice::from_ref(&wanted))).await;
        let there = match found
            .map_err(|error| error.to_string())
            .and_then(|read| read)
        {
            Ok(facts) => !facts.is_empty(),
            Err(error) => {
                eprintln!("dotori: the memory screen cannot read {id}: {error}");
                continue;
            }
        };
        if !there {
            eprintln!("dotori: the memory screen asked to erase a fact that is not there");
            continue;
        }
        let input = json!({ "facts": [id] }).to_string();
        let call = ToolCall {
            id: ToolCallId::new(format!("memory-screen-{id}")),
            name: String::from(crate::forget::FORGET),
            input,
        };
        if let Err(error) = Arc::clone(&guarded).run(call).await {
            eprintln!(
                "dotori: a fact the memory screen offered was not erased: {}",
                error.detail
            );
        }
    }
}
