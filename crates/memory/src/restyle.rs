//! Facts written in an older way, and their texts written again in the way facts are written
//! now. The caller counts the ways; a fact keeps its number, times, evidence and history.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;

use super::Memory;
use super::facts::FoundFact;
use super::graph;
use super::graph::Graph;
use super::graph::fail;

/// A fact written in an older way, with the owner's words it rests on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldFact {
    pub fact: FoundFact,
    /// The way it is written, as the caller counts them.
    pub style: i64,
    /// The names of what it mentions.
    pub mentions: Vec<String>,
    /// The texts of the records it rests on.
    pub said: Vec<String>,
}

/// A fact's text written again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reworded {
    pub id: String,
    /// The text it was written from. A fact that no longer reads so stays as it is.
    pub was: String,
    pub text: String,
    /// The names among what it is about or mentions that it should no longer be linked to.
    pub unlinked: Vec<String>,
}

impl Memory {
    /// Up to `count` facts, ended ones too, written in a way older than `style`.
    pub async fn facts_written_before(
        self: &Arc<Self>,
        style: i64,
        count: u64,
    ) -> Result<Vec<OldFact>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                "MATCH (f:Fact) WHERE coalesce(f.style, 0) < $style \
                 RETURN f.id ORDER BY f.id LIMIT $count",
                &Parameters::from([
                    ("style", Value::from(style)),
                    ("count", graph::count_value(count)),
                ]),
            )?;
            graph.old_facts(&graph::ids(&found)?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Writes the facts `reworded` again and counts every fact in `read` as written in the way
    /// `style`, in one write. A reworded fact waits for a new vector
    /// and new cues.
    pub async fn reword_facts(
        self: &Arc<Self>,
        style: i64,
        read: Vec<String>,
        reworded: Vec<Reworded>,
    ) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let memory = Arc::clone(self);
        let changed = !reworded.is_empty();
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let (graph, analyzer) = memory.writer(&mut state)?;
            let mut tx = graph.begin_write()?;
            for Reworded {
                id,
                was,
                text,
                unlinked,
            } in &reworded
            {
                let still = tx
                    .execute(
                        "MATCH (f:Fact {id: $id, text: $was}) RETURN f.id",
                        &Parameters::from([("id", id.as_str()), ("was", was.as_str())]),
                    )
                    .map_err(fail)?;
                if still.rows().is_empty() {
                    continue;
                }
                let words = analyzer.terms(text).join(" ");
                tx.execute(
                    "MATCH (f:Fact {id: $id}) \
                     SET f.text = $text, f.words = $words, f.vector = NULL, f.model = NULL, \
                     f.cues = NULL, f.cued_words = NULL, f.cue_vectors = NULL, f.cue_model = NULL",
                    &Parameters::from([
                        ("id", Value::from(id.as_str())),
                        ("text", Value::from(text.as_str())),
                        ("words", Value::from(words)),
                    ]),
                )
                .map_err(fail)?;
                tx.execute(
                    "MATCH (f:Fact {id: $id})-[link]->(e:Entity) \
                     WHERE e.name IN $names DELETE link",
                    &Parameters::from([
                        ("id", Value::from(id.as_str())),
                        ("names", graph::strings(unlinked)),
                    ]),
                )
                .map_err(fail)?;
            }
            graph::erase_orphans(&mut tx)?;
            tx.execute(
                "UNWIND $ids AS id MATCH (f:Fact {id: id}) SET f.style = $style",
                &Parameters::from([
                    ("ids", graph::strings(&read)),
                    ("style", Value::from(style)),
                ]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())??;
        if changed {
            self.wake_fill.notify_one();
        }
        Ok(())
    }
}

impl Graph {
    /// The facts `ids`, each with what it mentions and the owner's words it rests on.
    pub(crate) fn old_facts(&self, ids: &[String]) -> Result<Vec<OldFact>, String> {
        self.found_facts(ids)?
            .into_iter()
            .map(|fact| {
                let mut mentions = graph::ids(&self.execute(
                    "MATCH (:Fact {id: $id})-[:MENTIONS]->(e:Entity) RETURN e.name",
                    &Parameters::from([("id", fact.id.as_str())]),
                )?)?;
                mentions.sort();
                let style = self
                    .execute(
                        "MATCH (f:Fact {id: $id}) RETURN coalesce(f.style, 0)",
                        &Parameters::from([("id", fact.id.as_str())]),
                    )?
                    .rows()
                    .first()
                    .and_then(|row| graph::int(&row[0]))
                    .unwrap_or_default();
                let said = self
                    .hits(&fact.evidence)?
                    .into_iter()
                    .filter_map(|hit| hit.text)
                    .collect();
                Ok(OldFact {
                    fact,
                    style,
                    mentions,
                    said,
                })
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "restyle.test.rs"]
mod tests;
