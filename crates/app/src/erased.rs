//! What an erased fact takes with it. Erasing a fact takes it out of the memory graph, and here
//! also off the messages it was attached to and out of the summaries that may tell it, on every
//! PC of the owner's.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use dotori_connectors::peer::copies::Copies;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::lock::locked;
use dotori_core::runtime::Forgets;
use dotori_memory::Memory;
use tokio::sync::mpsc;

use crate::recall::Recall;

/// Where the text of an erased fact may still be.
pub(crate) struct Holders {
    pub(crate) recall: Arc<Recall>,
    pub(crate) store: SqliteStore,
    pub(crate) copies: Arc<OnceLock<Arc<Copies>>>,
    /// The agent running the main session here, if any.
    pub(crate) agent: Arc<Mutex<Option<Forgets>>>,
}

/// Takes every fact `memory` erases from now on out of `holders`.
pub(crate) fn follow(memory: &Memory, holders: Holders) {
    let (erased, mut told) = mpsc::unbounded_channel::<Vec<String>>();
    let recall = Arc::clone(&holders.recall);
    memory.on_erased(move |facts| {
        recall.let_go(facts);
        let _ = erased.send(facts.to_vec());
    });
    tokio::spawn(async move {
        while let Some(facts) = told.recv().await {
            holders.drop_summaries(facts).await;
        }
    });
}

impl Holders {
    async fn drop_summaries(&self, facts: Vec<String>) {
        let told = match self.store.forget_told(facts).await {
            Ok(told) => told,
            Err(error) => {
                eprintln!("dotori: a summary may still tell an erased fact: {error}");
                return;
            }
        };
        let running = locked(&self.agent).clone();
        if let Some(agent) = running.filter(|_| !told.messages.is_empty()) {
            agent.attachment_erased(told.messages).await;
        }
        if let Some(copies) = self.copies.get().filter(|_| !told.list.is_empty()) {
            copies.forget(&told.list);
        }
    }
}

#[cfg(test)]
#[path = "erased.test.rs"]
mod tests;
