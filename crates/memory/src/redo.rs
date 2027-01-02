//! Writes a PC owes the PC that writes the graph. An edit the owner makes on the memory page of a
//! PC that does not write the graph is one: erasing a fact, or splitting a fact or an entity back
//! apart. So is what a PC wrote to its graph that is lost when it takes the writer's graph in its
//! place, after both wrote while cut off from each other: the facts the owner told it, the facts
//! it erased, and the facts and entities the owner split apart. Facts extraction found are left
//! out, since that PC reads their records again. The writes are kept in a file beside the graph
//! until the PC that writes the graph makes them, and every PC then takes them with its graph.

use std::collections::HashMap;
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::PathBuf;

use rhizodb::Parameters;
use rhizodb::Value;
use serde::Deserialize;
use serde::Serialize;

use super::FactSource;
use super::Memory;
use super::NewFact;
use super::State;
use super::facts::EntityName;
use super::facts::put_in;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::int;
use super::graph::text;
use super::raw;

/// A write to make again on the graph of the PC that writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "write", rename_all = "snake_case")]
pub enum Redo {
    /// Puts a fact the owner told under its own number, unless the graph holds it or erased it.
    Put {
        id: String,
        fact: NewFact,
        created_ms: i64,
    },
    /// Erases a fact.
    Erase { id: String },
    /// Takes the fact `id` back out of the fact `keep`, and keeps the two apart, as the owner
    /// split them.
    SplitFact { keep: String, id: String },
    /// Splits the entity `entity` back off the entity `keep`, and keeps the two apart, as the
    /// owner split them.
    SplitEntity { keep: String, entity: String },
    /// Has the fact `id` hold again after its time passed, and never end by time again, as the
    /// owner kept it.
    KeepFact { id: String },
    /// Takes the entity `entity` out of the group named `group`, and keeps it out, as the owner
    /// took it out.
    LeaveGroup { entity: String, group: String },
    /// Splits the group `group` back off the group `keep`, and keeps the two apart, as the owner
    /// split them.
    SplitGroup { keep: String, group: String },
}

impl Redo {
    /// What tells this write from the others, so that taking one write never lets go of
    /// another: what it does with the fact it puts or erases, or the pair it keeps apart.
    pub fn id(&self) -> String {
        match self {
            Self::Put { id, .. } => format!("put:{id}"),
            Self::Erase { id } => format!("erase:{id}"),
            Self::SplitFact { keep, id } => format!("apart:{keep}:{id}"),
            Self::SplitEntity { keep, entity } => format!("apart:{keep}:{entity}"),
            Self::KeepFact { id } => format!("lasting:{id}"),
            Self::LeaveGroup { entity, group } => format!("outside:{entity}:{group}"),
            Self::SplitGroup { keep, group } => format!("groups-apart:{keep}:{group}"),
        }
    }
}

impl Memory {
    /// Up to `count` writes this PC owes the PC that writes the graph.
    pub fn redo_owed(&self, count: usize) -> Result<Vec<Redo>, String> {
        let _state = self.lock();
        let mut owed = self.owed()?;
        owed.truncate(count);
        Ok(owed)
    }

    /// Keeps the writes another PC owes, to make them while this PC writes the graph or to pass
    /// them on to the PC that does. Gives the numbers of the writes kept.
    pub fn take_redo(&self, redo: Vec<Redo>) -> Result<Vec<String>, String> {
        let ids = redo.iter().map(Redo::id).collect();
        let state = self.lock();
        self.owe(redo)?;
        drop(state);
        Ok(ids)
    }

    /// Done once this PC owes the PC that writes the graph a write it did not owe before, to
    /// pass it on without waiting.
    pub async fn owing(&self) {
        self.owes.notified().await;
    }

