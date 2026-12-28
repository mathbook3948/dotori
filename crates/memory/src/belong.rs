//! What belongs to what in memory, changed when the owner says so: a team that is part of a
//! company, a person in a group, a fact about a trip. The owner names things the way memory
//! already holds them, so a name is looked up among the entities and groups there, also when
//! it is spaced or cased another way, and one that memory lacks comes back with the names near
//! it.
//!
//! A fact about an entity and an entity in a group are the ties memory already had. An entity or
//! a group that is part of an entity is held by the ids the two had when it was said, like what
//! was split apart, since a joined entity or group is gone: the tie follows either into
//! whatever takes it in, and comes back with it when it is split off again.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::QueryResult;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::text;

/// The kind a name is asked by when it is a group's.
pub const GROUP: &str = "group";
const NEAR: usize = 8;
const MIN_WORD: usize = 2;
const NAMINGS: [&str; 2] = ["ABOUT", "MENTIONS"];

/// A name the owner uses, with its kind when they gave one: an entity's kind, or [`GROUP`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Called {
    pub kind: Option<String>,
    pub name: String,
}

/// What a name names in memory.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Thing {
    Entity {
        id: String,
        kind: String,
        name: String,
    },
    Group {
        id: String,
        name: String,
    },
}

impl Thing {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Entity { id, .. } | Self::Group { id, .. } => id,
        }
    }

    /// Its kind as [`Called`] asks by it.
    pub fn kind(&self) -> &str {
        match self {
            Self::Entity { kind, .. } => kind,
            Self::Group { .. } => GROUP,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Entity { name, .. } | Self::Group { name, .. } => name,
        }
    }
}

/// What the owner says belongs to something: a fact by its number or words from it, or
/// something they name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Member {
    Fact(String),
    Called(Called),
}

/// What turned out to belong, or not to belong any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    Fact { id: String, text: String },
    Thing(Thing),
}

/// A tie as it is after the owner's word on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Belonging {
    pub part: Held,
    pub of: Thing,
    /// Whether memory changed: false when it already was the way the owner said.
    pub changed: bool,
}

/// Why nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoBelonging {
    /// Memory holds nothing by this name. `near` are the names it holds that are like it.
    Unknown { name: String, near: Vec<Thing> },
    /// The name is more than one thing's.
    Several { name: String, found: Vec<Thing> },
    /// No one fact has this number or these words: none, or those in `near`.
    NoFact { fact: String, near: Vec<String> },
    /// The two names are one thing.
    Itself(Thing),
    /// What it would belong to, named second, is already a part of it, named first.
    Circle(Box<(Thing, Thing)>),
    /// A group is never part of a group.
    GroupInGroup,
    /// The two are not joined, since one is a group and the other is not.
    GroupAndThing(Box<(Thing, Thing)>),
    /// The new name is already this other thing's.
    Taken(Thing),
    /// A fact is about entities, not about a group.
    FactInGroup,
}

/// Something that is part of the entity `of`, by the ids the two have now.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Tie {
    pub(crate) part: String,
    pub(crate) group: bool,
    pub(crate) of: String,
}

pub(crate) trait Reads {
    fn read(&mut self, query: &str, parameters: &Parameters) -> Result<QueryResult, String>;
}

impl Reads for &Graph {
    fn read(&mut self, query: &str, parameters: &Parameters) -> Result<QueryResult, String> {
        self.execute(query, parameters)
    }
}

impl Reads for WriteTransaction<'_> {
    fn read(&mut self, query: &str, parameters: &Parameters) -> Result<QueryResult, String> {
        self.execute(query, parameters).map_err(fail)
    }
}

fn pairs(found: &QueryResult) -> HashMap<String, String> {
    found
        .rows()
        .iter()
        .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
        .collect()
}

struct Said {
    part: String,
    of: String,
    now: Tie,
}

