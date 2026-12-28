//! One thing under two names, made one because the owner says so, and a thing given another
//! name. Tidying joins only what it is sure of and only within a kind. The owner's word needs
//! neither, and also ends keeping the two apart. Either way the name that goes becomes another
//! name of what stays, so facts that use it later still find it, and the memory page can split
//! it back off.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::belong;
use super::belong::Called;
use super::belong::NoBelonging;
use super::belong::Thing;
use super::facts::new_id;
use super::graph;
use super::graph::fail;
use super::graph::text;

const FACTS_KNOWN: i64 = 30;

/// A thing that took in another name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    /// What it was, with the name it went by.
    pub was: Thing,
    /// What it is now.
    pub now: Thing,
    /// Whether memory changed: false when it already went by that name.
    pub changed: bool,
}

/// What memory holds about one thing. All of it rests on what the owner said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub thing: Thing,
    /// Its other names.
    pub names: Vec<String>,
    /// The groups it is in and what it is a part of.
    pub of: Vec<Thing>,
    /// Its parts, or a group's members.
    pub parts: Vec<Thing>,
    /// The number and words of the newest facts that hold about it.
    pub facts: Vec<(String, String)>,
}

fn all_ids(tx: &mut WriteTransaction<'_>, thing: &Thing) -> Result<Vec<String>, String> {
    let query = match thing {
        Thing::Entity { .. } => {
            "MATCH (a:Alias)-[:ALIAS_OF*1..]->(:Entity {id: $id}) RETURN a.entity"
        }
        Thing::Group { .. } => {
            "MATCH (n:GroupName)-[:NAME_OF*1..]->(:Group {id: $id}) RETURN n.group"
        }
    };
    let found = tx
        .execute(query, &Parameters::from([("id", thing.id())]))
        .map_err(fail)?;
    let mut ids = graph::ids(&found)?;
    ids.push(thing.id().to_owned());
    Ok(ids)
}

fn end_apart(tx: &mut WriteTransaction<'_>, one: &Thing, other: &Thing) -> Result<(), String> {
    let label = match one {
        Thing::Entity { .. } => "Apart",
        Thing::Group { .. } => "GroupApart",
    };
    let sides = Parameters::from([
        ("one", graph::strings(&all_ids(tx, one)?)),
        ("other", graph::strings(&all_ids(tx, other)?)),
    ]);
    tx.execute(
        &format!(
            "MATCH (p:{label}) WHERE (p.a IN $one AND p.b IN $other) \
             OR (p.a IN $other AND p.b IN $one) DELETE p"
        ),
        &sides,
    )
    .map_err(fail)?;
    Ok(())
}

fn join_in(
    tx: &mut WriteTransaction<'_>,
    thing: &Called,
    into: &Called,
) -> Result<Result<Named, NoBelonging>, String> {
    let named = belong::named(tx)?;
    let (was, now) = match (belong::find(&named, thing), belong::find(&named, into)) {
        (Ok(was), Ok(now)) => (was, now),
        (Err(none), _) | (_, Err(none)) => return Ok(Err(none)),
    };
    if was.id() == now.id() {
        return Ok(Ok(Named {
            was,
            now,
            changed: false,
        }));
    }
    match (&was, &now) {
        (Thing::Entity { .. }, Thing::Entity { .. }) => {
            end_apart(tx, &was, &now)?;
            super::alias::take_in(tx, now.id(), was.id())?;
        }
        (Thing::Group { .. }, Thing::Group { .. }) => {
            end_apart(tx, &was, &now)?;
            super::group::join(tx, now.id(), was.id())?;
        }
        _ => return Ok(Err(NoBelonging::GroupAndThing(Box::new((was, now))))),
    }
    let ties = belong::ties(tx)?;
    if belong::above(&ties, now.id()).contains(now.id()) {
        return Ok(Err(NoBelonging::Circle(Box::new((was, now)))));
    }
    Ok(Ok(Named {
        was,
        now,
        changed: true,
    }))
}

fn rename_in(
    tx: &mut WriteTransaction<'_>,
    thing: &Called,
    name: &str,
) -> Result<Result<Named, NoBelonging>, String> {
    let named = belong::named(tx)?;
    let was = match belong::find(&named, thing) {
        Ok(was) => was,
        Err(none) => return Ok(Err(none)),
    };
    if was.name() == name {
        return Ok(Ok(Named {
            now: was.clone(),
            was,
            changed: false,
        }));
    }
    let taken = named
        .iter()
        .find(|(other, held)| held == name && other.id() != was.id());
    if let Some((other, _)) = taken {
        return Ok(Err(NoBelonging::Taken(other.clone())));
    }
    let id = new_id();
    let now = match &was {
        Thing::Entity { kind, .. } => {
            tx.execute(
                "INSERT (:Entity {id: $id, kind: $kind, name: $name})",
                &Parameters::from([("id", id.as_str()), ("kind", kind.as_str()), ("name", name)]),
            )
            .map_err(fail)?;
            super::alias::take_in(tx, &id, was.id())?;
            Thing::Entity {
                id,
                kind: kind.clone(),
                name: name.to_owned(),
            }
        }
        Thing::Group { .. } => {
            tx.execute(
                "INSERT (:Group {id: $id, name: $name})",
                &Parameters::from([("id", id.as_str()), ("name", name)]),
            )
            .map_err(fail)?;
            super::group::join(tx, &id, was.id())?;
            Thing::Group {
                id,
                name: name.to_owned(),
            }
        }
    };
    Ok(Ok(Named {
        was,
        now,
        changed: true,
    }))
}

