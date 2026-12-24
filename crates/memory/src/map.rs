//! The memory as a map: facts that still hold, the people, places and things they name, and
//! which fact names which. A fact that names nothing is about the owner, who is never an
//! entity, so the map leaves the owner to whoever draws it. An entity named the way the raw
//! record names one of the owner's PCs is marked as a PC, so whoever draws it can gather them,
//! and each entity carries the groups it is in. What an entity or a group on the map is a part of
//! is on the map too, whether or not a fact shown names it, so the two can be drawn tied.

use rhizodb::Parameters;

use super::Memory;
use super::belong;
use super::belong::Tie;
use super::graph;
use super::graph::Graph;
use super::graph::text;

/// A fact on the map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapFact {
    pub id: String,
    pub text: String,
}

/// A person, place or thing on the map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapEntity {
    pub id: String,
    /// `person`, `organization`, `place` or `thing`, as extraction names them.
    pub kind: String,
    pub name: String,
    /// Named like a PC the owner typed on.
    pub pc: bool,
    /// Its other names, each by the alias's number, oldest first.
    pub aliases: Vec<(String, String)>,
    /// The groups it is in, by name, in name order.
    pub groups: Vec<String>,
    /// The entities on the map it is a part of, by id, in id order.
    pub part_of: Vec<String>,
}

/// A group the entities on the map are in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapGroup {
    pub id: String,
    pub name: String,
    /// Its other names, each by the name's number, oldest first.
    pub names: Vec<(String, String)>,
    /// The entities on the map it is a part of, by id, in id order.
    pub part_of: Vec<String>,
}

/// How a fact names an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Naming {
    /// The fact is about it.
    About,
    /// The fact only mentions it.
    Mentions,
}

/// A fact naming an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapLink {
    pub fact: String,
    pub entity: String,
    pub naming: Naming,
}

/// Some facts of the memory with every entity they name. Facts that ended are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryMap {
    pub facts: Vec<MapFact>,
    pub entities: Vec<MapEntity>,
    pub links: Vec<MapLink>,
    pub groups: Vec<MapGroup>,
}

impl Memory {
    /// The `limit` facts learned most recently that still hold, newest first, on a map.
    pub fn latest_map(&self, limit: u64) -> Result<MemoryMap, String> {
        self.map_from(
            concat!(
                "MATCH (f:Fact) WHERE ",
                graph::live!(),
                " RETURN f.id ORDER BY f.created_ms DESC, f.id DESC LIMIT $count"
            ),
            Parameters::from([("count", graph::count_value(limit)), graph::now()]),
        )
    }

    /// The `limit` newest facts that still hold and name the entity `id`, on a map.
    pub fn map_around(&self, id: &str, limit: u64) -> Result<MemoryMap, String> {
        self.map_from(
            concat!(
                "MATCH (f:Fact)-->(e:Entity {id: $id}) WHERE ",
                graph::live!(),
                " WITH DISTINCT f RETURN f.id ORDER BY f.created_ms DESC, f.id DESC LIMIT $count"
            ),
            Parameters::from([
                ("id", rhizodb::Value::from(id)),
                ("count", graph::count_value(limit)),
                graph::now(),
            ]),
        )
    }

    /// The facts numbered `ids` that still hold, in that order, on a map.
    pub fn map_of(&self, ids: &[String]) -> Result<MemoryMap, String> {
        self.map_from(
            concat!(
                "UNWIND $ids AS id MATCH (f:Fact {id: id}) WHERE ",
                graph::live!(),
                " RETURN f.id"
            ),
            Parameters::from([("ids", graph::strings(ids)), graph::now()]),
        )
    }

    fn map_from(&self, query: &str, parameters: Parameters) -> Result<MemoryMap, String> {
        let mut state = self.lock();
        let Some(graph) = self.caught_up(&mut state)? else {
            return Ok(MemoryMap::default());
        };
        let ids = graph::ids(&graph.execute(query, &parameters)?)?;
        if ids.is_empty() {
            return Ok(MemoryMap::default());
        }
        map(graph, &ids)
    }
}

