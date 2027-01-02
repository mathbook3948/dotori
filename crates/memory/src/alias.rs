//! People, places and things that turn out to be one under two names, joined. The entity kept
//! takes the other's facts, and the other's name becomes its alias, so facts that use that name
//! later join it too. Each fact the kept entity took carries the alias it came by, and the
//! other's own aliases hang under its alias, so splitting any alias off, in any order, gives back
//! exactly the facts and names that came by it, and the two are kept apart from then on. Since a joined entity is gone, what
//! was split apart is held by the ids the two had, which aliases keep, not by an edge. An entity
//! split back off is compared again, so it finds its own groups.

use std::collections::HashMap;
use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::Redo;
use super::facts::FoundFact;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::text;

const FACTS_SHOWN: i64 = 3;
const NAMINGS: [&str; 2] = ["ABOUT", "MENTIONS"];

/// An entity as tidying shows it: its names and a few of the facts that hold about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityCard {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub aliases: Vec<String>,
    /// The groups it is in, by name.
    pub groups: Vec<String>,
    pub facts: Vec<String>,
}

/// What tidying does with the entities it compared.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntityTidying {
    /// The entities kept, each with the entities it takes in.
    pub joins: Vec<(String, Vec<String>)>,
    /// The entities that belong in a group, each with the group's name.
    pub groups: Vec<(String, String)>,
}

impl Memory {
    /// The entity made first that is not yet compared with the others of its kind in the
    /// tidying round `round`.
    pub async fn untidied_entity(
        self: &Arc<Self>,
        round: i64,
    ) -> Result<Option<EntityCard>, String> {
        self.cards(
            "MATCH (e:Entity) WHERE NOT coalesce(e.tidied = $round, false) \
             RETURN e.id ORDER BY e.id LIMIT 1",
            Parameters::from([("round", Value::from(round))]),
        )
        .await
        .map(|mut cards| cards.pop())
    }

