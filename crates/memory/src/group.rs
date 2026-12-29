//! People, places and things that belong together, such as the owner's family or a team at
//! work, gathered under a group named the way the owner calls them. Tidying puts an entity in a
//! group, which changes no fact, and the owner can take it back out. An entity taken out of a
//! group is kept out of it from then on, by its id and the group's name, so a group that empties
//! and comes back keeps it out too, until the owner puts it back. A group with no entity left in
//! it is gone.
//!
//! Two groups that are one under two names, such as "가족" and "우리 가족", are joined like
//! entities: the group kept takes the other's members, and the other's name becomes its other
//! name, so tidying that later names it puts entities in the group kept. Each member the kept
//! group took carries the name it came by, and the other's own names hang under its name, so
//! splitting any name off, in any order, gives back exactly the members that came by it, and
//! the two are kept apart from then on, by the ids the two had.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::Redo;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::text;

const MOST_GROUPS: i64 = 50;
const MEMBERS_SHOWN: i64 = 4;
const MOST_COMPARED: i64 = 20;
const MIN_WORD: usize = 2;

/// A group as tidying shows it: its names and a few of its members.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupCard {
    pub id: String,
    pub name: String,
    /// Its other names, from groups it took in.
    pub names: Vec<String>,
    pub members: Vec<String>,
}

const NOW: &str = "MATCH (e:Entity {id: $id}) RETURN e.id \
     UNION MATCH (:Alias {entity: $id})-[:ALIAS_OF*1..]->(e:Entity) RETURN e.id";

