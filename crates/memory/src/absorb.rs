//! Facts that say the same thing, taken into one, and facts a newer one changed, ended. The fact
//! kept absorbs the others: they end, and it shows them and rests on their records too, which
//! are read through what it absorbed and never copied. A fact tidying ended is replaced as
//! extraction replaces one, with a link that says tidying made it. Splitting one off undoes
//! exactly either, so a wrong tidy costs nothing to take back, and the two are kept apart from
//! then on. Facts carry in `tidied` the round of tidying that last compared them with their
//! neighbors.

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
    /// neighbors in the tidying round `round`.
    pub async fn untidied_fact(self: &Arc<Self>, round: i64) -> Result<Option<FoundFact>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(None);
            };
            let found = graph.execute(
                "MATCH (f:Fact) WHERE f.valid_to_ms IS NULL \
                 AND NOT coalesce(f.tidied = $round, false) \
                 RETURN f.id ORDER BY f.created_ms, f.id LIMIT 1",
                &Parameters::from([("round", round)]),
            )?;
            Ok(graph.found_facts(&graph::ids(&found)?)?.pop())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The pairs among the facts `ids` that tidying must never merge or end one for the other:
    /// the owner split them apart, or split apart facts they absorbed.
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

    /// Has each fact kept in `merges` absorb the facts listed with it, ends each older fact in
    /// `changes` for the newer one that changed it, and marks every fact in `tidied` as compared
    /// in the tidying round `round`, all in one write. Every fact named must still hold, and an
    /// older fact must not have become true after the newer one. A newer fact that replaced
    /// another already ends none, so a fact replaces one at most.
    pub async fn tidy_facts(
        self: &Arc<Self>,
        round: i64,
        tidied: Vec<String>,
        merges: Vec<(String, Vec<String>)>,
        changes: Vec<(String, String)>,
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
            for (newer, older) in &changes {
                end(&mut tx, newer, older)?;
            }
            tx.execute(
                "UNWIND $ids AS id MATCH (f:Fact {id: id}) SET f.tidied = $round",
                &Parameters::from([
                    ("ids", graph::strings(&tidied)),
                    ("round", Value::from(round)),
                ]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Takes the fact `id` back out of the fact that absorbed it, or that tidying ended it for:
    /// it holds again, with what it absorbed itself. Says whether there was one. On a PC that
    /// does not write the graph, the split goes to the PC that does, and comes back with its
    /// graph.
    pub fn split_fact(&self, id: &str) -> Result<bool, String> {
        let mut state = self.lock();
        if let Some(copy) = self.elsewhere(&mut state)? {
            let keep = graph::ids(&copy.execute(TAKERS, &Parameters::from([("id", id)]))?)?;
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
            &tx.execute(TAKERS, &Parameters::from([("id", id)]))
                .map_err(fail)?,
        )?;
        for keep in &keep {
            keep_apart(&mut tx, keep, id)?;
        }
        tx.commit().map_err(fail)?;
        Ok(!keep.is_empty())
    }
}

/// The facts that took the fact `$id` in: the one that absorbed it, or the one tidying ended it
/// for.
pub(crate) const TAKERS: &str = "MATCH (k:Fact)-[:ABSORBS]->(:Fact {id: $id}) RETURN k.id \
     UNION MATCH (k:Fact)-[link:SUPERSEDES]->(:Fact {id: $id}) WHERE link.tidying = true \
     RETURN k.id";

/// Takes the fact `id` back out of the fact `keep` if `keep` absorbed it or tidying ended it for
/// `keep`, and keeps the two apart from then on.
pub(crate) fn keep_apart(
    tx: &mut WriteTransaction<'_>,
    keep: &str,
    id: &str,
) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("id", id)]);
    for query in [
        "MATCH (k:Fact {id: $keep})-[link:ABSORBS]->(a:Fact {id: $id}) \
         DELETE link SET a.valid_to_ms = NULL, a.tidied = k.tidied",
        "MATCH (k:Fact {id: $keep})-[link:SUPERSEDES]->(a:Fact {id: $id}) \
         WHERE link.tidying = true \
         DELETE link SET a.valid_to_ms = NULL, a.tidied = k.tidied",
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

fn end(tx: &mut WriteTransaction<'_>, newer: &str, older: &str) -> Result<(), String> {
    let pair = Parameters::from([("newer", Value::from(newer)), ("older", Value::from(older))]);
    let found = tx
        .execute(
            "MATCH (n:Fact {id: $newer}), (o:Fact {id: $older}) \
             WHERE n.valid_to_ms IS NULL AND o.valid_to_ms IS NULL \
             AND o.valid_from_ms <= n.valid_from_ms \
             RETURN EXISTS { MATCH (n)-[:SUPERSEDES]->(:Fact) }",
            &pair,
        )
        .map_err(fail)?;
    let Some(replaced) = found.rows().first() else {
        return Err(format!("fact {newer} cannot end fact {older}"));
    };
    if newer == older {
        return Err(format!("fact {newer} cannot end itself"));
    }
    if replaced[0] == Value::from(true) {
        return Ok(());
    }
    tx.execute(
        "MATCH (n:Fact {id: $newer}), (o:Fact {id: $older}) \
         INSERT (n)-[:SUPERSEDES {tidying: true}]->(o) SET o.valid_to_ms = n.valid_from_ms",
        &pair,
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