fn said(reads: &mut impl Reads) -> Result<Vec<Said>, String> {
    let found = reads.read("MATCH (p:Part) RETURN p.part, p.of", &Parameters::new())?;
    let raw: Vec<(String, String)> = found
        .rows()
        .iter()
        .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
        .collect();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = raw
        .iter()
        .flat_map(|(part, of)| [part.clone(), of.clone()])
        .collect();
    let held = Parameters::from([("ids", graph::strings(&ids))]);
    let mut entities = pairs(&reads.read(
        "MATCH (e:Entity) WHERE e.id IN $ids RETURN e.id, e.id AS now",
        &held,
    )?);
    entities.extend(pairs(&reads.read(
        "MATCH (a:Alias)-[:ALIAS_OF*1..]->(e:Entity) WHERE a.entity IN $ids \
         RETURN a.entity, e.id",
        &held,
    )?));
    let mut groups = pairs(&reads.read(
        "MATCH (g:Group) WHERE g.id IN $ids RETURN g.id, g.id AS now",
        &held,
    )?);
    groups.extend(pairs(&reads.read(
        "MATCH (n:GroupName)-[:NAME_OF*1..]->(g:Group) WHERE n.group IN $ids \
         RETURN n.group, g.id",
        &held,
    )?));
    Ok(raw
        .into_iter()
        .filter_map(|(part, of)| {
            let now = entities.get(&of)?.clone();
            let (id, group) = match entities.get(&part) {
                Some(id) => (id.clone(), false),
                None => (groups.get(&part)?.clone(), true),
            };
            (id != now).then_some(Said {
                part,
                of,
                now: Tie {
                    part: id,
                    group,
                    of: now,
                },
            })
        })
        .collect())
}

/// Every part-of tie between what memory holds now, each once.
pub(crate) fn ties(reads: &mut impl Reads) -> Result<Vec<Tie>, String> {
    let mut ties: Vec<Tie> = said(reads)?.into_iter().map(|said| said.now).collect();
    let mut seen = HashSet::new();
    ties.retain(|tie| seen.insert(tie.clone()));
    Ok(ties)
}

pub(crate) fn above(ties: &[Tie], id: &str) -> HashSet<String> {
    let mut found: HashSet<String> = HashSet::new();
    let mut next = vec![id.to_owned()];
    while let Some(part) = next.pop() {
        for tie in ties.iter().filter(|tie| tie.part == part) {
            if found.insert(tie.of.clone()) {
                next.push(tie.of.clone());
            }
        }
    }
    found
}

/// The pairs among the entities `ids` where one is a part of the other, through any number of
/// ties, each with the smaller id first. Tidying never joins such a pair.
pub(crate) fn parted(graph: &Graph, ids: &[String]) -> Result<Vec<(String, String)>, String> {
    let ties = ties(&mut &*graph)?;
    let mut pairs = Vec::new();
    for id in ids {
        for of in above(&ties, id) {
            if ids.contains(&of) && of != *id {
                pairs.push((id.clone().min(of.clone()), id.clone().max(of)));
            }
        }
    }
    pairs.sort();
    pairs.dedup();
    Ok(pairs)
}

/// Erases the ties whose part or whole memory no longer holds.
pub(crate) fn erase_loose(tx: &mut WriteTransaction<'_>) -> Result<(), String> {
    tx.execute(
        "MATCH (p:Part) WHERE NOT (EXISTS { MATCH (e:Entity) WHERE e.id = p.of } \
         OR EXISTS { MATCH (a:Alias) WHERE a.entity = p.of }) \
         OR NOT (EXISTS { MATCH (e:Entity) WHERE e.id = p.part } \
         OR EXISTS { MATCH (a:Alias) WHERE a.entity = p.part } \
         OR EXISTS { MATCH (g:Group) WHERE g.id = p.part } \
         OR EXISTS { MATCH (n:GroupName) WHERE n.group = p.part }) DELETE p",
        &Parameters::new(),
    )
    .map_err(fail)?;
    Ok(())
}

