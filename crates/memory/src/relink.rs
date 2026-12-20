//! Facts linked again to what they are about and mention, once extraction learned to name
//! entities it knows and organizations. A link is only ever added, so what tidying joined, split
//! or kept apart stays as it was.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;

use super::Memory;
use super::alias;
use super::facts::EntityName;
use super::facts::entity_id;
use super::graph;
use super::graph::fail;
use super::restyle::OldFact;

/// The entities a fact should also be about or mention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linked {
    pub id: String,
    pub about: Vec<EntityName>,
    pub mentions: Vec<EntityName>,
}

impl Memory {
    /// Up to `count` facts that hold and were not linked again in the round `round`, oldest first.
    pub async fn facts_to_link(
        self: &Arc<Self>,
        round: i64,
        count: u64,
    ) -> Result<Vec<OldFact>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                concat!(
                    "MATCH (f:Fact) WHERE ",
                    graph::live!(),
                    " AND NOT coalesce(f.linked >= $round, false) \
                     RETURN f.id ORDER BY f.id LIMIT $count"
                ),
                &Parameters::from([
                    ("round", Value::from(round)),
                    ("count", graph::count_value(count)),
                    graph::now(),
                ]),
            )?;
            graph.old_facts(&graph::ids(&found)?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Adds the links in `linked` to the facts that still hold, so a fact erased or ended
    /// while the model thought names nothing new, and counts every fact in `read` as linked in
    /// the round `round`, in one write.
    pub async fn link_facts(
        self: &Arc<Self>,
        round: i64,
        read: Vec<String>,
        linked: Vec<Linked>,
    ) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let (graph, _) = memory.writer(&mut state)?;
            let mut tx = graph.begin_write()?;
            let ids: Vec<String> = linked.iter().map(|linked| linked.id.clone()).collect();
            let holding = graph::ids(
                &tx.execute(
                    concat!(
                        "MATCH (f:Fact) WHERE f.id IN $ids AND ",
                        graph::live!(),
                        " RETURN f.id"
                    ),
                    &Parameters::from([("ids", graph::strings(&ids)), graph::now()]),
                )
                .map_err(fail)?,
            )?;
            for Linked {
                id,
                about,
                mentions,
            } in linked.iter().filter(|linked| holding.contains(&linked.id))
            {
                for (naming, entities) in [("ABOUT", about), ("MENTIONS", mentions)] {
                    for entity in entities {
                        let (entity, via) = entity_id(&mut tx, entity)?;
                        alias::link(&mut tx, naming, id, &entity, via.as_deref())?;
                    }
                }
            }
            tx.execute(
                "UNWIND $ids AS id MATCH (f:Fact {id: id}) SET f.linked = $round",
                &Parameters::from([
                    ("ids", graph::strings(&read)),
                    ("round", Value::from(round)),
                ]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(test)]
#[path = "relink.test.rs"]
mod tests;