    /// The facts in force about the things `names`, each told by its name or another name it has,
    /// at most `most`: first those the owner had dotori note down, then the newest.
    pub async fn facts_about(
        self: &Arc<Self>,
        names: Vec<String>,
        most: usize,
    ) -> Result<Vec<FoundFact>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                concat!(
                    "MATCH (e:Entity {kind: 'thing'}) WHERE e.name IN $names \
                     OR EXISTS { MATCH (a:Alias)-[:ALIAS_OF*1..]->(e) WHERE a.name IN $names } \
                     MATCH (f:Fact)-[:ABOUT]->(e) WHERE ",
                    graph::live!(),
                    " WITH DISTINCT f RETURN f.id \
                     ORDER BY f.source = 'told' DESC, f.created_ms DESC, f.id LIMIT $most"
                ),
                &Parameters::from([
                    ("names", graph::strings(&names)),
                    ("most", graph::count_value(most)),
                    graph::now(),
                ]),
            )?;
            graph.found_facts(&graph::ids(&found)?)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The entities of `kind` that the facts `facts` are about or mention, but `except`.
    pub async fn entities_named_in(
        self: &Arc<Self>,
        facts: Vec<String>,
        kind: String,
        except: String,
    ) -> Result<Vec<EntityCard>, String> {
        self.cards(
            "MATCH (f:Fact)-->(e:Entity {kind: $kind}) WHERE f.id IN $facts AND e.id <> $except \
             RETURN DISTINCT e.id",
            Parameters::from([
                ("facts", graph::strings(&facts)),
                ("kind", Value::from(kind)),
                ("except", Value::from(except)),
            ]),
        )
        .await
    }

    async fn cards(
        self: &Arc<Self>,
        query: &'static str,
        parameters: Parameters,
    ) -> Result<Vec<EntityCard>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            graph::ids(&graph.execute(query, &parameters)?)?
                .iter()
                .filter_map(|id| card(graph, id).transpose())
                .collect()
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The pairs among the entities `ids` that must never be joined: the owner split them apart,
    /// or split apart names they took in.
    pub async fn entities_kept_apart(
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
                "MATCH (e:Entity) WHERE e.id IN $ids \
                 OPTIONAL MATCH (a:Alias)-[:ALIAS_OF*1..]->(e) RETURN e.id, a.entity",
                &Parameters::from([("ids", graph::strings(&ids))]),
            )?;
            for row in held.rows() {
                let Some(entity) = text(&row[0]) else {
                    continue;
                };
                if let Some(was) = text(&row[1]) {
                    owner.insert(was, entity.clone());
                }
                owner.insert(entity.clone(), entity);
            }
            let names: Vec<String> = owner.keys().cloned().collect();
            let found = graph.execute(
                "MATCH (p:Apart) WHERE p.a IN $names AND p.b IN $names RETURN p.a, p.b",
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
            pairs.extend(super::belong::parted(graph, &ids)?);
            pairs.sort();
            pairs.dedup();
            Ok(pairs)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Has each entity kept in `tidying` take in the entities listed with it, puts entities in
    /// their groups, and marks every entity in `tidied` as compared in the tidying round `round`,
    /// in one write. Joined entities must be of one kind. An entity joined into another brings
    /// its groups along, and one put in a group after it was joined puts the entity it joined.
    /// An entity the owner took out of a group stays out. The facts about an entity joined into
    /// another are compared once more, now that they are about the same one as its facts.
    pub async fn tidy_entities(
        self: &Arc<Self>,
        round: i64,
        tidied: Vec<String>,
        tidying: EntityTidying,
    ) -> Result<(), String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let graph = memory.writable(&mut state)?;
            let mut tx = graph.begin_write()?;
            for (keep, others) in &tidying.joins {
                for other in others {
                    join(&mut tx, keep, other)?;
                }
            }
            for (entity, name) in &tidying.groups {
                super::group::enter(&mut tx, entity, name)?;
            }
            tx.execute(
                "UNWIND $ids AS id MATCH (e:Entity {id: id}) SET e.tidied = $round",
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

    /// Splits the alias `id` back off into the entity it was, with the facts that named it then.
    /// Says whether there was such an alias. On a PC that does not write the graph, the split
    /// goes to the PC that does, and comes back with its graph.
    pub fn split_alias(&self, id: &str) -> Result<bool, String> {
        let mut state = self.lock();
        if let Some(copy) = self.elsewhere(&mut state)? {
            let found = copy.execute(
                "MATCH (a:Alias {id: $id})-[:ALIAS_OF*1..]->(k:Entity) RETURN k.id, a.entity",
                &Parameters::from([("id", id)]),
            )?;
            let pair = found
                .rows()
                .first()
                .and_then(|row| Some((text(&row[0])?, text(&row[1])?)));
            let split = pair.is_some();
            if let Some((keep, entity)) = pair {
                self.owe(vec![Redo::SplitEntity { keep, entity }])?;
            }
            return Ok(split);
        }
        let graph = self.writable(&mut state)?;
        let mut tx = graph.begin_write()?;
        let split = split_alias_in(&mut tx, id)?;
        tx.commit().map_err(fail)?;
        Ok(split)
    }
}

fn shared_link(held: &str) -> Option<(&'static str, &str, &str)> {
    let mut parts = held.splitn(3, '|');
    let (naming, fact, via) = (parts.next()?, parts.next()?, parts.next()?);
    let naming = NAMINGS.into_iter().find(|known| *known == naming)?;
    Some((naming, fact, via))
}

fn split_alias_in(tx: &mut WriteTransaction<'_>, id: &str) -> Result<bool, String> {
    let one = Parameters::from([("id", id)]);
    let found = tx
        .execute(
            "MATCH (a:Alias {id: $id})-[:ALIAS_OF*1..]->(k:Entity) \
             RETURN a.entity, a.kind, a.name, k.id, a.shared",
            &one,
        )
        .map_err(fail)?;
    let Some((entity, kind, name, keep, shared)) = found.rows().first().and_then(|row| {
        let shared: Vec<String> = match &row[4] {
            Value::List(items) => items.iter().filter_map(text).collect(),
            _ => Vec::new(),
        };
        Some((
            text(&row[0])?,
            text(&row[1])?,
            text(&row[2])?,
            text(&row[3])?,
            shared,
        ))
    }) else {
        return Ok(false);
    };
    let mut under = graph::ids(
        &tx.execute(
            "MATCH (d:Alias)-[:ALIAS_OF*1..]->(:Alias {id: $id}) RETURN DISTINCT d.id",
            &one,
        )
        .map_err(fail)?,
    )?;
    under.push(id.to_owned());
    tx.execute(
        "INSERT (:Entity {id: $entity, kind: $kind, name: $name})",
        &Parameters::from([
            ("entity", entity.as_str()),
            ("kind", kind.as_str()),
            ("name", name.as_str()),
        ]),
    )
    .map_err(fail)?;
    for naming in NAMINGS {
        let moving = Parameters::from([
            ("keep", Value::from(keep.as_str())),
            ("under", graph::strings(&under)),
        ]);
        let links = tx
            .execute(
                &format!(
                    "MATCH (f:Fact)-[l:{naming}]->(:Entity {{id: $keep}}) \
                     WHERE l.via IN $under RETURN f.id, l.via"
                ),
                &moving,
            )
            .map_err(fail)?;
        let links: Vec<(String, String)> = links
            .rows()
            .iter()
            .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
            .collect();
        tx.execute(
            &format!(
                "MATCH (:Fact)-[l:{naming}]->(:Entity {{id: $keep}}) WHERE l.via IN $under DELETE l"
            ),
            &moving,
        )
        .map_err(fail)?;
        for (fact, via) in links {
            let via = (via != id).then_some(via.as_str());
            link(tx, naming, &fact, &entity, via)?;
        }
    }
    for held in &shared {
        if let Some((naming, fact, via)) = shared_link(held) {
            link(tx, naming, fact, &entity, (!via.is_empty()).then_some(via))?;
        }
    }
    let above = tx
        .execute(
            "MATCH (:Alias {id: $id})-[:ALIAS_OF*1..]->(p:Alias) RETURN p.id, p.shared",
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
            match shared_link(&item) {
                Some((naming, fact, via)) if under.iter().any(|alias| alias == via) => {
                    link(tx, naming, fact, &entity, (via != id).then_some(via))?;
                }
                _ => kept.push(item),
            }
        }
        tx.execute(
            "MATCH (p:Alias {id: $parent}) SET p.shared = $kept",
            &Parameters::from([
                ("parent", Value::from(parent)),
                ("kept", graph::strings(&kept)),
            ]),
        )
        .map_err(fail)?;
    }
    let restored = Parameters::from([
        ("id", Value::from(id)),
        ("entity", Value::from(entity)),
        ("keep", Value::from(keep)),
    ]);
    for query in [
        "MATCH (n:Alias)-[l:ALIAS_OF]->(:Alias {id: $id}), (e:Entity {id: $entity}) \
         DELETE l INSERT (n)-[:ALIAS_OF]->(e)",
        "INSERT (:Apart {a: $keep, b: $entity})",
        "MATCH (a:Alias {id: $id}) DETACH DELETE a",
    ] {
        tx.execute(query, &restored).map_err(fail)?;
    }
    graph::erase_orphans(tx)?;
    Ok(true)
}

