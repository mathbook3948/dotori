//! Copies search vectors from the PC that makes them to the others, so the embedding is
//! paid once. Each PC asks the maker for the vectors made since the last ones it got, by the
//! order the maker made them in, and keeps them until their records reach its own graph.

use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::peer::base64url;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::unbase64url;
use dotori_memory::Memory;
use dotori_memory::SharedVector;
use dotori_memory::from_bytes;
use dotori_memory::to_bytes;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::main_session::Linked;

pub(crate) const VECTORS_JOB: &str = "vectors";
const ASK_EVERY: Duration = Duration::from_secs(30);
const ANSWER_WAIT: Duration = Duration::from_secs(60);

/// One vector as it travels: the record it is for, the model that made it, and its bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sent {
    pub(crate) record: String,
    pub(crate) model: String,
    pub(crate) vector: String,
}

impl Sent {
    fn of(shared: SharedVector) -> Self {
        Self {
            record: shared.record,
            model: shared.model,
            vector: base64url(&to_bytes(&shared.vector)),
        }
    }

    fn shared(&self) -> Result<SharedVector, String> {
        let bytes = unbase64url(&self.vector)
            .filter(|bytes| !bytes.is_empty() && bytes.len() % 4 == 0)
            .ok_or_else(|| format!("a vector for {} does not read", self.record))?;
        Ok(SharedVector {
            record: self.record.clone(),
            model: self.model.clone(),
            vector: from_bytes(&bytes),
        })
    }
}

/// The vectors made here after the `after`th one in the graph named `asked`, the place of the
/// last one given, and this graph's name. A graph made again since starts from the first.
pub(crate) fn made_after(
    memory: &Memory,
    asked: &str,
    after: i64,
) -> Result<(Vec<Sent>, i64, String), String> {
    let (shared, last, name) = memory.vectors_made_after(asked, after)?;
    Ok((shared.into_iter().map(Sent::of).collect(), last, name))
}

/// Keeps vectors from the PC `from` until their records are in the graph here, and how far this
/// PC got with that PC's graph `name`.
pub(crate) fn keep(
    memory: &Memory,
    from: &str,
    sent: &[Sent],
    name: &str,
    upto: i64,
) -> Result<(), String> {
    let shared = sent
        .iter()
        .map(Sent::shared)
        .collect::<Result<Vec<_>, _>>()?;
    memory.keep_copied_vectors(from, &shared, name, upto)
}

/// How far this PC got with the vectors of the PC `from`, and the name of that PC's graph then.
pub(crate) fn mark(memory: &Memory, from: &str) -> (i64, String) {
    memory.copied_upto(from).unwrap_or_else(|error| {
        eprintln!("dotori: how far vectors were copied does not read: {error}");
        (0, String::new())
    })
}

/// Asks the PC that makes vectors for the ones it made since the last this PC got, one question
/// at a time.
#[derive(Debug)]
pub(crate) struct VectorCopies {
    linked: Linked,
    memory: Arc<Memory>,
    asked: Mutex<Option<Instant>>,
}

impl VectorCopies {
    pub(crate) fn new(linked: Linked, memory: Arc<Memory>) -> Arc<Self> {
        Arc::new(Self {
            linked,
            memory,
            asked: Mutex::new(None),
        })
    }

    async fn ask(self: &Arc<Self>) {
        let Some(maker) = self
            .linked
            .keeper
            .watch(VECTORS_JOB)
            .and_then(|holder| holder.borrow().clone())
            .filter(|maker| *maker != self.linked.own)
        else {
            return;
        };
        {
            let mut asked = self.asked.lock().expect("unpoisoned");
            if asked.is_some_and(|at| at.elapsed() < ANSWER_WAIT) {
                return;
            }
            *asked = Some(Instant::now());
        }
        let copies = Arc::clone(self);
        let from = maker.clone();
        let Ok((upto, name)) =
            tokio::task::spawn_blocking(move || mark(&copies.memory, &from)).await
        else {
            return;
        };
        self.linked.hub.send(
            &maker,
            json!({ "kind": "vectors_since", "upto": upto, "index": name }),
        );
    }

