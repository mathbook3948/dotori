//! Facts in the memory graph: what the owner said is true, since when and until when, what it is
//! about, and the records of the owner's words it rests on.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;
use serde::Deserialize;
use serde::Serialize;

use super::CANDIDATES;
use super::Meaning;
use super::Memory;
use super::NO_WORDS;
use super::Redo;
use super::SHOWN;
use super::State;
use super::embedding::Embedder;
use super::embedding::Use;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::int;
use super::graph::text;
use super::local::Asking;
use super::made;
use super::vectors;
use super::when;

/// Where a fact came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactSource {
    /// The owner asked to remember it.
    Told,
    /// Extraction found it in what the owner said.
    Extracted,
}

impl FactSource {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Told => "told",
            Self::Extracted => "extracted",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Self::Told, Self::Extracted]
            .into_iter()
            .find(|source| source.name() == name)
    }
}

/// A person, place, or thing, by its kind and name. A fact about a name already known, or
/// already an alias, joins that entity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityName {
    pub kind: String,
    pub name: String,
}

/// A fact to put in memory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewFact {
    pub text: String,
    /// When it became true.
    pub valid_from_ms: i64,
    pub source: FactSource,
    pub about: Vec<EntityName>,
    pub mentions: Vec<EntityName>,
    /// The numbers of the raw records of the owner's words it rests on, at least one.
    pub evidence: Vec<String>,
    /// How its text is written, as the caller counts the ways. [`Memory::facts_written_before`]
    /// finds the facts written in an older way.
    #[serde(default)]
    pub style: i64,
}

/// A fact a search found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundFact {
    pub id: String,
    pub text: String,
    pub valid_from_ms: i64,
    /// When it stopped being true: once a newer fact replaced it, or the day it held until
    /// passed.
    pub valid_to_ms: Option<i64>,
    pub source: FactSource,
    pub created_ms: i64,
    /// The names of what it is about.
    pub about: Vec<String>,
    /// The numbers of the raw records it rests on, with those of the facts it absorbed.
    pub evidence: Vec<String>,
}

/// The embedding model held loaded for a search by meaning on its way. Records wait until it
/// is dropped.
#[derive(Debug)]
pub struct QueryTurn {
    _asking: Option<Asking>,
}

/// The facts a search found, best first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoundFacts {
    pub facts: Vec<FoundFact>,
    /// Why only words were matched, when search by meaning failed.
    pub note: Option<String>,
}

/// What the memory graph holds, for the owner looking at it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryOverview {
    pub facts: u64,
    pub live_facts: u64,
    pub records: u64,
    /// Records extraction has not read yet.
    pub unread_records: u64,
    pub entities: u64,
    pub latest_record_at_ms: Option<i64>,
    /// The model whose vectors the graph holds, if it has any.
    pub model: Option<String>,
}

/// One record a fact rests on, as the owner reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub record: String,
    pub at_ms: i64,
    pub kind: String,
    pub channel: Option<String>,
    pub place: Option<String>,
    pub sender: Option<String>,
    pub role: Option<String>,
    pub text: Option<String>,
}

/// One fact with the records it rests on and the facts around it in time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactDetail {
    pub fact: FoundFact,
    pub records: Vec<Evidence>,
    /// The facts this one replaced, newest first.
    pub previous: Vec<Replaced>,
    /// The fact that replaced this one, if it ended.
    pub next: Option<Replaced>,
    /// Whether it ended because the time it held until passed, so the owner may keep it.
    pub passed: bool,
    /// The facts that said the same and were taken into this one, newest first.
    pub absorbed: Vec<FoundFact>,
}

/// A fact on the other side of a replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub fact: FoundFact,
    /// Whether tidying, not the owner's words, made the replacement, so the owner may split the
    /// two apart again.
    pub by_tidying: bool,
}