    /// This PC's copy of the graph, to read what an edit the owner makes here changes, when
    /// another PC writes the graph, so the edit is owed to that PC. `None`
    /// when this PC writes the graph and makes the edit itself.
    pub(crate) fn elsewhere<'a>(&self, state: &'a mut State) -> Result<Option<&'a Graph>, String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        if self.writes(&state.part) {
            return Ok(None);
        }
        self.open(state)?;
        state
            .graph
            .as_ref()
            .map(Some)
            .ok_or_else(|| String::from("the memory graph is not open"))
    }

    /// Lets go of the writes numbered `ids`, which the PC that writes the graph took.
    pub fn drop_redo(&self, ids: &[String]) -> Result<(), String> {
        let _state = self.lock();
        let mut owed = self.owed()?;
        owed.retain(|redo| !ids.contains(&redo.id()));
        self.keep_owed(&owed)
    }

    /// Makes the writes owed here while this PC writes the graph. A fact waits while a record it
    /// rests on is not in the graph yet, and leaves the records the raw record forgot.
    pub(crate) fn redo(&self, state: &mut State) -> Result<(), String> {
        if !self.writes(&state.part) {
            return Ok(());
        }
        let owed = self.owed()?;
        if owed.is_empty() {
            return Ok(());
        }
        let (graph, analyzer) = self.writer(state)?;
        let mut tx = graph.begin_write()?;
        let mut waiting = Vec::new();
        let mut erasing = Vec::new();
        for redo in owed {
            let (id, mut fact, created_ms) = match redo {
                Redo::Erase { id } => {
                    erasing.push(id);
                    continue;
                }
                Redo::SplitFact { keep, id } => {
                    let arriving = waiting.iter().any(|waits| {
                        matches!(waits, Redo::Put { id: put, .. } if *put == keep || *put == id)
                    });
                    if arriving {
                        waiting.push(Redo::SplitFact { keep, id });
                    } else {
                        let mut keeps = graph::ids(
                            &tx.execute(
                                super::absorb::TAKERS,
                                &Parameters::from([("id", id.as_str())]),
                            )
                            .map_err(fail)?,
                        )?;
                        if !keeps.contains(&keep) {
                            keeps.push(keep);
                        }
                        for keep in &keeps {
                            super::absorb::keep_apart(&mut tx, keep, &id)?;
                        }
                    }
                    continue;
                }
                Redo::SplitEntity { keep, entity } => {
                    super::alias::keep_entities_apart(&mut tx, &keep, &entity)?;
                    continue;
                }
                Redo::LeaveGroup { entity, group } => {
                    super::group::leave(&mut tx, &entity, &group)?;
                    continue;
                }
                Redo::SplitGroup { keep, group } => {
                    super::group::keep_groups_apart(&mut tx, &keep, &group)?;
                    continue;
                }
                Redo::KeepFact { id } => {
                    let arriving = waiting
                        .iter()
                        .any(|waits| matches!(waits, Redo::Put { id: put, .. } if *put == id));
                    if arriving {
                        waiting.push(Redo::KeepFact { id });
                    } else {
                        super::absorb::keep_lasting(&mut tx, &id)?;
                    }
                    continue;
                }
                Redo::Put {
                    id,
                    fact,
                    created_ms,
                } => (id, fact, created_ms),
            };
            let known = tx
                .execute(
                    "MATCH (f:Fact {id: $id}) RETURN f.id AS id \
                     UNION MATCH (f:ErasedFact {id: $id}) RETURN f.id AS id",
                    &Parameters::from([("id", id.as_str())]),
                )
                .map_err(fail)?;
            if !known.rows().is_empty() {
                continue;
            }
            let held = graph::ids(
                &tx.execute(
                    "MATCH (r:Record) WHERE r.id IN $ids RETURN r.id",
                    &Parameters::from([("ids", graph::strings(&fact.evidence))]),
                )
                .map_err(fail)?,
            )?;
            let mut arriving = false;
            for missing in fact.evidence.iter().filter(|id| !held.contains(id)) {
                arriving |= !self.forgot(missing)?;
            }
            if arriving {
                waiting.push(Redo::Put {
                    id,
                    fact,
                    created_ms,
                });
                continue;
            }
            fact.evidence = held;
            if fact.evidence.is_empty() {
                continue;
            }
            let words = analyzer.terms(&fact.text).join(" ");
            put_in(&mut tx, &id, None, &fact, &words, None, created_ms)?;
        }
        let erased = graph::erase_facts(&mut tx, &erasing)?;
        tx.commit().map_err(fail)?;
        self.keep_owed(&waiting)?;
        let any = !erased.is_empty();
        self.tell_erased(erased);
        if any {
            self.compacted(state)?;
        }
        Ok(())
    }

    /// Keeps every write of `written`, from the graph this PC is about to give up, so none is
    /// lost when the graph meant for its place never arrives. Gives what was owed before.
    pub(crate) fn owe_all(&self, written: &[Redo]) -> Result<Vec<Redo>, String> {
        let owed = self.owed()?;
        let (all, _) = merged(owed.clone(), written.to_vec());
        self.keep_owed(&all)?;
        Ok(owed)
    }

    /// Keeps `owed` and the writes of `before`, from the graph this PC just gave up, that the
    /// graph now in its place lacks.
    pub(crate) fn owe_lacking(
        &self,
        owed: Vec<Redo>,
        before: Vec<Redo>,
        graph: &Graph,
    ) -> Result<(), String> {
        let ids: Vec<String> = before
            .iter()
            .filter_map(|redo| match redo {
                Redo::Put { id, .. } | Redo::Erase { id } => Some(id.clone()),
                _ => None,
            })
            .collect();
        let found = |label: &str| {
            graph
                .execute(
                    &format!("MATCH (f:{label}) WHERE f.id IN $ids RETURN f.id"),
                    &Parameters::from([("ids", graph::strings(&ids))]),
                )
                .and_then(|found| graph::ids(&found))
        };
        let held = found("Fact")?;
        let erased = found("ErasedFact")?;
        let apart = graph.apart()?;
        self.owe_beside(
            owed,
            before
                .into_iter()
                .filter(|redo| match redo {
                    Redo::Put { id, .. } => !held.contains(id) && !erased.contains(id),
                    Redo::Erase { id } => held.contains(id),
                    Redo::SplitFact { .. }
                    | Redo::SplitEntity { .. }
                    | Redo::KeepFact { .. }
                    | Redo::LeaveGroup { .. }
                    | Redo::SplitGroup { .. } => !apart.contains(&redo.id()),
                })
                .collect(),
        )
    }

    fn forgot(&self, id: &str) -> Result<bool, String> {
        let read = |error: rusqlite::Error| format!("the raw record: {error}");
        for (_, year) in raw::years(&self.config.record).map_err(read)? {
            if raw::forgot(&year, id).map_err(read)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn owe(&self, redo: Vec<Redo>) -> Result<(), String> {
        if redo.is_empty() {
            return Ok(());
        }
        self.owe_beside(self.owed()?, redo)
    }

    fn owe_beside(&self, owed: Vec<Redo>, redo: Vec<Redo>) -> Result<(), String> {
        let (owed, new) = merged(owed, redo);
        self.keep_owed(&owed)?;
        if new {
            self.owes.notify_one();
            self.wake_fill.notify_one();
        }
        Ok(())
    }

    fn owed(&self) -> Result<Vec<Redo>, String> {
        let file = self.redo_file();
        match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("{}: {error}", file.display())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(format!("{}: {error}", file.display())),
        }
    }

    fn keep_owed(&self, owed: &[Redo]) -> Result<(), String> {
        let file = self.redo_file();
        let io = |error: std::io::Error| format!("{}: {error}", file.display());
        if owed.is_empty() {
            return match std::fs::remove_file(&file) {
                Err(error) if error.kind() != ErrorKind::NotFound => Err(io(error)),
                _ => Ok(()),
            };
        }
        let bytes = serde_json::to_vec(owed).map_err(|error| error.to_string())?;
        let mut writing = file.clone().into_os_string();
        writing.push(".new");
        std::fs::write(&writing, bytes).map_err(io)?;
        std::fs::rename(&writing, &file).map_err(io)
    }

    fn redo_file(&self) -> PathBuf {
        let mut file = self.config.graph.clone().into_os_string();
        file.push(".redo");
        PathBuf::from(file)
    }
}