    /// Asks again every so often, in case the maker made more.
    pub(crate) async fn keep_asking(self: Arc<Self>) {
        let mut every = time::interval(ASK_EVERY);
        loop {
            every.tick().await;
            self.ask().await;
        }
    }

    /// Takes a message about vectors from another PC. Says whether it was one. The work with
    /// the graph happens apart, so other messages do not wait for it.
    pub(crate) fn hear(self: &Arc<Self>, heard: &Heard) -> bool {
        let kind = heard.message.get("kind").and_then(Value::as_str);
        if !matches!(kind, Some("vectors_since" | "vectors")) {
            return false;
        }
        let copies = Arc::clone(self);
        let heard = heard.clone();
        tokio::spawn(async move { copies.answer(heard).await });
        true
    }

    async fn answer(self: Arc<Self>, heard: Heard) {
        match heard.message.get("kind").and_then(Value::as_str) {
            Some("vectors_since") => {
                if !self.linked.keeper.holds(VECTORS_JOB) {
                    return;
                }
                let after = heard
                    .message
                    .get("upto")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let asked = heard
                    .message
                    .get("index")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let memory = Arc::clone(&self.memory);
                let made =
                    tokio::task::spawn_blocking(move || made_after(&memory, &asked, after)).await;
                match made {
                    Ok(Ok((sent, upto, name))) => {
                        self.linked.hub.send(
                            &heard.key,
                            json!({ "kind": "vectors", "rows": sent, "upto": upto, "index": name }),
                        );
                    }
                    Ok(Err(error)) => {
                        eprintln!("dotori: vectors could not be read to share: {error}")
                    }
                    Err(_) => {}
                }
            }
            Some("vectors") => {
                *self.asked.lock().expect("unpoisoned") = None;
                let sent: Option<Vec<Sent>> = heard
                    .message
                    .get("rows")
                    .and_then(|rows| serde_json::from_value(rows.clone()).ok());
                let upto = heard.message.get("upto").and_then(Value::as_i64);
                let name = heard
                    .message
                    .get("index")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let (Some(sent), Some(upto)) = (sent, upto) else {
                    eprintln!("dotori: vectors from {} do not read", heard.device);
                    return;
                };
                let more = !sent.is_empty();
                let memory = Arc::clone(&self.memory);
                let from = heard.key.clone();
                let kept =
                    tokio::task::spawn_blocking(move || keep(&memory, &from, &sent, &name, upto))
                        .await;
                match kept {
                    Ok(Ok(())) if more => self.ask().await,
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        eprintln!(
                            "dotori: vectors from {} were not kept: {error}",
                            heard.device
                        );
                    }
                    Err(_) => {}
                }
            }
            _ => {}
        }
    }

    /// Asks the new maker at once when the job moves.
    pub(crate) async fn on_maker_change(self: Arc<Self>) {
        let Some(mut holder) = self.linked.keeper.watch(VECTORS_JOB) else {
            return;
        };
        while holder.changed().await.is_ok() {
            *self.asked.lock().expect("unpoisoned") = None;
            self.ask().await;
        }
    }
}

/// Tells the MCP server here whether this PC holds `job` now.
pub(crate) fn write_job(jobs: &Path, job: &str, holds: bool) {
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().expect("unpoisoned");
    let mut all = std::fs::read_to_string(jobs)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Map<String, Value>>(&text).ok())
        .unwrap_or_default();
    all.insert(job.to_owned(), Value::Bool(holds));
    let text = Value::Object(all).to_string();
    let draft = jobs.with_extension("json.new");
    let written = std::fs::write(&draft, text).and_then(|()| std::fs::rename(&draft, jobs));
    if let Err(error) = written {
        eprintln!("dotori: {}: {error}", jobs.display());
    }
}

#[cfg(test)]
#[path = "vector_copies.test.rs"]
mod tests;