impl FoundFact {
    /// The fact as memory search shows it, with its number, the numbers of the records it
    /// rests on, and when it ended if it did.
    pub fn line(&self) -> String {
        let text = self.text.replace('\n', " ");
        let mut cut: String = text.chars().take(SHOWN).collect();
        if cut.len() < text.len() {
            cut.push('…');
        }
        let ended = self
            .valid_to_ms
            .map(|ended| format!(", ended {}", when(ended)))
            .unwrap_or_default();
        format!(
            "[fact {}] since {}{ended}: {cut} (rests on record {})",
            self.id,
            when(self.valid_from_ms),
            self.evidence.join(", record ")
        )
    }
}

impl Memory {
    /// Puts `fact` in memory and gives its number. Its records must be in the raw record. A fact
    /// with the same words as one that has not ended rests on these records too instead, and
    /// keeps its number.
    pub async fn add_fact(self: &Arc<Self>, fact: NewFact) -> Result<String, String> {
        self.put_fact(None, fact).await
    }

    /// Ends the fact `old` when `fact` becomes true, unless it ended before, and puts `fact` in
    /// memory as the one that replaces it. Gives the new fact's number.
    pub async fn supersede_fact(
        self: &Arc<Self>,
        old: String,
        fact: NewFact,
    ) -> Result<String, String> {
        self.put_fact(Some(old), fact).await
    }

