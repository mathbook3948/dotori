//! People, places and things that belong together, such as the owner's family or a team at
//! work, gathered under a group named the way the owner calls them. Tidying puts an entity in a
//! group, which changes no fact, and the owner can take it back out. An entity taken out of a
//! group is kept out of it from then on, by its id and the group's name, so a group that empties
//! and comes back keeps it out too. A group with no entity left in it is gone.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::Redo;
use super::graph;
use super::graph::fail;

const MOST_GROUPS: i64 = 50;

const NOW: &str = "MATCH (e:Entity {id: $id}) RETURN e.id \
     UNION MATCH (:Alias {entity: $id})-[:ALIAS_OF*1..]->(e:Entity) RETURN e.id";

impl Memory {
    /// The names of the groups, in name order.
    pub async fn group_names(self: &Arc<Self>) -> Result<Vec<String>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            graph::ids(&graph.execute(
                "MATCH (g:Group) RETURN g.name ORDER BY g.name LIMIT $count",
                &Parameters::from([("count", Value::from(MOST_GROUPS))]),
            )?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Takes the entity `entity` out of the group named `name`, and keeps it out from then on.
    /// Says whether it was in the group. On a PC that does not write the graph, this goes to the
    /// PC that does, and comes back with its graph.
    pub fn leave_group(&self, entity: &str, name: &str) -> Result<bool, String> {
        let mut state = self.lock();
        let pair = Parameters::from([("id", entity), ("name", name)]);
        if let Some(copy) = self.elsewhere(&mut state)? {
            let held = !copy.execute(IN_GROUP, &pair)?.rows().is_empty();
            if held {
                self.owe(vec![Redo::LeaveGroup {
                    entity: entity.to_owned(),
                    group: name.to_owned(),
                }])?;
            }
            return Ok(held);
        }
        let graph = self.writable(&mut state)?;
        let mut tx = graph.begin_write()?;
        let held = leave(&mut tx, entity, name)?;
        tx.commit().map_err(fail)?;
        Ok(held)
    }
}

const IN_GROUP: &str =
    "MATCH (:Entity {id: $id})-[:IN_GROUP]->(g:Group {name: $name}) RETURN g.name";

/// Puts the entity `id`, or the entity it was joined into, in the group named `name`, made if
/// there is none, unless the owner took it out of that group.
pub(crate) fn enter(tx: &mut WriteTransaction<'_>, id: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(());
    }
    let Some(entity) = graph::ids(
        &tx.execute(NOW, &Parameters::from([("id", id)]))
            .map_err(fail)?,
    )?
    .into_iter()
    .next() else {
        return Ok(());
    };
    let pair = Parameters::from([
        ("id", Value::from(entity.as_str())),
        ("name", Value::from(name)),
        ("group", Value::from(super::facts::new_id())),
    ]);
    let out = tx
        .execute(
            "MATCH (o:Outside {name: $name}) WHERE o.entity = $id \
             OR EXISTS { MATCH (:Alias {entity: o.entity})-[:ALIAS_OF*1..]->(:Entity {id: $id}) } \
             RETURN o.entity",
            &pair,
        )
        .map_err(fail)?;
    if !out.rows().is_empty() {
        return Ok(());
    }
    for query in [
        "OPTIONAL MATCH (g:Group {name: $name}) WITH count(g) AS held WHERE held = 0 \
         INSERT (:Group {id: $group, name: $name})",
        "MATCH (e:Entity {id: $id}), (g:Group {name: $name}) \
         WHERE NOT EXISTS { MATCH (e)-[:IN_GROUP]->(g) } INSERT (e)-[:IN_GROUP]->(g)",
    ] {
        tx.execute(query, &pair).map_err(fail)?;
    }
    Ok(())
}

/// Takes the entity `id` out of the group named `name` and keeps it out. Says whether it was in.
pub(crate) fn leave(tx: &mut WriteTransaction<'_>, id: &str, name: &str) -> Result<bool, String> {
    let entity = graph::ids(
        &tx.execute(NOW, &Parameters::from([("id", id)]))
            .map_err(fail)?,
    )?
    .into_iter()
    .next()
    .unwrap_or_else(|| id.to_owned());
    let pair = Parameters::from([("id", entity.as_str()), ("name", name)]);
    let held = !tx.execute(IN_GROUP, &pair).map_err(fail)?.rows().is_empty();
    for query in [
        "MATCH (:Entity {id: $id})-[l:IN_GROUP]->(:Group {name: $name}) DELETE l",
        "OPTIONAL MATCH (o:Outside {entity: $id, name: $name}) WITH count(o) AS held \
         WHERE held = 0 INSERT (:Outside {entity: $id, name: $name})",
    ] {
        tx.execute(query, &pair).map_err(fail)?;
    }
    graph::erase_orphans(tx)?;
    Ok(held)
}

/// Has the entity `keep` take the groups of the entity `other`, which it is taking in.
pub(crate) fn take_groups(
    tx: &mut WriteTransaction<'_>,
    keep: &str,
    other: &str,
) -> Result<(), String> {
    let names = graph::ids(
        &tx.execute(
            "MATCH (:Entity {id: $other})-[:IN_GROUP]->(g:Group) RETURN g.name",
            &Parameters::from([("other", other)]),
        )
        .map_err(fail)?,
    )?;
    for name in names {
        enter(tx, keep, &name)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "group.test.rs"]
mod tests;
