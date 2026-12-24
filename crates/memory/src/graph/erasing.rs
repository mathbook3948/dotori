//! Forgetting: erasing records and facts by number, and the entities no fact is about any
//! more.

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Graph;
use super::META;
use super::meta_in;
use super::moved;
use super::values::fail;
use super::values::ids;
use super::values::int;
use super::values::strings;

/// Erases the record nodes `ids`, every fact that rests on them alone, and what only those
/// facts held. A fact that rests on other records too keeps them. Says whether anything went.
pub(crate) fn erase_records(tx: &mut WriteTransaction<'_>, ids: &[String]) -> Result<bool, String> {
    if ids.is_empty() {
        return Ok(false);
    }
    let ids = Parameters::from([("ids", strings(ids))]);
    let facts = tx
        .execute(
            "MATCH (f:Fact)-[:ABSORBS*0..]->(:Fact)-[:EVIDENCE]->(r:Record) WHERE r.id IN $ids \
             WITH DISTINCT f WHERE NOT EXISTS { \
             MATCH (f)-[:ABSORBS*0..]->(:Fact)-[:EVIDENCE]->(o:Record) WHERE NOT o.id IN $ids } \
             DETACH DELETE f RETURN count(*)",
            &ids,
        )
        .map_err(fail)?;
    tx.execute(
        "MATCH (c:Chunk) WHERE c.record IN $ids DETACH DELETE c",
        &ids,
    )
    .map_err(fail)?;
    let records = tx
        .execute(
            "MATCH (r:Record) WHERE r.id IN $ids DETACH DELETE r RETURN count(*)",
            &ids,
        )
        .map_err(fail)?;
    erase_orphans(tx)?;
    Ok([facts, records].iter().any(|counted| {
        counted
            .rows()
            .first()
            .and_then(|row| int(&row[0]))
            .is_some_and(|counted| counted > 0)
    }))
}

/// Erases the facts `ids` and what only they held, and keeps their numbers, so a PC that wrote
/// the graph while cut off does not put them back. Says whether any was there.
pub(crate) fn erase_facts(tx: &mut WriteTransaction<'_>, ids: &[String]) -> Result<bool, String> {
    let ids = super::super::absorb::with_absorbed(tx, ids)?;
    let held = self::ids(
        &tx.execute(
            "MATCH (f:Fact) WHERE f.id IN $ids RETURN f.id",
            &Parameters::from([("ids", strings(&ids))]),
        )
        .map_err(fail)?,
    )?;
    if held.is_empty() {
        return Ok(false);
    }
    let held = Parameters::from([("ids", strings(&held))]);
    tx.execute("MATCH (f:Fact) WHERE f.id IN $ids DETACH DELETE f", &held)
        .map_err(fail)?;
    erase_orphans(tx)?;
    tx.execute("UNWIND $ids AS id INSERT (:ErasedFact {id: id})", &held)
        .map_err(fail)?;
    tx.execute(
        "MATCH (m:Meta) SET m.erased = coalesce(m.erased, 0) + 1",
        &Parameters::new(),
    )
    .map_err(fail)?;
    Ok(true)
}

/// Erases the entities no fact is about or mentions any more, with their aliases.
pub(crate) fn erase_orphans(tx: &mut WriteTransaction<'_>) -> Result<(), String> {
    tx.execute(
        "MATCH (e:Entity) WHERE NOT EXISTS { MATCH (:Fact)-->(e) } \
         OPTIONAL MATCH (a:Alias)-[:ALIAS_OF*1..]->(e) DETACH DELETE a, e",
        &Parameters::new(),
    )
    .map_err(fail)?;
    tx.execute(
        "MATCH (p:Apart) WHERE NOT (EXISTS { MATCH (e:Entity) WHERE e.id = p.a } \
         OR EXISTS { MATCH (a:Alias) WHERE a.entity = p.a }) \
         OR NOT (EXISTS { MATCH (e:Entity) WHERE e.id = p.b } \
         OR EXISTS { MATCH (a:Alias) WHERE a.entity = p.b }) DELETE p",
        &Parameters::new(),
    )
    .map_err(fail)?;
    tx.execute(
        "MATCH (g:Group) WHERE NOT EXISTS { MATCH (:Entity)-[:IN_GROUP]->(g) } \
         OPTIONAL MATCH (n:GroupName)-[:NAME_OF*1..]->(g) DETACH DELETE n, g",
        &Parameters::new(),
    )
    .map_err(fail)?;
    tx.execute(
        "MATCH (o:Outside) WHERE NOT (EXISTS { MATCH (e:Entity) WHERE e.id = o.entity } \
         OR EXISTS { MATCH (a:Alias) WHERE a.entity = o.entity }) DELETE o",
        &Parameters::new(),
    )
    .map_err(fail)?;
    tx.execute(
        "MATCH (p:GroupApart) WHERE NOT (EXISTS { MATCH (g:Group) WHERE g.id = p.a } \
         OR EXISTS { MATCH (n:GroupName) WHERE n.group = p.a }) \
         OR NOT (EXISTS { MATCH (g:Group) WHERE g.id = p.b } \
         OR EXISTS { MATCH (n:GroupName) WHERE n.group = p.b }) DELETE p",
        &Parameters::new(),
    )
    .map_err(fail)?;
    super::super::belong::erase_loose(tx)?;
    Ok(())
}

impl Graph {
    /// Erases the records `ids` of a writer's year of the raw record, its cursor `place`, and
    /// moves that cursor of forgotten rows to `n`. Says whether anything left the graph.
    pub(crate) fn forget(&self, place: &str, n: i64, ids: &[String]) -> Result<bool, String> {
        let mut tx = self.begin_write()?;
        let meta = meta_in(&tx.execute(META, &Parameters::new()).map_err(fail)?)?;
        let erased = erase_records(&mut tx, ids)?;
        tx.execute(
            "MATCH (m:Meta) SET m.forgotten = $forgotten, m.erased = $erased",
            &Parameters::from([
                ("forgotten", strings(&moved(&meta.forgotten, place, n))),
                ("erased", Value::from(meta.erased + i64::from(erased))),
            ]),
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)?;
        Ok(erased)
    }
}