    async fn put_fact(
        self: &Arc<Self>,
        old: Option<String>,
        fact: NewFact,
    ) -> Result<String, String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        if !self.leads() {
            return Err(String::from(super::NOT_WRITER));
        }
        if fact.text.trim().is_empty() {
            return Err(String::from("a fact needs words"));
        }
        if fact.evidence.is_empty() {
            return Err(String::from(
                "a fact rests on at least one record of the owner's words",
            ));
        }
        let vector = match self.embedder() {
            Some(embedder) => {
                let wording = fact.text.chars().take(vectors::LONGEST).collect();
                let embedded = match embedder.prepare().await {
                    Ok(()) => {
                        let embedding: &Embedder = &embedder;
                        made(vec![(String::new(), wording)], |texts| async move {
                            embedding.embed(&texts, Use::Record).await
                        })
                        .await
                    }
                    Err(error) => Err(error),
                };
                match embedded {
                    Ok(mut made) => made.pop().map(|(_, vector)| (embedder.name(), vector)),
                    Err(error) => {
                        eprintln!("dotori: a fact waits for its vector: {error}");
                        None
                    }
                }
            }
            None => None,
        };
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let (graph, analyzer) = memory.writer(&mut state)?;
            let words = analyzer.terms(&fact.text).join(" ");
            let created_ms = now_ms();
            let vector = vector
                .filter(|(model, vector)| graph.ready_for_vectors(model, vector.len()).is_ok());
            let id = graph.insert_fact(old.as_deref(), &fact, &words, vector, created_ms)?;
            if let Some(model) = memory.embedder().map(|embedder| embedder.name())
                && graph.any_vector(&model)?
            {
                memory.ready_for(&model);
            }
            Ok(id)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Finds the `limit` facts that best match `query`, by its words and, once vectors are
    /// ready, by its meaning. Facts that ended are found too.
    pub async fn search_facts(
        self: &Arc<Self>,
        query: String,
        limit: u64,
    ) -> Result<FoundFacts, String> {
        let meaning = self.meaning_of(&query).await;
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            memory.ranked_facts(&mut memory.lock(), &query, limit, meaning)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Gets the embedding model ready for a search by meaning, so the time to load it does not
    /// count toward the search. Records wait while the returned turn is held.
    pub async fn ready_for_meaning(&self) -> Result<QueryTurn, String> {
        let Some(embedder) = self.embedder() else {
            return Ok(QueryTurn { _asking: None });
        };
        if !self.meaning_ready.load(Ordering::SeqCst) {
            return Ok(QueryTurn { _asking: None });
        }
        let asking = embedder.ready_for_query().await?;
        Ok(QueryTurn { _asking: asking })
    }

    /// Finds the `limit` facts that have not ended, nearest in meaning to `query`, best first. A
    /// fact whose time passed counts as ended before [`Self::end_passed_facts`] ends it. Finds
    /// none until the vectors of the embedding are ready.
    pub async fn nearest_facts(
        self: &Arc<Self>,
        query: String,
        limit: u64,
    ) -> Result<Vec<FoundFact>, String> {
        let Some(meaning) = self.meaning_of(&query).await else {
            return Ok(Vec::new());
        };
        let wanted = meaning.wanted?;
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let mut ids = graph.live_facts_by_meaning(&meaning.model, &wanted)?;
            let holding = graph::ids(&graph.execute(
                concat!(
                    "MATCH (f:Fact) WHERE f.id IN $ids AND ",
                    graph::live!(),
                    " RETURN f.id"
                ),
                &Parameters::from([("ids", graph::strings(&ids)), graph::now()]),
            )?)?;
            ids.retain(|id| holding.contains(id));
            ids.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
            graph.found_facts(&ids)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    pub(crate) fn ranked_facts(
        &self,
        state: &mut State,
        query: &str,
        limit: u64,
        meaning: Option<Meaning>,
    ) -> Result<FoundFacts, String> {
        let Some((graph, analyzer)) = self.worded(state)? else {
            return Ok(FoundFacts::default());
        };
        let terms = analyzer.terms(query);
        let (by_meaning, note) = meaning.map_or((None, None), |meaning| {
            meaning.nearest(|model, wanted| {
                graph.nearest_in("fact_vectors", model, wanted, CANDIDATES)
            })
        });
        if terms.is_empty() && by_meaning.is_none() {
            return Err(String::from(NO_WORDS));
        }
        let by_words = if terms.is_empty() {
            Vec::new()
        } else {
            graph.by_words("fact_words", &graph::any_of(&terms), CANDIDATES)?
        };
        let count = usize::try_from(limit).unwrap_or(usize::MAX);
        let ids = vectors::fuse(
            &[
                graph.unabsorbed(by_words)?,
                graph.unabsorbed(by_meaning.unwrap_or_default())?,
            ],
            count,
        );
        Ok(FoundFacts {
            facts: graph.found_facts(&ids)?,
            note,
        })
    }

    /// The facts numbered `ids` that are in memory, in that order, such as to show the owner
    /// before they are erased.
    pub fn facts(&self, ids: &[String]) -> Result<Vec<FoundFact>, String> {
        let mut state = self.lock();
        let graph = self
            .caught_up(&mut state)?
            .ok_or("the memory graph is not made yet")?;
        graph.found_facts(ids)
    }

    /// The facts that rest only on the records `ids`, which erasing those records takes along.
    pub fn facts_resting_only_on(&self, ids: &[String]) -> Result<Vec<FoundFact>, String> {
        let mut state = self.lock();
        let Some(graph) = self.caught_up(&mut state)? else {
            return Ok(Vec::new());
        };
        let found = graph.execute(
            "MATCH (f:Fact)-[:ABSORBS*0..]->(:Fact)-[:EVIDENCE]->(r:Record) WHERE r.id IN $ids \
             WITH DISTINCT f WHERE NOT EXISTS { MATCH (f)-[:ABSORBS*0..]->(:Fact)-[:EVIDENCE]->(o:Record) \
             WHERE NOT o.id IN $ids } \
             RETURN f.id",
            &Parameters::from([("ids", graph::strings(ids))]),
        )?;
        graph.found_facts(&graph::ids(&found)?)
    }

    /// Finds the `limit` facts that best match the words of `query`, for a reader that has no
    /// embedding of its own. Facts that ended are found too.
    pub fn search_facts_by_words(&self, query: &str, limit: u64) -> Result<FoundFacts, String> {
        let mut state = self.lock();
        self.ranked_facts(&mut state, query, limit, None)
    }

    /// The facts learned most recently, newest first.
    pub fn latest_facts(&self, limit: u64) -> Result<Vec<FoundFact>, String> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut state = self.lock();
        let Some(graph) = self.caught_up(&mut state)? else {
            return Ok(Vec::new());
        };
        let found = graph.execute(
            "MATCH (f:Fact) WHERE NOT EXISTS { MATCH (:Fact)-[:ABSORBS]->(f) } \
             RETURN f.id ORDER BY f.created_ms DESC, f.id DESC LIMIT $count",
            &Parameters::from([("count", graph::count_value(limit))]),
        )?;
        graph.found_facts(&graph::ids(&found)?)
    }

    /// The fact `id` with the records it rests on and the facts it replaced or was replaced by.
    pub fn fact_detail(&self, id: &str) -> Result<Option<FactDetail>, String> {
        let mut state = self.lock();
        let Some(graph) = self.caught_up(&mut state)? else {
            return Ok(None);
        };
        let Some(fact) = graph.found_facts(&[id.to_owned()])?.into_iter().next() else {
            return Ok(None);
        };
        let records = graph
            .hits(&fact.evidence)?
            .into_iter()
            .map(|hit| Evidence {
                record: hit.record,
                at_ms: hit.at_ms,
                kind: hit.kind,
                channel: hit.channel,
                place: hit.place,
                sender: hit.sender,
                role: hit.role,
                text: hit.text,
            })
            .collect();
        let previous = related(
            graph,
            "MATCH (:Fact {id: $id})-[link:SUPERSEDES]->(p:Fact) \
             RETURN p.id, coalesce(link.tidying, false) \
             ORDER BY p.valid_from_ms DESC, p.id DESC",
            id,
        )?;
        let next = related(
            graph,
            "MATCH (n:Fact)-[link:SUPERSEDES]->(:Fact {id: $id}) \
             RETURN n.id, coalesce(link.tidying, false)",
            id,
        )?
        .into_iter()
        .next();
        let passed = !graph
            .execute(
                super::absorb::ENDED_BY_TIME,
                &Parameters::from([("id", Value::from(id)), graph::now()]),
            )?
            .rows()
            .is_empty();
        let absorbed = graph::ids(&graph.execute(
            "MATCH (:Fact {id: $id})-[:ABSORBS]->(a:Fact) \
             RETURN a.id ORDER BY a.created_ms DESC, a.id DESC",
            &Parameters::from([("id", id)]),
        )?)?;
        Ok(Some(FactDetail {
            fact,
            records,
            previous,
            next,
            passed,
            absorbed: graph.found_facts(&absorbed)?,
        }))
    }

    /// What the graph holds now.
    pub fn overview(&self) -> Result<MemoryOverview, String> {
        let mut state = self.lock();
        let Some(graph) = self.caught_up(&mut state)? else {
            return Ok(MemoryOverview::default());
        };
        let count = |query: &str| -> Result<u64, String> {
            let found = graph.execute(query, &Parameters::from([graph::now()]))?;
            Ok(found
                .rows()
                .first()
                .and_then(|row| graph::int(&row[0]))
                .and_then(|count| u64::try_from(count).ok())
                .unwrap_or(0))
        };
        let latest = graph.execute("MATCH (r:Record) RETURN max(r.at_ms)", &Parameters::new())?;
        Ok(MemoryOverview {
            facts: count(
                "MATCH (f:Fact) WHERE NOT EXISTS { MATCH (:Fact)-[:ABSORBS]->(f) } \
                 RETURN count(*)",
            )?,
            live_facts: count(concat!(
                "MATCH (f:Fact) WHERE ",
                graph::live!(),
                " RETURN count(*)"
            ))?,
            records: count("MATCH (r:Record) RETURN count(*)")?,
            unread_records: count(
                "MATCH (r:Record) WHERE coalesce(r.extracted, false) = false RETURN count(*)",
            )?,
            entities: count("MATCH (e:Entity) RETURN count(*)")?,
            latest_record_at_ms: latest.rows().first().and_then(|row| graph::int(&row[0])),
            model: graph.meta()?.model,
        })
    }

    /// Erases the fact `id`. The records it rests on stay, and a fact it replaced stays ended.
    /// Says whether there was such a fact. On a PC that does not write the graph, the erase goes
    /// to the PC that does, and leaves this PC's copy with its graph.
    pub fn erase_fact(&self, id: &str) -> Result<bool, String> {
        let mut state = self.lock();
        if let Some(copy) = self.elsewhere(&mut state)? {
            let held = !copy
                .execute(
                    "MATCH (f:Fact {id: $id}) RETURN f.id",
                    &Parameters::from([("id", id)]),
                )?
                .rows()
                .is_empty();
            if held {
                self.owe(vec![Redo::Erase { id: id.to_owned() }])?;
            }
            return Ok(held);
        }
        let graph = self.writable(&mut state)?;
        let mut tx = graph.begin_write()?;
        let erased = graph::erase_facts(&mut tx, &[id.to_owned()])?;
        tx.commit().map_err(fail)?;
        if erased {
            self.compacted(&mut state)?;
        }
        Ok(erased)
    }
}

fn related(graph: &Graph, query: &str, id: &str) -> Result<Vec<Replaced>, String> {
    let found = graph.execute(query, &Parameters::from([("id", Value::from(id))]))?;
    let by_tidying: Vec<String> = found
        .rows()
        .iter()
        .filter(|row| row[1] == Value::from(true))
        .filter_map(|row| text(&row[0]))
        .collect();
    Ok(graph
        .found_facts(&graph::ids(&found)?)?
        .into_iter()
        .map(|fact| Replaced {
            by_tidying: by_tidying.contains(&fact.id),
            fact,
        })
        .collect())
}

impl Graph {
    fn insert_fact(
        &self,
        old: Option<&str>,
        fact: &NewFact,
        words: &str,
        vector: Option<(String, Vec<f32>)>,
        created_ms: i64,
    ) -> Result<String, String> {
        let mut tx = self.begin_write()?;
        let id = put_in(&mut tx, &new_id(), old, fact, words, vector, created_ms)?;
        tx.commit().map_err(fail)?;
        Ok(id)
    }