fn merged(mut owed: Vec<Redo>, redo: Vec<Redo>) -> (Vec<Redo>, bool) {
    let mut new = false;
    for redo in redo {
        if let Redo::Erase { id } = &redo {
            owed.retain(|known| !matches!(known, Redo::Put { id: put, .. } if put == id));
        }
        let id = redo.id();
        if !owed.iter().any(|known| known.id() == id) {
            owed.push(redo);
            new = true;
        }
    }
    (owed, new)
}

impl Graph {
    /// What this graph wrote that a graph put in its place may lack: the facts the owner told it
    /// that have not ended, and the facts it erased.
    pub(crate) fn written(&self) -> Result<Vec<Redo>, String> {
        let told = Parameters::from([("source", FactSource::Told.name())]);
        let facts = self.execute(
            "MATCH (f:Fact {source: $source}) WHERE f.valid_to_ms IS NULL \
             OPTIONAL MATCH (f)-[:EVIDENCE]->(r:Record) \
             RETURN f.id, f.text, f.valid_from_ms, f.created_ms, collect(DISTINCT r.id), \
             coalesce(f.style, 0)",
            &told,
        )?;
        let mut entities: HashMap<(String, &str), Vec<EntityName>> = HashMap::new();
        for link in ["ABOUT", "MENTIONS"] {
            let found = self.execute(
                &format!(
                    "MATCH (f:Fact {{source: $source}})-[:{link}]->(e:Entity) \
                     RETURN f.id, e.kind, e.name"
                ),
                &told,
            )?;
            for row in found.rows() {
                if let (Some(id), Some(kind), Some(name)) =
                    (text(&row[0]), text(&row[1]), text(&row[2]))
                {
                    entities
                        .entry((id, link))
                        .or_default()
                        .push(EntityName { kind, name });
                }
            }
        }
        let mut written: Vec<Redo> = facts
            .rows()
            .iter()
            .filter_map(|row| {
                let id = text(&row[0])?;
                let evidence = match &row[4] {
                    Value::List(ids) => ids.iter().filter_map(text).collect(),
                    _ => Vec::new(),
                };
                let mut linked = |link| entities.remove(&(id.clone(), link)).unwrap_or_default();
                let fact = NewFact {
                    text: text(&row[1])?,
                    valid_from_ms: int(&row[2])?,
                    source: FactSource::Told,
                    about: linked("ABOUT"),
                    mentions: linked("MENTIONS"),
                    evidence,
                    style: int(&row[5])?,
                };
                Some(Redo::Put {
                    created_ms: int(&row[3])?,
                    id,
                    fact,
                })
            })
            .collect();
        let erased = self.execute("MATCH (e:ErasedFact) RETURN e.id", &Parameters::new())?;
        written.extend(
            graph::ids(&erased)?
                .into_iter()
                .map(|id| Redo::Erase { id }),
        );
        written.extend(self.splits()?);
        Ok(written)
    }