fn map(graph: &Graph, ids: &[String]) -> Result<MemoryMap, String> {
    let held = Parameters::from([("ids", graph::strings(ids))]);
    let found = graph.execute(
        "MATCH (f:Fact) WHERE f.id IN $ids RETURN f.id, f.text",
        &held,
    )?;
    let mut facts: Vec<MapFact> = found
        .rows()
        .iter()
        .filter_map(|row| {
            Some(MapFact {
                id: text(&row[0])?,
                text: text(&row[1])?,
            })
        })
        .collect();
    facts.sort_by_key(|fact| ids.iter().position(|id| *id == fact.id));
    let mut map = MemoryMap {
        facts,
        ..MemoryMap::default()
    };
    for (naming, query) in [
        (
            Naming::About,
            "MATCH (f:Fact)-[:ABOUT]->(e:Entity) WHERE f.id IN $ids \
             RETURN f.id, e.id, e.kind, e.name ORDER BY f.id, e.id",
        ),
        (
            Naming::Mentions,
            "MATCH (f:Fact)-[:MENTIONS]->(e:Entity) WHERE f.id IN $ids \
             RETURN f.id, e.id, e.kind, e.name ORDER BY f.id, e.id",
        ),
    ] {
        for row in graph.execute(query, &held)?.rows() {
            let (Some(fact), Some(entity), Some(kind), Some(name)) =
                (text(&row[0]), text(&row[1]), text(&row[2]), text(&row[3]))
            else {
                continue;
            };
            if !map.entities.iter().any(|known| known.id == entity) {
                map.entities.push(MapEntity {
                    id: entity.clone(),
                    kind,
                    name,
                    pc: false,
                    aliases: Vec::new(),
                    groups: Vec::new(),
                    part_of: Vec::new(),
                });
            }
            map.links.push(MapLink {
                fact,
                entity,
                naming,
            });
        }
    }
    let parts = belong::ties(&mut &*graph)?;
    add_wholes(graph, &mut map, &parts)?;
    let names: Vec<String> = map
        .entities
        .iter()
        .map(|entity| entity.name.clone())
        .collect();
    let pcs = graph::ids(&graph.execute(
        "UNWIND $names AS name MATCH (r:Record {pc: name}) RETURN DISTINCT r.pc",
        &Parameters::from([("names", graph::strings(&names))]),
    )?)?;
    let ids: Vec<String> = map
        .entities
        .iter()
        .map(|entity| entity.id.clone())
        .collect();
    let aliases = graph.execute(
        "MATCH (a:Alias)-[:ALIAS_OF*1..]->(e:Entity) WHERE e.id IN $ids \
         RETURN e.id, a.id, a.name ORDER BY a.id",
        &Parameters::from([("ids", graph::strings(&ids))]),
    )?;
    let groups = graph.execute(
        "MATCH (e:Entity)-[:IN_GROUP]->(g:Group) WHERE e.id IN $ids \
         RETURN e.id, g.name, g.id ORDER BY g.name",
        &Parameters::from([("ids", graph::strings(&ids))]),
    )?;
    for row in groups.rows() {
        let (Some(id), Some(name)) = (text(&row[2]), text(&row[1])) else {
            continue;
        };
        if !map.groups.iter().any(|group| group.id == id) {
            map.groups.push(MapGroup {
                id,
                name,
                names: Vec::new(),
                part_of: Vec::new(),
            });
        }
    }
    let group_ids: Vec<String> = map.groups.iter().map(|group| group.id.clone()).collect();
    let names = graph.execute(
        "MATCH (n:GroupName)-[:NAME_OF*1..]->(g:Group) WHERE g.id IN $ids \
         RETURN g.id, n.id, n.name ORDER BY n.id",
        &Parameters::from([("ids", graph::strings(&group_ids))]),
    )?;
    for group in &mut map.groups {
        group.part_of = wholes(&parts, &group.id, true);
        group.names = names
            .rows()
            .iter()
            .filter(|row| text(&row[0]).as_deref() == Some(group.id.as_str()))
            .filter_map(|row| Some((text(&row[1])?, text(&row[2])?)))
            .collect();
    }
    for entity in &mut map.entities {
        entity.part_of = wholes(&parts, &entity.id, false);
        entity.groups = groups
            .rows()
            .iter()
            .filter(|row| text(&row[0]).as_deref() == Some(entity.id.as_str()))
            .filter_map(|row| text(&row[1]))
            .collect();
        entity.pc = entity.kind == "thing" && pcs.contains(&entity.name);
        entity.aliases = aliases
            .rows()
            .iter()
            .filter(|row| text(&row[0]).as_deref() == Some(entity.id.as_str()))
            .filter_map(|row| Some((text(&row[1])?, text(&row[2])?)))
            .collect();
    }
    Ok(map)
}

fn wholes(parts: &[Tie], id: &str, group: bool) -> Vec<String> {
    let mut wholes: Vec<String> = parts
        .iter()
        .filter(|tie| tie.part == id && tie.group == group)
        .map(|tie| tie.of.clone())
        .collect();
    wholes.sort();
    wholes
}

fn add_wholes(graph: &Graph, map: &mut MemoryMap, parts: &[Tie]) -> Result<(), String> {
    if parts.is_empty() {
        return Ok(());
    }
    loop {
        let ids: Vec<String> = map
            .entities
            .iter()
            .map(|entity| entity.id.clone())
            .collect();
        let groups = graph::ids(&graph.execute(
            "MATCH (e:Entity)-[:IN_GROUP]->(g:Group) WHERE e.id IN $ids RETURN DISTINCT g.id",
            &Parameters::from([("ids", graph::strings(&ids))]),
        )?)?;
        let mut lacking: Vec<String> = parts
            .iter()
            .filter(|tie| {
                if tie.group {
                    groups.contains(&tie.part)
                } else {
                    ids.contains(&tie.part)
                }
            })
            .map(|tie| tie.of.clone())
            .filter(|of| !ids.contains(of))
            .collect();
        lacking.sort();
        lacking.dedup();
        if lacking.is_empty() {
            return Ok(());
        }
        let found = graph.execute(
            "MATCH (e:Entity) WHERE e.id IN $ids RETURN e.id, e.kind, e.name ORDER BY e.id",
            &Parameters::from([("ids", graph::strings(&lacking))]),
        )?;
        let before = map.entities.len();
        for row in found.rows() {
            if let (Some(id), Some(kind), Some(name)) =
                (text(&row[0]), text(&row[1]), text(&row[2]))
            {
                map.entities.push(MapEntity {
                    id,
                    kind,
                    name,
                    pc: false,
                    aliases: Vec::new(),
                    groups: Vec::new(),
                    part_of: Vec::new(),
                });
            }
        }
        if map.entities.len() == before {
            return Ok(());
        }
    }
}

#[cfg(test)]
#[path = "map.test.rs"]
mod tests;
