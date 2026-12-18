//! People, places and things that belong together, such as the owner's family or a team at
//! work, gathered under a group named the way the owner calls them. Tidying puts an entity in a
//! group, which changes no fact, and the owner can take it back out. An entity taken out of a
//! group is kept out of it from then on, by its id and the group's name, so a group that empties
//! and comes back keeps it out too. A group with no entity left in it is gone.
//!
//! Two groups that are one under two names, such as "가족" and "우리 가족", are joined like
//! entities: the group kept takes the other's members, and the other's name becomes its other
//! name, so tidying that later names it puts entities in the group kept. Each member the kept
//! group took carries the name it came by, and the other's own names hang under its name, so
//! splitting any name off, in any order, gives back exactly the members that came by it, and
//! the two are kept apart from then on, by the ids the two had.

use std::collections::HashMap;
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

    /// The pairs among the groups `ids` that must never be joined: the owner split them apart,
    /// or split apart names they took in.
    pub async fn groups_kept_apart(
        self: &Arc<Self>,
        ids: Vec<String>,
    ) -> Result<Vec<(String, String)>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let mut owner: HashMap<String, String> = HashMap::new();
            let held = graph.execute(
                "MATCH (g:Group) WHERE g.id IN $ids \
                 OPTIONAL MATCH (n:GroupName)-[:NAME_OF*1..]->(g) RETURN g.id, n.group",
                &Parameters::from([("ids", graph::strings(&ids))]),
            )?;
            for row in held.rows() {
                let Some(group) = text(&row[0]) else {
                    continue;
                };
                if let Some(was) = text(&row[1]) {
                    owner.insert(was, group.clone());
                }
                owner.insert(group.clone(), group);
            }
            let names: Vec<String> = owner.keys().cloned().collect();
            let found = graph.execute(
                "MATCH (p:GroupApart) WHERE p.a IN $names AND p.b IN $names RETURN p.a, p.b",
                &Parameters::from([("names", graph::strings(&names))]),
            )?;
            let mut pairs: Vec<(String, String)> = found
                .rows()
                .iter()
                .filter_map(|row| {
                    let a = owner.get(&text(&row[0])?)?;
                    let b = owner.get(&text(&row[1])?)?;
                    (a != b).then(|| (a.min(b).clone(), a.max(b).clone()))
                })
                .collect();
            pairs.sort();
            pairs.dedup();
            Ok(pairs)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Has each group kept in `joins` take in the groups listed with it, and marks every group
    /// in `tidied` as compared in the tidying round `round`, in one write.
    pub async fn join_groups(
        self: &Arc<Self>,
        round: i64,
        tidied: Vec<String>,
        joins: Vec<(String, Vec<String>)>,
    ) -> Result<(), String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let graph = memory.writable(&mut state)?;
            let mut tx = graph.begin_write()?;
            for (keep, others) in &joins {
                for other in others {
                    join(&mut tx, keep, other)?;
                }
            }
            tx.execute(
                "UNWIND $ids AS id MATCH (g:Group {id: id}) SET g.tidied = $round",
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

    /// Splits the other name `id` of a group back off into the group it was, with the members
    /// that came by it. Says whether there was such a name. On a PC that does not write the
    /// graph, the split goes to the PC that does, and comes back with its graph.
    pub fn split_group_name(&self, id: &str) -> Result<bool, String> {
        let mut state = self.lock();
        if let Some(copy) = self.elsewhere(&mut state)? {
            let found = copy.execute(
                "MATCH (n:GroupName {id: $id})-[:NAME_OF*1..]->(k:Group) RETURN k.id, n.group",
                &Parameters::from([("id", id)]),
            )?;
            let pair = found
                .rows()
                .first()
                .and_then(|row| Some((text(&row[0])?, text(&row[1])?)));
            let split = pair.is_some();
            if let Some((keep, group)) = pair {
                self.owe(vec![Redo::SplitGroup { keep, group }])?;
            }
            return Ok(split);
        }
        let graph = self.writable(&mut state)?;
        let mut tx = graph.begin_write()?;
        let split = split_name_in(&mut tx, id)?;
        tx.commit().map_err(fail)?;
        Ok(split)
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

fn join(tx: &mut WriteTransaction<'_>, keep: &str, other: &str) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("other", other)]);
    let found = tx
        .execute(
            "MATCH (o:Group {id: $other}), (k:Group {id: $keep}) RETURN o.name, k.name",
            &pair,
        )
        .map_err(fail)?;
    let Some((other_name, keep_name)) = found
        .rows()
        .first()
        .and_then(|row| Some((text(&row[0])?, text(&row[1])?)))
    else {
        return Err(format!("group {keep} cannot take in group {other}"));
    };
    if keep == other {
        return Err(format!("group {keep} cannot take in itself"));
    }
    let name = super::facts::new_id();
    let made = Parameters::from([
        ("keep", Value::from(keep)),
        ("other", Value::from(other)),
        ("name", Value::from(name.as_str())),
    ]);
    for query in [
        "MATCH (o:Group {id: $other}), (k:Group {id: $keep}) \
         INSERT (:GroupName {id: $name, name: o.name, group: o.id})-[:NAME_OF]->(k)",
        "MATCH (n:GroupName)-[l:NAME_OF]->(:Group {id: $other}), (a:GroupName {id: $name}) \
         DELETE l INSERT (n)-[:NAME_OF]->(a)",
    ] {
        tx.execute(query, &made).map_err(fail)?;
    }
    let members = tx
        .execute(
            "MATCH (e:Entity)-[l:IN_GROUP]->(:Group {id: $other}) \
             RETURN e.id, l.via, EXISTS { MATCH (e)-[:IN_GROUP]->(:Group {id: $keep}) }",
            &pair,
        )
        .map_err(fail)?;
    let members: Vec<(String, String, bool)> = members
        .rows()
        .iter()
        .filter_map(|row| {
            Some((
                text(&row[0])?,
                text(&row[1]).unwrap_or_else(|| other_name.clone()),
                matches!(row[2], Value::Boolean(true)),
            ))
        })
        .collect();
    let mut shared = Vec::new();
    for (entity, via, held) in members {
        if held || kept_out(tx, &entity, &[keep_name.as_str()])? {
            shared.push(format!("{entity}|{via}"));
        } else {
            tie(tx, &entity, keep, Some(&via))?;
        }
    }
    tx.execute(
        "MATCH (n:GroupName {id: $name}), (o:Group {id: $other}) \
         SET n.shared = $shared DETACH DELETE o",
        &Parameters::from([
            ("name", Value::from(name.as_str())),
            ("other", Value::from(other)),
            ("shared", graph::strings(&shared)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

fn shared_member(held: &str) -> Option<(&str, &str)> {
    held.split_once('|')
}

fn split_name_in(tx: &mut WriteTransaction<'_>, id: &str) -> Result<bool, String> {
    let one = Parameters::from([("id", id)]);
    let found = tx
        .execute(
            "MATCH (n:GroupName {id: $id})-[:NAME_OF*1..]->(k:Group) \
             RETURN n.group, n.name, k.id, n.shared",
            &one,
        )
        .map_err(fail)?;
    let Some((group, name, keep, shared)) = found.rows().first().and_then(|row| {
        let shared: Vec<String> = match &row[3] {
            Value::List(items) => items.iter().filter_map(text).collect(),
            _ => Vec::new(),
        };
        Some((text(&row[0])?, text(&row[1])?, text(&row[2])?, shared))
    }) else {
        return Ok(false);
    };
    let mut under = graph::ids(
        &tx.execute(
            "MATCH (d:GroupName)-[:NAME_OF*1..]->(:GroupName {id: $id}) RETURN DISTINCT d.name",
            &one,
        )
        .map_err(fail)?,
    )?;
    under.push(name.clone());
    tx.execute(
        "INSERT (:Group {id: $group, name: $name})",
        &Parameters::from([("group", group.as_str()), ("name", name.as_str())]),
    )
    .map_err(fail)?;
    let moving = Parameters::from([
        ("keep", Value::from(keep.as_str())),
        ("under", graph::strings(&under)),
    ]);
    let members = tx
        .execute(
            "MATCH (e:Entity)-[l:IN_GROUP]->(:Group {id: $keep}) WHERE l.via IN $under \
             RETURN e.id, l.via",
            &moving,
        )
        .map_err(fail)?;
    let members: Vec<(String, String)> = members
        .rows()
        .iter()
        .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
        .collect();
    tx.execute(
        "MATCH (:Entity)-[l:IN_GROUP]->(:Group {id: $keep}) WHERE l.via IN $under DELETE l",
        &moving,
    )
    .map_err(fail)?;
    let mut back: Vec<(String, String)> = members;
    back.extend(shared.iter().filter_map(|held| {
        let (entity, via) = shared_member(held)?;
        Some((entity.to_owned(), via.to_owned()))
    }));
    let above = tx
        .execute(
            "MATCH (:GroupName {id: $id})-[:NAME_OF*1..]->(p:GroupName) RETURN p.id, p.shared",
            &one,
        )
        .map_err(fail)?;
    for row in above.rows() {
        let Some(parent) = text(&row[0]) else {
            continue;
        };
        let held: Vec<String> = match &row[1] {
            Value::List(items) => items.iter().filter_map(text).collect(),
            _ => continue,
        };
        let mut kept = Vec::new();
        for item in held {
            match shared_member(&item) {
                Some((entity, via)) if under.iter().any(|name| name == via) => {
                    back.push((entity.to_owned(), via.to_owned()));
                }
                _ => kept.push(item),
            }
        }
        tx.execute(
            "MATCH (p:GroupName {id: $parent}) SET p.shared = $kept",
            &Parameters::from([
                ("parent", Value::from(parent)),
                ("kept", graph::strings(&kept)),
            ]),
        )
        .map_err(fail)?;
    }
    for (entity, via) in back {
        if let Some(entity) = now(tx, &entity)? {
            tie(tx, &entity, &group, (via != name).then_some(via.as_str()))?;
        }
    }
    let restored = Parameters::from([
        ("id", Value::from(id)),
        ("group", Value::from(group)),
        ("keep", Value::from(keep)),
    ]);
    for query in [
        "MATCH (c:GroupName)-[l:NAME_OF]->(:GroupName {id: $id}), (g:Group {id: $group}) \
         DELETE l INSERT (c)-[:NAME_OF]->(g)",
        "OPTIONAL MATCH (p:GroupApart {a: $keep, b: $group}) WITH count(p) AS held \
         WHERE held = 0 INSERT (:GroupApart {a: $keep, b: $group})",
        "MATCH (n:GroupName {id: $id}) DETACH DELETE n",
    ] {
        tx.execute(query, &restored).map_err(fail)?;
    }
    graph::erase_orphans(tx)?;
    Ok(true)
}

/// Splits the group `group` back off if the group `keep`, or the group `keep` was joined into,
/// took it in, and keeps the two apart from then on.
pub(crate) fn keep_groups_apart(
    tx: &mut WriteTransaction<'_>,
    keep: &str,
    group: &str,
) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("group", group)]);
    let names = graph::ids(
        &tx.execute(
            "MATCH (n:GroupName {group: $group})-[:NAME_OF*1..]->(k:Group) \
             WHERE k.id = $keep OR EXISTS { MATCH (:GroupName {group: $keep})-[:NAME_OF*1..]->(k) } \
             RETURN n.id",
            &pair,
        )
        .map_err(fail)?,
    )?;
    for name in &names {
        split_name_in(tx, name)?;
    }
    tx.execute(
        "OPTIONAL MATCH (p:GroupApart {a: $keep, b: $group}) WITH count(p) AS held \
         WHERE held = 0 INSERT (:GroupApart {a: $keep, b: $group})",
        &pair,
    )
    .map_err(fail)?;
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

#[cfg(test)]
#[path = "group.test.rs"]
mod tests;