    fn splits(&self) -> Result<Vec<Redo>, String> {
        let pairs = |query: &str| -> Result<Vec<(String, String)>, String> {
            Ok(self
                .execute(query, &Parameters::new())?
                .rows()
                .iter()
                .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
                .collect())
        };
        let facts = pairs("MATCH (k:Fact)-[:APART]->(a:Fact) RETURN k.id, a.id")?;
        let entities = pairs("MATCH (p:Apart) RETURN p.a, p.b")?;
        let outside = pairs("MATCH (o:Outside) RETURN o.entity, o.name")?;
        let groups = pairs("MATCH (p:GroupApart) RETURN p.a, p.b")?;
        let lasting = graph::ids(&self.execute(
            "MATCH (f:Fact) WHERE f.lasting = true RETURN f.id",
            &Parameters::new(),
        )?)?;
        Ok(facts
            .into_iter()
            .map(|(keep, id)| Redo::SplitFact { keep, id })
            .chain(
                entities
                    .into_iter()
                    .map(|(keep, entity)| Redo::SplitEntity { keep, entity }),
            )
            .chain(lasting.into_iter().map(|id| Redo::KeepFact { id }))
            .chain(
                outside
                    .into_iter()
                    .map(|(entity, group)| Redo::LeaveGroup { entity, group }),
            )
            .chain(
                groups
                    .into_iter()
                    .map(|(keep, group)| Redo::SplitGroup { keep, group }),
            )
            .collect())
    }

    fn apart(&self) -> Result<HashSet<String>, String> {
        Ok(self.splits()?.iter().map(Redo::id).collect())
    }
}
