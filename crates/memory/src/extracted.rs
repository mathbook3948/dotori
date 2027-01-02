//! What automatic extraction reads and writes: the records it has not read yet, and the facts it
//! found in them, kept in one write with the mark on the records it read.

use std::collections::HashMap;
use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::QueryResult;

use super::Memory;
use super::alias::EntityCard;
use super::alias::card;
use super::facts;
use super::facts::NewFact;
use super::graph;
use super::graph::fail;
use super::graph::int;
use super::graph::text;

/// A record as extraction reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordLine {
    pub id: String,
    pub at_ms: i64,
    /// What the record holds, such as `heard` for a message or `acted` for what dotori did.
    pub kind: String,
    pub channel: Option<String>,
    /// Who spoke, such as `owner` or `assistant`.
    pub role: Option<String>,
    pub text: Option<String>,
    /// The PC the owner typed it on, for a message from a chat window.
    pub pc: Option<String>,
    /// The channel dotori keeps apart that it belongs to, or none for the main conversation.
    pub topic: Option<String>,
}

/// A fact extraction found, the fact in memory that already says it, if any, and the fact it
/// replaces, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extracted {
    pub known: Option<String>,
    pub replaces: Option<String>,
    pub fact: NewFact,
}

fn lines(found: &QueryResult) -> Vec<RecordLine> {
    found
        .rows()
        .iter()
        .filter_map(|row| {
            Some(RecordLine {
                id: text(&row[0])?,
                at_ms: int(&row[1])?,
                kind: text(&row[2])?,
                channel: text(&row[3]),
                role: text(&row[4]),
                text: text(&row[5]),
                pc: text(&row[6]),
                topic: text(&row[7]),
            })
        })
        .collect()
}