fn known_in(graph: &graph::Graph, called: &Called) -> Result<Result<Known, NoBelonging>, String> {
    let named = belong::named(&mut &*graph)?;
    let thing = match belong::find(&named, called) {
        Ok(thing) => thing,
        Err(none) => return Ok(Err(none)),
    };
    let all = belong::once(named.iter().map(|(thing, _)| thing.clone()));
    let mut names: Vec<String> = named
        .iter()
        .filter(|(held, name)| held.id() == thing.id() && name != thing.name())
        .map(|(_, name)| name.clone())
        .collect();
    names.sort();
    names.dedup();
    let ties = belong::ties(&mut &*graph)?;
    let mut of: Vec<String> = ties
        .iter()
        .filter(|tie| tie.part == thing.id())
        .map(|tie| tie.of.clone())
        .collect();
    let mut parts: Vec<String> = ties
        .iter()
        .filter(|tie| tie.of == thing.id())
        .map(|tie| tie.part.clone())
        .collect();
    let one = Parameters::from([
        ("id", Value::from(thing.id())),
        ("count", Value::from(FACTS_KNOWN)),
        graph::now(),
    ]);
    of.extend(graph::ids(&graph.execute(
        "MATCH (:Entity {id: $id})-[:IN_GROUP]->(g:Group) RETURN g.id ORDER BY g.id",
        &one,
    )?)?);
    parts.extend(graph::ids(&graph.execute(
        "MATCH (e:Entity)-[:IN_GROUP]->(:Group {id: $id}) RETURN e.id ORDER BY e.id",
        &one,
    )?)?);
    let facts = graph.execute(
        concat!(
            "MATCH (f:Fact)-->(:Entity {id: $id}) WHERE ",
            graph::live!(),
            " WITH DISTINCT f RETURN f.id, f.text ORDER BY f.created_ms DESC, f.id LIMIT $count"
        ),
        &one,
    )?;
    let things = |ids: &[String]| {
        all.iter()
            .filter(|thing| ids.iter().any(|id| id == thing.id()))
            .cloned()
            .collect()
    };
    Ok(Ok(Known {
        of: things(&of),
        parts: things(&parts),
        names,
        facts: facts
            .rows()
            .iter()
            .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
            .collect(),
        thing,
    }))
}

impl Memory {
    /// Makes what the owner calls `thing` one with what they call `into`, which keeps its name
    /// and takes the other's facts, groups, parts and names, whatever kind each is.
    pub async fn join(
        self: &Arc<Self>,
        thing: Called,
        into: Called,
    ) -> Result<Result<Named, NoBelonging>, String> {
        self.renamed(move |tx| join_in(tx, &thing, &into)).await
    }

    /// Gives what the owner calls `thing` the name `name`, and keeps the old one as another
    /// name of it.
    pub async fn rename(
        self: &Arc<Self>,
        thing: Called,
        name: String,
    ) -> Result<Result<Named, NoBelonging>, String> {
        self.renamed(move |tx| rename_in(tx, &thing, name.trim()))
            .await
    }

    async fn renamed(
        self: &Arc<Self>,
        change: impl FnOnce(&mut WriteTransaction<'_>) -> Result<Result<Named, NoBelonging>, String>
        + Send
        + 'static,
    ) -> Result<Result<Named, NoBelonging>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let graph = memory.writable(&mut state)?;
            let mut tx = graph.begin_write()?;
            let done = change(&mut tx)?;
            if matches!(&done, Ok(named) if named.changed) {
                tx.commit().map_err(fail)?;
            }
            Ok(done)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// What memory holds about what the owner calls `called`.
    pub async fn known(
        self: &Arc<Self>,
        called: Called,
    ) -> Result<Result<Known, NoBelonging>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            match memory.caught_up(&mut state)? {
                Some(graph) => known_in(graph, &called),
                None => Ok(Err(NoBelonging::Unknown {
                    name: called.name,
                    near: Vec::new(),
                })),
            }
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(test)]
#[path = "naming.test.rs"]
mod tests;