/// Splits the entity `entity` back off if it is an alias of the entity `keep` or of the entity
/// `keep` was joined into, and keeps the two apart from then on.
pub(crate) fn keep_entities_apart(
    tx: &mut WriteTransaction<'_>,
    keep: &str,
    entity: &str,
) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("entity", entity)]);
    let aliases = graph::ids(
        &tx.execute(
            "MATCH (a:Alias {entity: $entity})-[:ALIAS_OF*1..]->(k:Entity) \
             WHERE k.id = $keep OR EXISTS { MATCH (:Alias {entity: $keep})-[:ALIAS_OF*1..]->(k) } \
             RETURN a.id",
            &pair,
        )
        .map_err(fail)?,
    )?;
    for alias in &aliases {
        split_alias_in(tx, alias)?;
    }
    tx.execute(
        "OPTIONAL MATCH (p:Apart {a: $keep, b: $entity}) WITH count(p) AS held WHERE held = 0 \
         INSERT (:Apart {a: $keep, b: $entity})",
        &pair,
    )
    .map_err(fail)?;
    Ok(())
}

pub(crate) fn card(graph: &Graph, id: &str) -> Result<Option<EntityCard>, String> {
    let one = Parameters::from([
        ("id", Value::from(id)),
        ("count", Value::from(FACTS_SHOWN)),
        graph::now(),
    ]);
    let found = graph.execute("MATCH (e:Entity {id: $id}) RETURN e.kind, e.name", &one)?;
    let Some((kind, name)) = found
        .rows()
        .first()
        .and_then(|row| Some((text(&row[0])?, text(&row[1])?)))
    else {
        return Ok(None);
    };
    let mut aliases = graph::ids(&graph.execute(
        "MATCH (a:Alias)-[:ALIAS_OF*1..]->(:Entity {id: $id}) RETURN a.name",
        &one,
    )?)?;
    aliases.sort();
    let groups = graph::ids(&graph.execute(
        "MATCH (:Entity {id: $id})-[:IN_GROUP]->(g:Group) RETURN g.name ORDER BY g.name",
        &one,
    )?)?;
    let facts = graph::ids(&graph.execute(
        concat!(
            "MATCH (f:Fact)-->(:Entity {id: $id}) WHERE ",
            graph::live!(),
            " WITH DISTINCT f RETURN f.text ORDER BY f.created_ms DESC LIMIT $count"
        ),
        &one,
    )?)?;
    Ok(Some(EntityCard {
        id: id.to_owned(),
        kind,
        name,
        aliases,
        groups,
        facts,
    }))
}