impl Memory {
    /// The oldest `count` records extraction has not read yet, oldest first.
    pub async fn unextracted(self: &Arc<Self>, count: u64) -> Result<Vec<RecordLine>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                "MATCH (r:Record) WHERE r.extracted = false \
                 RETURN r.id, r.at_ms, r.kind, r.channel, r.role, r.text, r.pc, r.topic \
                 ORDER BY r.at_ms, r.seq LIMIT $count",
                &Parameters::from([("count", graph::count_value(count))]),
            )?;
            Ok(lines(&found))
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The messages and answers said before the record `id` that extraction has read already,
    /// oldest first, among the `count` records that arrived before it. A record of another PC can
    /// arrive after later ones.
    pub async fn read_before(
        self: &Arc<Self>,
        id: String,
        count: i64,
    ) -> Result<Vec<RecordLine>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let place = graph.execute(
                "MATCH (r:Record {id: $id}) RETURN r.seq, r.at_ms",
                &Parameters::from([("id", id)]),
            )?;
            let place = place.rows().first();
            let Some((seq, at_ms)) = place.and_then(|row| int(&row[0]).zip(int(&row[1]))) else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                "MATCH (r:Record) WHERE r.seq >= $from AND r.seq < $seq AND r.at_ms <= $at \
                 AND r.extracted = true AND r.kind IN ['heard', 'acted'] \
                 RETURN r.id, r.at_ms, r.kind, r.channel, r.role, r.text, r.pc, r.topic \
                 ORDER BY r.at_ms, r.seq",
                &Parameters::from([("from", seq - count), ("seq", seq), ("at", at_ms)]),
            )?;
            Ok(lines(&found))
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The entities extraction shows with a part of the conversation, at most `most`: first
    /// those whose name or other name the owner's words `said` hold, then those the known
    /// `facts` name, then those most facts that hold name, so a fact names one already known
    /// instead of making it again under another name.
    pub async fn known_entities(
        self: &Arc<Self>,
        said: Vec<String>,
        facts: Vec<String>,
        most: usize,
    ) -> Result<Vec<EntityCard>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let said: Vec<String> = said.iter().map(|text| text.to_lowercase()).collect();
            let found = [
                graph.execute(
                    "MATCH (e:Entity) WHERE size(e.name) >= 2 \
                     AND any(t IN $said WHERE t CONTAINS toLower(e.name)) \
                     OPTIONAL MATCH (f:Fact)-->(e) WITH e, count(f) AS named \
                     RETURN e.id ORDER BY named DESC, e.id",
                    &Parameters::from([("said", graph::strings(&said))]),
                )?,
                graph.execute(
                    "MATCH (a:Alias)-[:ALIAS_OF*1..]->(e:Entity) WHERE size(a.name) >= 2 \
                     AND any(t IN $said WHERE t CONTAINS toLower(a.name)) \
                     WITH DISTINCT e OPTIONAL MATCH (f:Fact)-->(e) WITH e, count(f) AS named \
                     RETURN e.id ORDER BY named DESC, e.id",
                    &Parameters::from([("said", graph::strings(&said))]),
                )?,
                graph.execute(
                    "MATCH (f:Fact)-->(e:Entity) WHERE f.id IN $facts \
                     RETURN DISTINCT e.id ORDER BY e.id",
                    &Parameters::from([("facts", graph::strings(&facts))]),
                )?,
                graph.execute(
                    concat!(
                        "MATCH (f:Fact)-->(e:Entity) WHERE ",
                        graph::live!(),
                        " WITH e, count(DISTINCT f) AS named \
                         RETURN e.id ORDER BY named DESC, e.id LIMIT $most"
                    ),
                    &Parameters::from([("most", graph::count_value(most)), graph::now()]),
                )?,
            ];
            let mut ids: Vec<String> = Vec::new();
            for found in &found {
                for id in graph::ids(found)? {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            ids.truncate(most);
            ids.iter()
                .filter_map(|id| card(graph, id).transpose())
                .collect()
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Puts the facts extraction found and marks the records `read` as read, in one write, and
    /// gives the numbers of the facts put or joined. Evidence that is no longer a record of the
    /// owner's words in memory is dropped, and a fact left with none is not put. A fact that
    /// replaces one that ended, is gone, or was already replaced in this write is not put
    /// either. A fact with the same words as the one it replaces rests on its records too
    /// instead, and one a fact in force already says has that fact rest on them and replace the
    /// other.
    pub async fn keep_extracted(
        self: &Arc<Self>,
        read: Vec<String>,
        found: Vec<Extracted>,
    ) -> Result<Vec<String>, String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let memory = Arc::clone(self);
        let kept = tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let (graph, analyzer) = memory.writer(&mut state)?;
            let created_ms = facts::now_ms();
            let evidence: Vec<String> = found
                .iter()
                .flat_map(|found| found.fact.evidence.iter().cloned())
                .collect();
            let named: Vec<String> = found
                .iter()
                .flat_map(|found| [&found.known, &found.replaces])
                .flatten()
                .cloned()
                .collect();
            let mut tx = graph.begin_write()?;
            let owners = graph::ids(
                &tx.execute(
                    "MATCH (r:Record) WHERE r.id IN $ids AND r.kind = 'heard' \
                     AND r.role = 'owner' RETURN r.id",
                    &Parameters::from([("ids", graph::strings(&evidence))]),
                )
                .map_err(fail)?,
            )?;
            let mut live: HashMap<String, String> = tx
                .execute(
                    "MATCH (f:Fact) WHERE f.id IN $ids AND f.valid_to_ms IS NULL \
                     RETURN f.id, f.text",
                    &Parameters::from([("ids", graph::strings(&named))]),
                )
                .map_err(fail)?
                .rows()
                .iter()
                .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
                .collect();
            let mut kept = Vec::new();
            for Extracted {
                known,
                replaces,
                mut fact,
            } in found
            {
                fact.evidence.retain(|id| owners.contains(id));
                if fact.evidence.is_empty() {
                    continue;
                }
                let old = match replaces {
                    None => None,
                    Some(old) => match live.remove(&old) {
                        None => continue,
                        Some(same) if same == fact.text => None,
                        Some(_) => Some(old),
                    },
                };
                if let Some(known) = known.filter(|known| live.contains_key(known)) {
                    facts::rest_on(&mut tx, &known, &fact)?;
                    if let Some(old) = old {
                        facts::replace(&mut tx, &known, &old)?;
                    }
                    kept.push(known);
                    continue;
                }
                let words = analyzer.terms(&fact.text).join(" ");
                kept.push(facts::put_in(
                    &mut tx,
                    &facts::new_id(),
                    old.as_deref(),
                    &fact,
                    &words,
                    None,
                    created_ms,
                )?);
            }
            tx.execute(
                "UNWIND $ids AS id MATCH (r:Record {id: id}) SET r.extracted = true",
                &Parameters::from([("ids", graph::strings(&read))]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)?;
            Ok::<_, String>(kept)
        })
        .await
        .map_err(|error| error.to_string())??;
        if !kept.is_empty() {
            self.wake_fill.notify_one();
        }
        Ok(kept)
    }
}

#[cfg(test)]
#[path = "extracted.test.rs"]
mod tests;