    /// Texts of the next facts waiting for a vector of `model`.
    pub(crate) fn facts_waiting_for_vectors(
        &self,
        model: &str,
        count: i64,
    ) -> Result<Vec<(String, String)>, String> {
        let found = self.execute(
            "MATCH (f:Fact) WHERE f.model IS NULL OR f.model <> $model \
             RETURN f.id, f.text ORDER BY f.id LIMIT $count",
            &Parameters::from([("model", Value::from(model)), ("count", Value::from(count))]),
        )?;
        Ok(found
            .rows()
            .iter()
            .filter_map(|row| {
                let said: String = text(&row[1])?.chars().take(vectors::LONGEST).collect();
                Some((text(&row[0])?, said))
            })
            .collect())
    }

    /// Keeps the vectors `model` made for facts. The facts in `tried` it made none for are
    /// passed over until the model changes.
    pub(crate) fn store_fact_vectors(
        &self,
        model: &str,
        made: &[(String, Vec<f32>)],
        tried: &[String],
    ) -> Result<(), String> {
        if tried.is_empty() {
            return Ok(());
        }
        if let Some((_, first)) = made.first() {
            self.ready_for_vectors(model, first.len())?;
        }
        let rows: Vec<Value> = made
            .iter()
            .map(|(id, vector)| {
                graph::map([
                    ("id", Value::from(id.as_str())),
                    ("vector", graph::vector_value(vector)),
                ])
            })
            .collect();
        let mut tx = self.begin_write()?;
        tx.execute(
            "UNWIND $ids AS id MATCH (f:Fact {id: id}) SET f.model = $model",
            &Parameters::from([
                ("ids", graph::strings(tried)),
                ("model", Value::from(model)),
            ]),
        )
        .map_err(fail)?;
        tx.execute(
            "UNWIND $rows AS row MATCH (f:Fact {id: row.id}) SET f.vector = row.vector",
            &Parameters::from([("rows", Value::List(rows))]),
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)
    }