fn join(tx: &mut WriteTransaction<'_>, keep: &str, other: &str) -> Result<(), String> {
    let kinds = tx
        .execute(
            "MATCH (e:Entity) WHERE e.id IN [$keep, $other] RETURN DISTINCT e.kind, count(*)",
            &Parameters::from([("keep", keep), ("other", other)]),
        )
        .map_err(fail)?;
    let one_kind = kinds.rows().len() == 1 && graph::int(&kinds.rows()[0][1]) == Some(2);
    if keep == other || !one_kind {
        return Err(format!("entity {keep} cannot take in entity {other}"));
    }
    take_in(tx, keep, other)
}

/// Has the entity `keep` take in the entity `other`, whatever their kinds. Both must be there,
/// and be two.
pub(crate) fn take_in(
    tx: &mut WriteTransaction<'_>,
    keep: &str,
    other: &str,
) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("other", other)]);
    let alias = super::facts::new_id();
    let made = Parameters::from([
        ("keep", Value::from(keep)),
        ("other", Value::from(other)),
        ("alias", Value::from(alias.as_str())),
    ]);
    for query in [
        "MATCH (o:Entity {id: $other}), (k:Entity {id: $keep}) \
         INSERT (:Alias {id: $alias, name: o.name, kind: o.kind, entity: o.id})-[:ALIAS_OF]->(k)",
        "MATCH (n:Alias)-[l:ALIAS_OF]->(:Entity {id: $other}), (a:Alias {id: $alias}) \
         DELETE l INSERT (n)-[:ALIAS_OF]->(a)",
    ] {
        tx.execute(query, &made).map_err(fail)?;
    }
    let mut shared = Vec::new();
    for naming in NAMINGS {
        let links = tx
            .execute(
                &format!(
                    "MATCH (f:Fact)-[l:{naming}]->(:Entity {{id: $other}}) \
                     RETURN f.id, l.via, EXISTS {{ MATCH (f)-[:{naming}]->(:Entity {{id: $keep}}) }}"
                ),
                &pair,
            )
            .map_err(fail)?;
        let links: Vec<(String, Option<String>, bool)> = links
            .rows()
            .iter()
            .filter_map(|row| {
                Some((
                    text(&row[0])?,
                    text(&row[1]),
                    matches!(row[2], Value::Boolean(true)),
                ))
            })
            .collect();
        for (fact, via, held) in links {
            if held {
                shared.push(format!("{naming}|{fact}|{}", via.unwrap_or_default()));
            } else {
                link(
                    tx,
                    naming,
                    &fact,
                    keep,
                    Some(via.as_deref().unwrap_or(&alias)),
                )?;
            }
        }
    }
    super::group::take_groups(tx, keep, other)?;
    tx.execute(
        "MATCH (f:Fact)-[:ABOUT]->(:Entity {id: $other}) SET f.tidied = NULL",
        &pair,
    )
    .map_err(fail)?;
    tx.execute(
        "MATCH (a:Alias {id: $alias}), (o:Entity {id: $other}) \
         SET a.shared = $shared DETACH DELETE o",
        &Parameters::from([
            ("alias", Value::from(alias.as_str())),
            ("other", Value::from(other)),
            ("shared", graph::strings(&shared)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

/// Ties the fact `fact` to the entity `entity` by `naming`, under the alias `via` when the fact
/// names the entity by that alias.
pub(crate) fn link(
    tx: &mut WriteTransaction<'_>,
    naming: &str,
    fact: &str,
    entity: &str,
    via: Option<&str>,
) -> Result<(), String> {
    let query = if via.is_some() {
        format!(
            "MATCH (f:Fact {{id: $fact}}), (e:Entity {{id: $entity}}) \
             WHERE NOT EXISTS {{ MATCH (f)-[:{naming}]->(e) }} INSERT (f)-[:{naming} {{via: $via}}]->(e)"
        )
    } else {
        format!(
            "MATCH (f:Fact {{id: $fact}}), (e:Entity {{id: $entity}}) \
             WHERE NOT EXISTS {{ MATCH (f)-[:{naming}]->(e) }} INSERT (f)-[:{naming}]->(e)"
        )
    };
    tx.execute(
        &query,
        &Parameters::from([
            ("fact", Value::from(fact)),
            ("entity", Value::from(entity)),
            ("via", via.map_or(Value::Null, Value::from)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

/// Drops the fact `fact` from what the entities joined into `entity` shared with it, so a fact
/// the owner said is not about it stays off whichever of them is split off later.
pub(crate) fn forget_shared(
    tx: &mut WriteTransaction<'_>,
    entity: &str,
    fact: &str,
) -> Result<(), String> {
    let found = tx
        .execute(
            "MATCH (a:Alias)-[:ALIAS_OF*1..]->(:Entity {id: $entity}) RETURN a.id, a.shared",
            &Parameters::from([("entity", entity)]),
        )
        .map_err(fail)?;
    for row in found.rows() {
        let (Some(alias), Value::List(shared)) = (text(&row[0]), &row[1]) else {
            continue;
        };
        let shared: Vec<String> = shared.iter().filter_map(text).collect();
        let kept: Vec<String> = shared
            .iter()
            .filter(|held| shared_link(held).is_none_or(|(_, of, _)| of != fact))
            .cloned()
            .collect();
        if kept.len() != shared.len() {
            tx.execute(
                "MATCH (a:Alias {id: $alias}) SET a.shared = $kept",
                &Parameters::from([
                    ("alias", Value::from(alias)),
                    ("kept", graph::strings(&kept)),
                ]),
            )
            .map_err(fail)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "alias.test.rs"]
mod tests;
