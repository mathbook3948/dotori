use std::collections::HashMap;
use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::super::Memory;
use super::super::Redo;
use super::super::graph;
use super::super::graph::fail;
use super::super::graph::text;
use super::kept_out;
use super::now;
use super::tie;

/// Has the group `keep` take in the group `other`.
pub(crate) fn join(tx: &mut WriteTransaction<'_>, keep: &str, other: &str) -> Result<(), String> {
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
    let name = super::super::facts::new_id();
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

impl Memory {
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
}