impl Memory {
    /// The names of the groups near an entity named `names`, a few at most: those whose members
    /// the facts `facts` name, most named first, then those with a name that holds a word of
    /// `names`, whatever the case. Tidying finds those facts by meaning, so an entity is shown
    /// the groups near it however many groups there are.
    pub async fn group_names_near(
        self: &Arc<Self>,
        facts: Vec<String>,
        names: Vec<String>,
    ) -> Result<Vec<String>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let parameters = Parameters::from([
                ("facts", graph::strings(&facts)),
                ("words", graph::strings(&words_in(names))),
                ("except", Value::from("")),
                ("count", Value::from(MOST_GROUPS)),
            ]);
            let named = graph::ids(&graph.execute(
                "MATCH (f:Fact)-->(:Entity)-[:IN_GROUP]->(g:Group) WHERE f.id IN $facts \
                 WITH g.id AS id, count(DISTINCT f) AS named \
                 ORDER BY named DESC, id LIMIT $count RETURN id",
                &parameters,
            )?)?;
            let ids = joined(named, worded(graph, &parameters)?, MOST_GROUPS);
            graph::ids(&graph.execute(
                "UNWIND $ids AS id MATCH (g:Group {id: id}) RETURN g.name",
                &Parameters::from([("ids", graph::strings(&ids))]),
            )?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The group made first that is not yet compared with the others in the tidying round
    /// `round`.
    pub async fn untidied_group(self: &Arc<Self>, round: i64) -> Result<Option<GroupCard>, String> {
        self.group_cards(
            "MATCH (g:Group) WHERE NOT coalesce(g.tidied = $round, false) \
             RETURN g.id ORDER BY g.id LIMIT 1",
            Parameters::from([("round", Value::from(round))]),
        )
        .await
        .map(|mut cards| cards.pop())
    }

    /// The groups that could be `except` under another name, a few at most: first those that
    /// share members with it, most shared first, then those whose members the facts `facts`
    /// name, most named first, then those with a name that holds a word of its names, whatever
    /// the case. Tidying finds those facts by meaning, so like groups meet however many groups
    /// there are.
    pub async fn groups_near(
        self: &Arc<Self>,
        except: String,
        facts: Vec<String>,
    ) -> Result<Vec<GroupCard>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let words = words_in(
                group_card(graph, &except)?
                    .map(|card| std::iter::once(card.name).chain(card.names).collect())
                    .unwrap_or_else(Vec::new),
            );
            let parameters = Parameters::from([
                ("words", graph::strings(&words)),
                ("except", Value::from(except)),
                ("facts", graph::strings(&facts)),
                ("count", Value::from(MOST_COMPARED)),
            ]);
            let near = graph::ids(&graph.execute(
                "MATCH (:Group {id: $except})<-[:IN_GROUP]-(:Entity)-[:IN_GROUP]->(g:Group) \
                 WHERE g.id <> $except \
                 WITH g.id AS id, count(*) AS shared ORDER BY shared DESC, id LIMIT $count \
                 RETURN id",
                &parameters,
            )?)?;
            let named = graph::ids(&graph.execute(
                "MATCH (f:Fact)-->(:Entity)-[:IN_GROUP]->(g:Group) \
                 WHERE f.id IN $facts AND g.id <> $except \
                 WITH g.id AS id, count(DISTINCT f) AS named ORDER BY named DESC, id \
                 LIMIT $count RETURN id",
                &parameters,
            )?)?;
            let near = joined(
                joined(near, named, MOST_COMPARED),
                worded(graph, &parameters)?,
                MOST_COMPARED,
            );
            near.iter()
                .filter_map(|id| group_card(graph, id).transpose())
                .collect()
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn group_cards(
        self: &Arc<Self>,
        query: &'static str,
        parameters: Parameters,
    ) -> Result<Vec<GroupCard>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            graph::ids(&graph.execute(query, &parameters)?)?
                .iter()
                .filter_map(|id| group_card(graph, id).transpose())
                .collect()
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

fn now(tx: &mut WriteTransaction<'_>, id: &str) -> Result<Option<String>, String> {
    Ok(graph::ids(
        &tx.execute(NOW, &Parameters::from([("id", id)]))
            .map_err(fail)?,
    )?
    .into_iter()
    .next())
}

fn kept_out(tx: &mut WriteTransaction<'_>, entity: &str, names: &[&str]) -> Result<bool, String> {
    let names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    let out = tx
        .execute(
            "MATCH (o:Outside) WHERE o.name IN $names AND (o.entity = $id \
             OR EXISTS { MATCH (:Alias {entity: o.entity})-[:ALIAS_OF*1..]->(:Entity {id: $id}) }) \
             RETURN o.entity",
            &Parameters::from([
                ("id", Value::from(entity)),
                ("names", graph::strings(&names)),
            ]),
        )
        .map_err(fail)?;
    Ok(!out.rows().is_empty())
}

fn tie(
    tx: &mut WriteTransaction<'_>,
    entity: &str,
    group: &str,
    via: Option<&str>,
) -> Result<(), String> {
    let query = if via.is_some() {
        "MATCH (e:Entity {id: $id}), (g:Group {id: $group}) \
         WHERE NOT EXISTS { MATCH (e)-[:IN_GROUP]->(g) } INSERT (e)-[:IN_GROUP {via: $via}]->(g)"
    } else {
        "MATCH (e:Entity {id: $id}), (g:Group {id: $group}) \
         WHERE NOT EXISTS { MATCH (e)-[:IN_GROUP]->(g) } INSERT (e)-[:IN_GROUP]->(g)"
    };
    tx.execute(
        query,
        &Parameters::from([
            ("id", Value::from(entity)),
            ("group", Value::from(group)),
            ("via", via.map_or(Value::Null, Value::from)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

/// Puts the entity `id`, or the entity it was joined into, in the group named `name`, made if
/// there is none, unless the owner took it out of that group. A name another group took in
/// puts it in that group, by that name.
pub(crate) fn enter(tx: &mut WriteTransaction<'_>, id: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(());
    }
    let Some(entity) = now(tx, id)? else {
        return Ok(());
    };
    let named = Parameters::from([("name", name)]);
    let found = tx
        .execute(
            "MATCH (g:Group {name: $name}) RETURN g.id, g.name, 0 AS far \
             UNION MATCH (:GroupName {name: $name})-[:NAME_OF*1..]->(g:Group) \
             RETURN g.id, g.name, 1 AS far",
            &named,
        )
        .map_err(fail)?;
    let mut groups: Vec<(String, String, i64)> = found
        .rows()
        .iter()
        .filter_map(|row| Some((text(&row[0])?, text(&row[1])?, graph::int(&row[2])?)))
        .collect();
    groups.sort_by_key(|(_, _, far)| *far);
    let (group, held) = match groups.into_iter().next() {
        Some((group, held, _)) => (group, held),
        None => {
            let group = super::facts::new_id();
            tx.execute(
                "INSERT (:Group {id: $group, name: $name})",
                &Parameters::from([("group", group.as_str()), ("name", name)]),
            )
            .map_err(fail)?;
            (group, name.to_owned())
        }
    };
    if kept_out(tx, &entity, &[name, held.as_str()])? {
        return Ok(());
    }
    tie(tx, &entity, &group, (held != name).then_some(name))
}

/// Puts the entity `entity` in the group `group` on the owner's word, which also ends keeping
/// it out of that group.
pub(crate) fn let_in(
    tx: &mut WriteTransaction<'_>,
    entity: &str,
    group: &str,
) -> Result<(), String> {
    let names = graph::ids(
        &tx.execute(
            "MATCH (g:Group {id: $group}) RETURN g.name AS name \
             UNION MATCH (n:GroupName)-[:NAME_OF*1..]->(:Group {id: $group}) \
             RETURN n.name AS name",
            &Parameters::from([("group", group)]),
        )
        .map_err(fail)?,
    )?;
    tx.execute(
        "MATCH (o:Outside) WHERE o.name IN $names AND (o.entity = $id \
         OR EXISTS { MATCH (:Alias {entity: o.entity})-[:ALIAS_OF*1..]->(:Entity {id: $id}) }) \
         DELETE o",
        &Parameters::from([
            ("id", Value::from(entity)),
            ("names", graph::strings(&names)),
        ]),
    )
    .map_err(fail)?;
    tie(tx, entity, group, None)
}

/// Takes the entity `id` out of the group named `name` and keeps it out. Says whether it was in.
pub(crate) fn leave(tx: &mut WriteTransaction<'_>, id: &str, name: &str) -> Result<bool, String> {
    let entity = now(tx, id)?.unwrap_or_else(|| id.to_owned());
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

fn words_in(names: Vec<String>) -> Vec<String> {
    names
        .iter()
        .flat_map(|name| name.split_whitespace())
        .filter(|word| word.chars().count() >= MIN_WORD)
        .map(str::to_lowercase)
        .collect()
}

fn worded(graph: &Graph, parameters: &Parameters) -> Result<Vec<String>, String> {
    let mut ids = graph::ids(&graph.execute(
        "UNWIND $words AS word MATCH (g:Group) \
         WHERE g.id <> $except AND toLower(g.name) CONTAINS word RETURN g.id \
         UNION UNWIND $words AS word MATCH (n:GroupName)-[:NAME_OF*1..]->(g:Group) \
         WHERE g.id <> $except AND toLower(n.name) CONTAINS word RETURN g.id",
        parameters,
    )?)?;
    ids.sort();
    Ok(ids)
}

fn joined(mut first: Vec<String>, then: Vec<String>, most: i64) -> Vec<String> {
    for id in then {
        if !first.contains(&id) {
            first.push(id);
        }
    }
    first.truncate(usize::try_from(most).unwrap_or(usize::MAX));
    first
}

fn group_card(graph: &Graph, id: &str) -> Result<Option<GroupCard>, String> {
    let one = Parameters::from([
        ("id", Value::from(id)),
        ("count", Value::from(MEMBERS_SHOWN)),
    ]);
    let found = graph.execute("MATCH (g:Group {id: $id}) RETURN g.name", &one)?;
    let Some(name) = found.rows().first().and_then(|row| text(&row[0])) else {
        return Ok(None);
    };
    let mut names = graph::ids(&graph.execute(
        "MATCH (n:GroupName)-[:NAME_OF*1..]->(:Group {id: $id}) RETURN n.name",
        &one,
    )?)?;
    names.sort();
    let members = graph::ids(&graph.execute(
        "MATCH (e:Entity)-[:IN_GROUP]->(:Group {id: $id}) RETURN e.name ORDER BY e.name LIMIT $count",
        &one,
    )?)?;
    Ok(Some(GroupCard {
        id: id.to_owned(),
        name,
        names,
        members,
    }))
}

mod joining;

pub(crate) use joining::join;
pub(crate) use joining::keep_groups_apart;

#[cfg(test)]
#[path = "group.test.rs"]
mod tests;
