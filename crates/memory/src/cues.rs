//! What the owner may say when a fact is needed: a message often needs a fact it shares no words
//! with, so the model writes a few such messages for each fact once, in the background, and a
//! message is compared with them too. They are kept with their fact and the text it had, erased with
//! it, and unused and written again once its text differs. Nobody is shown them.

use std::collections::HashMap;
use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;

use super::CANDIDATES;
use super::Memory;
use super::analyzer::Analyzer;
use super::facts::FoundFact;
use super::facts::Meanings;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::text;
use super::vectors;

/// How many are kept for a fact.
pub const CUES: usize = 5;
const NEAREST: usize = 3;
const SHARE: f64 = 0.5;
const LED_LESS: f64 = 0.05;
const WORDED: f64 = 0.1;
const STEPS: f32 = 127.0;

/// A fact whose cues wait for vectors.
#[derive(Clone, Debug)]
pub(crate) struct Cued {
    pub(crate) id: String,
    pub(crate) text: String,
    pub(crate) cues: Vec<String>,
}

impl Memory {
    /// Up to `count` facts that hold and have no cues for their text yet, newest first. There are
    /// none where cues are not used, without an embedding measured to tell how near a fact must
    /// be, and none on a PC that could not keep them.
    pub async fn facts_without_cues(
        self: &Arc<Self>,
        count: u64,
    ) -> Result<Vec<FoundFact>, String> {
        if self
            .embedder()
            .and_then(|embedder| embedder.near())
            .is_none()
        {
            return Ok(Vec::new());
        }
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let writes = memory.writes(&state.part);
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            if !writes {
                return Ok(Vec::new());
            }
            let found = graph.execute(
                concat!(
                    "MATCH (f:Fact) WHERE ",
                    graph::live!(),
                    " AND (f.cues IS NULL OR f.cued_text IS NULL OR f.cued_text <> f.text) \
                     RETURN f.id ORDER BY f.created_ms DESC, f.id DESC LIMIT $count"
                ),
                &Parameters::from([("count", graph::count_value(count)), graph::now()]),
            )?;
            graph.found_facts(&graph::ids(&found)?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Keeps the first [`CUES`] cues of each fact, in one write. One written for a text the fact
    /// no longer has is dropped. A fact given none is not asked about again.
    pub async fn keep_cues(
        self: &Arc<Self>,
        cues: Vec<(FoundFact, Vec<String>)>,
    ) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let (graph, analyzer) = memory.writer(&mut state)?;
            let rows = cues
                .iter()
                .map(|(fact, cues)| {
                    let cues = &cues[..cues.len().min(CUES)];
                    graph::map([
                        ("id", Value::from(fact.id.as_str())),
                        ("text", Value::from(fact.text.as_str())),
                        ("cues", graph::strings(cues)),
                        ("words", cued_words(analyzer, &fact.text, cues)),
                    ])
                })
                .collect();
            let mut tx = graph.begin_write()?;
            tx.execute(
                "UNWIND $rows AS row MATCH (f:Fact {id: row.id}) WHERE f.text = row.text \
                 SET f.cues = row.cues, f.cued_text = row.text, f.cued_words = row.words, \
                 f.cue_vectors = NULL, f.cue_model = NULL",
                &Parameters::from([("rows", Value::List(rows))]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())??;
        self.wake_fill.notify_one();
        Ok(())
    }
}

/// The words a message finds a fact with cues by, or none for a fact given no cues.
pub(crate) fn cued_words(analyzer: &Analyzer, fact: &str, cues: &[String]) -> Value {
    if cues.is_empty() {
        return Value::Null;
    }
    let mut words = analyzer.terms(fact);
    words.extend(cues.iter().flat_map(|cue| analyzer.terms(cue)));
    Value::from(words.join(" "))
}

// A message reads the vectors of every fact, so each number takes one byte.
fn packed(vectors: &[Vec<f32>]) -> Value {
    Value::Bytes(
        vectors
            .iter()
            .flatten()
            .map(|number| (number.clamp(-1.0, 1.0) * STEPS).round() as i8 as u8)
            .collect(),
    )
}

fn likeness(packed: &[u8], wanted: &[f32]) -> f64 {
    let sum: f32 = packed
        .iter()
        .zip(wanted)
        .map(|(number, wanted)| f32::from(*number as i8) * wanted)
        .sum();
    f64::from(sum / STEPS)
}

fn blended(packed: &[u8], wanted: &[f32]) -> Option<f64> {
    let mut each = packed
        .chunks_exact(wanted.len().max(1))
        .map(|vector| likeness(vector, wanted));
    let fact = each.next()?;
    let mut near: Vec<f64> = each.collect();
    near.sort_by(|a, b| b.total_cmp(a));
    near.truncate(NEAREST);
    let cues = near.iter().sum::<f64>() / near.len().max(1) as f64;
    Some(SHARE.mul_add(cues, (1.0 - SHARE) * fact))
}

impl Graph {
    /// The next facts whose cues wait for vectors of `model`.
    pub(crate) fn cues_waiting_for_vectors(
        &self,
        model: &str,
        count: i64,
    ) -> Result<Vec<Cued>, String> {
        let found = self.execute(
            "MATCH (f:Fact) WHERE f.cued_text = f.text AND size(f.cues) > 0 \
             AND (f.cue_model IS NULL OR f.cue_model <> $model) \
             RETURN f.id, f.text, f.cues ORDER BY f.id LIMIT $count",
            &Parameters::from([("model", Value::from(model)), ("count", Value::from(count))]),
        )?;
        Ok(found
            .rows()
            .iter()
            .filter_map(|row| {
                Some(Cued {
                    id: text(&row[0])?,
                    text: text(&row[1])?.chars().take(vectors::LONGEST).collect(),
                    cues: texts(&row[2]),
                })
            })
            .collect())
    }

    /// Keeps the vectors `model` made for a fact and then for each of its cues, together so that a
    /// message is compared with all of them in one read, unless the fact or its cues were written
    /// again since.
    pub(crate) fn store_cue_vectors(
        &self,
        model: &str,
        cued: &Cued,
        vectors: &[Vec<f32>],
    ) -> Result<(), String> {
        self.execute(
            "MATCH (f:Fact {id: $id}) WHERE f.cues = $cues AND f.cued_text = f.text \
             SET f.cue_vectors = $vectors, f.cue_model = $model",
            &Parameters::from([
                ("id", Value::from(cued.id.as_str())),
                ("cues", graph::strings(&cued.cues)),
                ("vectors", packed(vectors)),
                ("model", Value::from(model)),
            ]),
        )?;
        Ok(())
    }

    /// Every fact that has not ended and has cues with vectors, with how near it is to a
    /// message: by the fact and by the cues nearest to it, for the message alone or, a little
    /// less, with what leads to it. A fact whose words or cues share the message's `terms` gains
    /// a little. None are left out for being far.
    pub(crate) fn cued_facts(
        &self,
        meanings: &Meanings,
        terms: &[String],
    ) -> Result<HashMap<String, f64>, String> {
        let found = self.execute(
            concat!(
                "MATCH (f:Fact) WHERE ",
                graph::live!(),
                " AND f.cue_model = $model AND f.cued_text = f.text RETURN f.id, f.cue_vectors"
            ),
            &Parameters::from([
                ("model", Value::from(meanings.model.as_str())),
                graph::now(),
            ]),
        )?;
        let mut near: HashMap<String, f64> = found
            .rows()
            .iter()
            .filter_map(|row| {
                let Value::Bytes(packed) = &row[1] else {
                    return None;
                };
                let alone = blended(packed, &meanings.alone)?;
                let led = blended(packed, &meanings.led)? - LED_LESS;
                Some((text(&row[0])?, alone.max(led)))
            })
            .collect();
        if near.is_empty() || terms.is_empty() {
            return Ok(near);
        }
        let worded = self.by_words("cued_words", &graph::any_of(terms), CANDIDATES)?;
        let mut rank = 0.0;
        for id in worded {
            if let Some(near) = near.get_mut(&id) {
                rank += 1.0;
                *near += WORDED / rank;
            }
        }
        Ok(near)
    }
}

pub(crate) fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::List(values) => values.iter().filter_map(text).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "cues.test.rs"]
mod tests;