fn squeezed(name: &str) -> String {
    name.chars()
        .filter(|letter| !letter.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn alike(called: &str, held: &str) -> bool {
    let (called, held) = (called.to_lowercase(), held.to_lowercase());
    let (a, b) = (squeezed(&called), squeezed(&held));
    if a.chars().count() >= MIN_WORD
        && b.chars().count() >= MIN_WORD
        && (a.contains(&b) || b.contains(&a))
    {
        return true;
    }
    called
        .split_whitespace()
        .filter(|word| word.chars().count() >= MIN_WORD)
        .any(|word| held.split_whitespace().any(|other| other == word))
}

pub(crate) fn once(things: impl Iterator<Item = Thing>) -> Vec<Thing> {
    let mut seen = HashSet::new();
    things
        .filter(|thing| seen.insert(thing.id().to_owned()))
        .collect()
}

pub(crate) fn named(reads: &mut impl Reads) -> Result<Vec<(Thing, String)>, String> {
    let mut named = Vec::new();
    for query in [
        "MATCH (e:Entity) RETURN e.id, e.kind, e.name, e.name AS called ORDER BY e.id",
        "MATCH (a:Alias)-[:ALIAS_OF*1..]->(e:Entity) RETURN e.id, e.kind, e.name, a.name \
         ORDER BY a.id",
    ] {
        for row in reads.read(query, &Parameters::new())?.rows() {
            if let (Some(id), Some(kind), Some(name), Some(called)) =
                (text(&row[0]), text(&row[1]), text(&row[2]), text(&row[3]))
            {
                named.push((Thing::Entity { id, kind, name }, called));
            }
        }
    }
    for query in [
        "MATCH (g:Group) RETURN g.id, g.name, g.name AS called ORDER BY g.id",
        "MATCH (n:GroupName)-[:NAME_OF*1..]->(g:Group) RETURN g.id, g.name, n.name ORDER BY n.id",
    ] {
        for row in reads.read(query, &Parameters::new())?.rows() {
            if let (Some(id), Some(name), Some(called)) =
                (text(&row[0]), text(&row[1]), text(&row[2]))
            {
                named.push((Thing::Group { id, name }, called));
            }
        }
    }
    Ok(named)
}

pub(crate) fn find(named: &[(Thing, String)], called: &Called) -> Result<Thing, NoBelonging> {
    let name = called.name.trim();
    let of_kind = |thing: &Thing| {
        called
            .kind
            .as_deref()
            .is_none_or(|kind| thing.kind() == kind)
    };
    let exact = once(
        named
            .iter()
            .filter(|(thing, held)| of_kind(thing) && held == name)
            .map(|(thing, _)| thing.clone()),
    );
    let mut found = if exact.is_empty() {
        let wanted = squeezed(name);
        once(
            named
                .iter()
                .filter(|(thing, held)| of_kind(thing) && squeezed(held) == wanted)
                .map(|(thing, _)| thing.clone()),
        )
    } else {
        exact
    };
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(NoBelonging::Unknown {
            name: name.to_owned(),
            near: once(
                named
                    .iter()
                    .filter(|(_, held)| alike(name, held))
                    .map(|(thing, _)| thing.clone()),
            )
            .into_iter()
            .take(NEAR)
            .collect(),
        }),
        _ => Err(NoBelonging::Several {
            name: name.to_owned(),
            found,
        }),
    }
}

fn fact_called(
    tx: &mut WriteTransaction<'_>,
    called: &str,
) -> Result<Result<(String, String), Vec<String>>, String> {
    let called = called.trim();
    for query in [
        "MATCH (f:Fact {id: $called}) RETURN f.id, f.text",
        concat!(
            "MATCH (f:Fact {text: $called}) WHERE ",
            graph::live!(),
            " RETURN f.id, f.text ORDER BY f.id LIMIT 1"
        ),
    ] {
        let found = tx
            .execute(
                query,
                &Parameters::from([("called", Value::from(called)), graph::now()]),
            )
            .map_err(fail)?;
        if let Some(fact) = found
            .rows()
            .first()
            .and_then(|row| Some((text(&row[0])?, text(&row[1])?)))
        {
            return Ok(Ok(fact));
        }
    }
    let found = tx
        .execute(
            concat!(
                "MATCH (f:Fact) WHERE f.text CONTAINS $called AND ",
                graph::live!(),
                " RETURN f.id, f.text ORDER BY f.id LIMIT 6"
            ),
            &Parameters::from([("called", Value::from(called)), graph::now()]),
        )
        .map_err(fail)?;
    let mut facts: Vec<(String, String)> = found
        .rows()
        .iter()
        .filter_map(|row| Some((text(&row[0])?, text(&row[1])?)))
        .collect();
    if called.is_empty() || facts.len() != 1 {
        return Ok(Err(facts.into_iter().map(|(_, text)| text).collect()));
    }
    Ok(facts.pop().ok_or_else(Vec::new))
}

fn fact_about(
    tx: &mut WriteTransaction<'_>,
    fact: &str,
    entity: &str,
    belongs: bool,
) -> Result<bool, String> {
    let pair = Parameters::from([("fact", fact), ("entity", entity)]);
    let held = !tx
        .execute(
            "MATCH (:Fact {id: $fact})-->(e:Entity {id: $entity}) RETURN e.id",
            &pair,
        )
        .map_err(fail)?
        .rows()
        .is_empty();
    if held == belongs {
        return Ok(false);
    }
    if belongs {
        super::alias::link(tx, "ABOUT", fact, entity, None)?;
        return Ok(true);
    }
    for naming in NAMINGS {
        tx.execute(
            &format!(
                "MATCH (:Fact {{id: $fact}})-[l:{naming}]->(:Entity {{id: $entity}}) DELETE l"
            ),
            &pair,
        )
        .map_err(fail)?;
    }
    super::alias::forget_shared(tx, entity, fact)?;
    graph::erase_orphans(tx)?;
    Ok(true)
}

fn in_group(
    tx: &mut WriteTransaction<'_>,
    entity: &str,
    group: &str,
    name: &str,
    belongs: bool,
) -> Result<bool, String> {
    let held = !tx
        .execute(
            "MATCH (e:Entity {id: $entity})-[:IN_GROUP]->(:Group {id: $group}) RETURN e.id",
            &Parameters::from([("entity", entity), ("group", group)]),
        )
        .map_err(fail)?
        .rows()
        .is_empty();
    if held == belongs {
        return Ok(false);
    }
    if belongs {
        super::group::let_in(tx, entity, group)?;
    } else {
        super::group::leave(tx, entity, name)?;
    }
    Ok(true)
}

fn part_of(
    tx: &mut WriteTransaction<'_>,
    part: &Thing,
    of: &Thing,
    belongs: bool,
) -> Result<Result<bool, NoBelonging>, String> {
    let said = said(tx)?;
    let now: Vec<Tie> = said.iter().map(|said| said.now.clone()).collect();
    let same = |tie: &Tie| tie.part == part.id() && tie.of == of.id();
    let held = now.iter().any(same);
    if held == belongs {
        return Ok(Ok(false));
    }
    if !belongs {
        for said in said.iter().filter(|said| same(&said.now)) {
            tx.execute(
                "MATCH (p:Part {part: $part, of: $of}) DELETE p",
                &Parameters::from([("part", said.part.as_str()), ("of", said.of.as_str())]),
            )
            .map_err(fail)?;
        }
        return Ok(Ok(true));
    }
    if above(&now, of.id()).contains(part.id()) {
        return Ok(Err(NoBelonging::Circle(Box::new((
            part.clone(),
            of.clone(),
        )))));
    }
    tx.execute(
        "INSERT (:Part {part: $part, of: $of})",
        &Parameters::from([("part", part.id()), ("of", of.id())]),
    )
    .map_err(fail)?;
    Ok(Ok(true))
}

fn belong_in(
    tx: &mut WriteTransaction<'_>,
    part: &Member,
    of: &Called,
    belongs: bool,
) -> Result<Result<Belonging, NoBelonging>, String> {
    let named = named(tx)?;
    let of = match find(&named, of) {
        Ok(of) => of,
        Err(none) => return Ok(Err(none)),
    };
    let part = match part {
        Member::Fact(called) => {
            let (id, text) = match fact_called(tx, called)? {
                Ok(fact) => fact,
                Err(near) => {
                    return Ok(Err(NoBelonging::NoFact {
                        fact: called.trim().to_owned(),
                        near,
                    }));
                }
            };
            let Thing::Entity { id: entity, .. } = &of else {
                return Ok(Err(NoBelonging::FactInGroup));
            };
            let changed = fact_about(tx, &id, entity, belongs)?;
            return Ok(Ok(Belonging {
                part: Held::Fact { id, text },
                of,
                changed,
            }));
        }
        Member::Called(called) => match find(&named, called) {
            Ok(part) => part,
            Err(none) => return Ok(Err(none)),
        },
    };
    if part.id() == of.id() {
        return Ok(Err(NoBelonging::Itself(of)));
    }
    let changed = match (&part, &of) {
        (Thing::Group { .. }, Thing::Group { .. }) => return Ok(Err(NoBelonging::GroupInGroup)),
        (Thing::Entity { id, .. }, Thing::Group { id: group, name }) => {
            in_group(tx, id, group, name, belongs)?
        }
        (_, Thing::Entity { .. }) => match part_of(tx, &part, &of, belongs)? {
            Ok(changed) => changed,
            Err(none) => return Ok(Err(none)),
        },
    };
    Ok(Ok(Belonging {
        part: Held::Thing(part),
        of,
        changed,
    }))
}

impl Memory {
    /// Makes `part` belong to what the owner calls `of`, or no longer belong to it when
    /// `belongs` is false: a fact is about an entity, an entity is in a group, and an entity or
    /// a group is part of an entity. An entity the owner once took out of a group goes back in
    /// when they say so, and one taken out here stays out of it.
    pub async fn belong(
        self: &Arc<Self>,
        part: Member,
        of: Called,
        belongs: bool,
    ) -> Result<Result<Belonging, NoBelonging>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let graph = memory.writable(&mut state)?;
            let mut tx = graph.begin_write()?;
            let done = belong_in(&mut tx, &part, &of, belongs)?;
            if matches!(&done, Ok(belonging) if belonging.changed) {
                tx.commit().map_err(fail)?;
            }
            Ok(done)
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(test)]
#[path = "belong.test.rs"]
mod tests;