    fn unabsorbed(&self, mut ids: Vec<String>) -> Result<Vec<String>, String> {
        let absorbed = graph::ids(&self.execute(
            "MATCH (:Fact)-[:ABSORBS]->(a:Fact) WHERE a.id IN $ids RETURN a.id",
            &Parameters::from([("ids", graph::strings(&ids))]),
        )?)?;
        ids.retain(|id| !absorbed.contains(id));
        Ok(ids)
    }

    fn live_facts_by_meaning(&self, model: &str, wanted: &[f32]) -> Result<Vec<String>, String> {
        self.by_meaning(
            "CALL db.index.vector.queryNodes('fact_vectors', $wanted, $count) YIELD node \
             WHERE node.model = $model AND node.valid_to_ms IS NULL RETURN node.id",
            model,
            wanted,
            CANDIDATES,
        )
    }

    pub(crate) fn found_facts(&self, ids: &[String]) -> Result<Vec<FoundFact>, String> {
        let now = now_ms();
        let found = self.execute(
            "MATCH (f:Fact) WHERE f.id IN $ids \
             OPTIONAL MATCH (f)-[:ABOUT]->(e:Entity) \
             OPTIONAL MATCH (f)-[:ABSORBS*0..]->(:Fact)-[:EVIDENCE]->(r:Record) \
             RETURN f.id, f.text, f.valid_from_ms, f.valid_to_ms, f.source, f.created_ms, \
             collect(DISTINCT e.name), collect(DISTINCT r.id), f.ends_ms",
            &Parameters::from([("ids", graph::strings(ids))]),
        )?;
        let listed = |value: &Value| -> Vec<String> {
            let mut listed: Vec<String> = match value {
                Value::List(items) => items.iter().filter_map(text).collect(),
                _ => Vec::new(),
            };
            listed.sort();
            listed
        };
        let facts: Vec<FoundFact> = found
            .rows()
            .iter()
            .filter_map(|row| {
                Some(FoundFact {
                    id: text(&row[0])?,
                    text: text(&row[1])?,
                    valid_from_ms: int(&row[2])?,
                    valid_to_ms: int(&row[3]).or_else(|| int(&row[8]).filter(|ends| *ends <= now)),
                    source: FactSource::named(&text(&row[4])?)?,
                    created_ms: int(&row[5])?,
                    about: listed(&row[6]),
                    evidence: listed(&row[7]),
                })
            })
            .collect();
        Ok(ids
            .iter()
            .filter_map(|id| facts.iter().find(|fact| &fact.id == id).cloned())
            .collect())
    }
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// A number for a new fact or entity.
pub(crate) fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Puts `fact` in memory within `tx` under the number `id`, ending `old` when it replaces it, and
/// gives its number. A fact with the same words as one that has not ended rests on these records
/// too instead, and its number is given.
pub(crate) fn put_in(
    tx: &mut WriteTransaction<'_>,
    id: &str,
    old: Option<&str>,
    fact: &NewFact,
    words: &str,
    vector: Option<(String, Vec<f32>)>,
    created_ms: i64,
) -> Result<String, String> {
    let held = graph::ids(
        &tx.execute(
            "MATCH (r:Record) WHERE r.id IN $ids RETURN r.id",
            &Parameters::from([("ids", graph::strings(&fact.evidence))]),
        )
        .map_err(fail)?,
    )?;
    if let Some(missing) = fact.evidence.iter().find(|id| !held.contains(id)) {
        return Err(format!("record {missing} is not in memory"));
    }
    if let Some(old) = old
        && tx
            .execute(
                "MATCH (f:Fact {id: $id}) RETURN f.id",
                &Parameters::from([("id", old)]),
            )
            .map_err(fail)?
            .rows()
            .is_empty()
    {
        return Err(format!("there is no fact {old}"));
    }
    if old.is_none()
        && let Some(same) = graph::ids(
            &tx.execute(
                concat!(
                    "MATCH (f:Fact {text: $text}) WHERE ",
                    graph::live!(),
                    " RETURN f.id LIMIT 1"
                ),
                &Parameters::from([("text", Value::from(fact.text.as_str())), graph::now()]),
            )
            .map_err(fail)?,
        )?
        .pop()
    {
        let rests_on = graph::ids(
            &tx.execute(
                "MATCH (:Fact {id: $id})-[:EVIDENCE]->(r:Record) RETURN r.id",
                &Parameters::from([("id", same.as_str())]),
            )
            .map_err(fail)?,
        )?;
        let more: Vec<String> = fact
            .evidence
            .iter()
            .filter(|id| !rests_on.contains(id))
            .cloned()
            .collect();
        tx.execute(
            "MATCH (f:Fact {id: $id}), (r:Record) WHERE r.id IN $ids INSERT (f)-[:EVIDENCE]->(r)",
            &Parameters::from([
                ("id", Value::from(same.as_str())),
                ("ids", graph::strings(&more)),
            ]),
        )
        .map_err(fail)?;
        link_entities(tx, &same, fact)?;
        return Ok(same);
    }
    let (model, vector) = match vector {
        Some((model, vector)) => (Value::from(model), graph::vector_value(&vector)),
        None => (Value::Null, Value::Null),
    };
    tx.execute(
        "INSERT (:Fact {id: $id, text: $text, words: $words, vector: $vector, model: $model, \
         valid_from_ms: $from, source: $source, created_ms: $created, style: $style})",
        &Parameters::from([
            ("id", Value::from(id)),
            ("text", Value::from(fact.text.as_str())),
            ("words", Value::from(words)),
            ("vector", vector),
            ("model", model),
            ("from", Value::from(fact.valid_from_ms)),
            ("source", Value::from(fact.source.name())),
            ("created", Value::from(created_ms)),
            ("style", Value::from(fact.style)),
        ]),
    )
    .map_err(fail)?;
    tx.execute(
        "MATCH (f:Fact {id: $id}), (r:Record) WHERE r.id IN $ids INSERT (f)-[:EVIDENCE]->(r)",
        &Parameters::from([
            ("id", Value::from(id)),
            ("ids", graph::strings(&fact.evidence)),
        ]),
    )
    .map_err(fail)?;
    link_entities(tx, id, fact)?;
    if let Some(old) = old {
        tx.execute(
            "MATCH (new:Fact {id: $id}), (old:Fact {id: $old}) \
             INSERT (new)-[:SUPERSEDES]->(old) \
             SET old.valid_to_ms = coalesce(old.valid_to_ms, $from)",
            &Parameters::from([
                ("id", Value::from(id)),
                ("old", Value::from(old)),
                ("from", Value::from(fact.valid_from_ms)),
            ]),
        )
        .map_err(fail)?;
    }
    Ok(id.to_owned())
}

fn link_entities(tx: &mut WriteTransaction<'_>, id: &str, fact: &NewFact) -> Result<(), String> {
    for (naming, entities) in [("ABOUT", &fact.about), ("MENTIONS", &fact.mentions)] {
        for entity in entities {
            let (entity, via) = entity_id(tx, entity)?;
            super::alias::link(tx, naming, id, &entity, via.as_deref())?;
        }
    }
    Ok(())
}

fn entity_id(
    tx: &mut WriteTransaction<'_>,
    entity: &EntityName,
) -> Result<(String, Option<String>), String> {
    let named = Parameters::from([
        ("kind", entity.kind.as_str()),
        ("name", entity.name.as_str()),
    ]);
    let found = tx
        .execute(
            "MATCH (e:Entity {kind: $kind, name: $name}) RETURN e.id LIMIT 1",
            &named,
        )
        .map_err(fail)?;
    if let Some(id) = found.rows().first().and_then(|row| text(&row[0])) {
        return Ok((id, None));
    }
    let found = tx
        .execute(
            "MATCH (a:Alias {name: $name})-[:ALIAS_OF*1..]->(e:Entity {kind: $kind}) \
             RETURN e.id, a.id LIMIT 1",
            &named,
        )
        .map_err(fail)?;
    if let Some((id, alias)) = found
        .rows()
        .first()
        .and_then(|row| Some((text(&row[0])?, text(&row[1])?)))
    {
        return Ok((id, Some(alias)));
    }
    let id = new_id();
    tx.execute(
        "INSERT (:Entity {id: $id, kind: $kind, name: $name})",
        &Parameters::from([
            ("id", id.as_str()),
            ("kind", entity.kind.as_str()),
            ("name", entity.name.as_str()),
        ]),
    )
    .map_err(fail)?;
    Ok((id, None))
}

#[cfg(test)]
#[path = "facts.test.rs"]
mod tests;
