//! Facts that say the same thing, taken into one. The fact kept absorbs the others: they end,
//! and it shows them and rests on their records too, which are read through what it absorbed and
//! never copied. Splitting one off undoes exactly that, so a wrong merge costs nothing to take
//! back, and the two are kept apart from then on. Facts still to be compared with their
//! neighbors carry no `tidied` mark.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::Redo;
use super::facts::FoundFact;
use super::facts::now_ms;
use super::graph;
use super::graph::fail;

impl Memory {
    /// The fact still holding that was learned first and is not yet compared with its
    /// neighbors.
    pub async fn untidied_fact(self: &Arc<Self>) -> Result<Option<FoundFact>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(None);
            };
            let found = graph.execute(
                "MATCH (f:Fact) WHERE f.valid_to_ms IS NULL AND f.tidied IS NULL \
                 RETURN f.id ORDER BY f.created_ms, f.id LIMIT 1",
                &Parameters::new(),
            )?;
            Ok(graph.found_facts(&graph::ids(&found)?)?.pop())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The pairs among the facts `ids` that must never be merged: the owner split them apart, or
    /// split apart facts they absorbed.
    pub async fn kept_apart(
        self: &Arc<Self>,
        ids: Vec<String>,
    ) -> Result<Vec<(String, String)>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                "MATCH (a:Fact)-[:ABSORBS*0..]->(:Fact)-[:APART]-(:Fact)<-[:ABSORBS*0..]-(b:Fact) \
                 WHERE a.id IN $ids AND b.id IN $ids AND a.id < b.id \
                 RETURN DISTINCT a.id, b.id",
                &Parameters::from([("ids", graph::strings(&ids))]),
            )?;
            Ok(found
                .rows()
                .iter()
                .filter_map(|row| Some((graph::text(&row[0])?, graph::text(&row[1])?)))
                .collect())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Has each fact kept in `merges` absorb the facts listed with it, and marks every fact in
    /// `tidied` as compared, in one write. All must still hold, and the absorbed facts end.
    pub async fn absorb_facts(
        self: &Arc<Self>,
        tidied: Vec<String>,
        merges: Vec<(String, Vec<String>)>,
    ) -> Result<(), String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let graph = memory.writable(&mut state)?;
            let mut tx = graph.begin_write()?;
            let at = now_ms();
            for (keep, absorbed) in &merges {
                for id in absorbed {
                    absorb(&mut tx, keep, id, at)?;
                }
            }
            tx.execute(
                "UNWIND $ids AS id MATCH (f:Fact {id: id}) SET f.tidied = true",
                &Parameters::from([("ids", graph::strings(&tidied))]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Takes the absorbed fact `id` back out of the fact that absorbed it: it holds again, with
    /// what it absorbed itself. Says whether `id` was absorbed. On a PC that does not write the
    /// graph, the split goes to the PC that does, and comes back with its graph.
    pub fn split_fact(&self, id: &str) -> Result<bool, String> {
        let mut state = self.lock();
        if let Some(copy) = self.elsewhere(&mut state)? {
            let keep = graph::ids(&copy.execute(
                "MATCH (k:Fact)-[:ABSORBS]->(:Fact {id: $id}) RETURN k.id",
                &Parameters::from([("id", id)]),
            )?)?;
            let split = !keep.is_empty();
            self.owe(
                keep.into_iter()
                    .map(|keep| Redo::SplitFact {
                        keep,
                        id: id.to_owned(),
                    })
                    .collect(),
            )?;
            return Ok(split);
        }
        let graph = self.writable(&mut state)?;
        let mut tx = graph.begin_write()?;
        let keep = graph::ids(
            &tx.execute(
                "MATCH (k:Fact)-[:ABSORBS]->(:Fact {id: $id}) RETURN k.id",
                &Parameters::from([("id", id)]),
            )
            .map_err(fail)?,
        )?;
        for keep in &keep {
            keep_apart(&mut tx, keep, id)?;
        }
        tx.commit().map_err(fail)?;
        Ok(!keep.is_empty())
    }
}

/// Takes the fact `id` back out of the fact `keep` if `keep` absorbed it, and keeps the two apart
/// from then on.
pub(crate) fn keep_apart(
    tx: &mut WriteTransaction<'_>,
    keep: &str,
    id: &str,
) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("id", id)]);
    for query in [
        "MATCH (k:Fact {id: $keep})-[link:ABSORBS]->(a:Fact {id: $id}) \
         DELETE link SET a.valid_to_ms = NULL, a.tidied = true",
        "MATCH (k:Fact {id: $keep}), (a:Fact {id: $id}) \
         WHERE NOT EXISTS { MATCH (k)-[:APART]->(a) } INSERT (k)-[:APART]->(a)",
    ] {
        tx.execute(query, &pair).map_err(fail)?;
    }
    Ok(())
}

fn absorb(tx: &mut WriteTransaction<'_>, keep: &str, id: &str, at: i64) -> Result<(), String> {
    let pair = Parameters::from([("keep", Value::from(keep)), ("id", Value::from(id))]);
    let holding = graph::ids(
        &tx.execute(
            "MATCH (f:Fact) WHERE f.id IN [$keep, $id] AND f.valid_to_ms IS NULL RETURN f.id",
            &pair,
        )
        .map_err(fail)?,
    )?;
    if keep == id || holding.len() != 2 {
        return Err(format!("fact {keep} cannot absorb fact {id}"));
    }
    tx.execute(
        "MATCH (k:Fact {id: $keep}), (a:Fact {id: $id}) \
         INSERT (k)-[:ABSORBS]->(a) SET a.valid_to_ms = $at",
        &Parameters::from([
            ("keep", Value::from(keep)),
            ("id", Value::from(id)),
            ("at", Value::from(at)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

/// The facts `ids` with every fact they absorbed, and every fact those absorbed, and so on.
pub(crate) fn with_absorbed(
    tx: &mut WriteTransaction<'_>,
    ids: &[String],
) -> Result<Vec<String>, String> {
    let mut all = ids.to_vec();
    let mut next = ids.to_vec();
    while !next.is_empty() {
        next = graph::ids(
            &tx.execute(
                "MATCH (f:Fact)-[:ABSORBS]->(a:Fact) WHERE f.id IN $ids RETURN a.id",
                &Parameters::from([("ids", graph::strings(&next))]),
            )
            .map_err(fail)?,
        )?;
        next.retain(|id| !all.contains(id));
        all.extend(next.iter().cloned());
    }
    Ok(all)
}

#[cfg(test)]
#[path = "absorb.test.rs"]
mod tests;
