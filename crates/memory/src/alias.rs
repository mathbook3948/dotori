//! People, places and things that turn out to be one under two names, joined. The entity kept
//! takes the other's facts, and the other's name becomes its alias, so facts that use that name
//! later join it too. The alias remembers what the other was, so splitting it off undoes the
//! join exactly, and the two are kept apart from then on. Since a joined entity is gone, what
//! was split apart is held by the ids the two had, which aliases keep, not by an edge.

use std::collections::HashMap;
use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::text;

const FACTS_SHOWN: i64 = 3;

/// An entity as tidying shows it: its names and a few of the facts that hold about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityCard {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub facts: Vec<String>,
}

impl Memory {
    /// The entity made first that is not yet compared with the others of its kind.
    pub async fn untidied_entity(self: &Arc<Self>) -> Result<Option<EntityCard>, String> {
        self.cards(
            "MATCH (e:Entity) WHERE e.tidied IS NULL RETURN e.id ORDER BY e.id LIMIT 1",
            Parameters::new(),
        )
        .await
        .map(|mut cards| cards.pop())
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
                 OPTIONAL MATCH (a:Alias)-[:ALIAS_OF]->(e) RETURN e.id, a.entity",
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
            pairs.sort();
            pairs.dedup();
            Ok(pairs)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Has each entity kept in `joins` take in the entities listed with it, and marks every
    /// entity in `tidied` as compared, in one write. Joined entities must be of one kind.
    pub async fn join_entities(
        self: &Arc<Self>,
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
                "UNWIND $ids AS id MATCH (e:Entity {id: id}) SET e.tidied = true",
                &Parameters::from([("ids", graph::strings(&tidied))]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Splits the alias `id` back off into the entity it was, with the facts that named it then.
    /// Says whether there was such an alias.
    pub fn split_alias(&self, id: &str) -> Result<bool, String> {
        let mut state = self.lock();
        let graph = self.writable(&mut state)?;
        let mut tx = graph.begin_write()?;
        let split = split_alias_in(&mut tx, id)?;
        tx.commit().map_err(fail)?;
        Ok(split)
    }
}

fn split_alias_in(tx: &mut WriteTransaction<'_>, id: &str) -> Result<bool, String> {
    let found = tx
        .execute(
            "MATCH (a:Alias {id: $id})-[:ALIAS_OF]->(k:Entity) \
             RETURN a.entity, a.kind, a.name, k.id",
            &Parameters::from([("id", id)]),
        )
        .map_err(fail)?;
    let Some((entity, kind, name, keep)) = found.rows().first().and_then(|row| {
        Some((
            text(&row[0])?,
            text(&row[1])?,
            text(&row[2])?,
            text(&row[3])?,
        ))
    }) else {
        return Ok(false);
    };
    let restored = Parameters::from([
        ("id", Value::from(id)),
        ("entity", Value::from(entity)),
        ("kind", Value::from(kind)),
        ("name", Value::from(name)),
        ("keep", Value::from(keep)),
    ]);
    for query in [
        "INSERT (:Entity {id: $entity, kind: $kind, name: $name, tidied: true})",
        "MATCH (a:Alias {id: $id}), (e:Entity {id: $entity}) \
         UNWIND a.about AS fact MATCH (f:Fact {id: fact}) INSERT (f)-[:ABOUT]->(e)",
        "MATCH (a:Alias {id: $id}), (e:Entity {id: $entity}) \
         UNWIND a.mentions AS fact MATCH (f:Fact {id: fact}) INSERT (f)-[:MENTIONS]->(e)",
        "MATCH (:Fact)-[link {via: $id}]->(:Entity) DELETE link",
        "MATCH (n:Alias {moved_by: $id})-[link:ALIAS_OF]->(:Entity), (e:Entity {id: $entity}) \
         DELETE link INSERT (n)-[:ALIAS_OF]->(e) SET n.moved_by = NULL",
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
            "MATCH (a:Alias {entity: $entity})-[:ALIAS_OF]->(k:Entity) \
             WHERE k.id = $keep OR EXISTS { MATCH (:Alias {entity: $keep})-[:ALIAS_OF]->(k) } \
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

fn card(graph: &Graph, id: &str) -> Result<Option<EntityCard>, String> {
    let one = Parameters::from([("id", Value::from(id)), ("count", Value::from(FACTS_SHOWN))]);
    let found = graph.execute("MATCH (e:Entity {id: $id}) RETURN e.kind, e.name", &one)?;
    let Some((kind, name)) = found
        .rows()
        .first()
        .and_then(|row| Some((text(&row[0])?, text(&row[1])?)))
    else {
        return Ok(None);
    };
    let mut aliases = graph::ids(&graph.execute(
        "MATCH (a:Alias)-[:ALIAS_OF]->(:Entity {id: $id}) RETURN a.name",
        &one,
    )?)?;
    aliases.sort();
    let facts = graph::ids(&graph.execute(
        "MATCH (f:Fact)-->(:Entity {id: $id}) WHERE f.valid_to_ms IS NULL \
         WITH DISTINCT f RETURN f.text ORDER BY f.created_ms DESC LIMIT $count",
        &one,
    )?)?;
    Ok(Some(EntityCard {
        id: id.to_owned(),
        kind,
        name,
        aliases,
        facts,
    }))
}

fn join(tx: &mut WriteTransaction<'_>, keep: &str, other: &str) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("other", other)]);
    let kinds = tx
        .execute(
            "MATCH (e:Entity) WHERE e.id IN [$keep, $other] RETURN DISTINCT e.kind, count(*)",
            &pair,
        )
        .map_err(fail)?;
    let one_kind = kinds.rows().len() == 1 && graph::int(&kinds.rows()[0][1]) == Some(2);
    if keep == other || !one_kind {
        return Err(format!("entity {keep} cannot take in entity {other}"));
    }
    let mut named = |query: &str| -> Result<Vec<String>, String> {
        graph::ids(&tx.execute(query, &pair).map_err(fail)?)
    };
    let about = named("MATCH (f:Fact)-[:ABOUT]->(:Entity {id: $other}) RETURN f.id")?;
    let mentions = named("MATCH (f:Fact)-[:MENTIONS]->(:Entity {id: $other}) RETURN f.id")?;
    let alias = super::facts::new_id();
    let made = Parameters::from([
        ("keep", Value::from(keep)),
        ("other", Value::from(other)),
        ("alias", Value::from(alias)),
        ("about", graph::strings(&about)),
        ("mentions", graph::strings(&mentions)),
    ]);
    for query in [
        "MATCH (o:Entity {id: $other}), (k:Entity {id: $keep}) \
         INSERT (:Alias {id: $alias, name: o.name, kind: o.kind, entity: o.id, \
         about: $about, mentions: $mentions})-[:ALIAS_OF]->(k)",
        "MATCH (k:Entity {id: $keep}), (f:Fact) WHERE f.id IN $about \
         AND NOT EXISTS { MATCH (f)-[:ABOUT]->(k) } INSERT (f)-[:ABOUT {via: $alias}]->(k)",
        "MATCH (k:Entity {id: $keep}), (f:Fact) WHERE f.id IN $mentions \
         AND NOT EXISTS { MATCH (f)-[:MENTIONS]->(k) } INSERT (f)-[:MENTIONS {via: $alias}]->(k)",
        "MATCH (n:Alias)-[link:ALIAS_OF]->(:Entity {id: $other}), (k:Entity {id: $keep}) \
         DELETE link INSERT (n)-[:ALIAS_OF]->(k) SET n.moved_by = $alias",
        "MATCH (o:Entity {id: $other}) DETACH DELETE o",
    ] {
        tx.execute(query, &made).map_err(fail)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "alias.test.rs"]
mod tests;
