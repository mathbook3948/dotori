use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::super::graph;
use super::super::graph::Graph;
use super::super::graph::fail;
use super::super::graph::text;
use super::EntityName;
use super::NewFact;
use super::new_id;

/// Puts `fact` in memory within `tx` under the number `id`, ending `old` when it replaces it, and
/// gives its number. A fact with the same words as one that has not ended rests on these records
/// too instead, and its number is given.
pub(crate) fn put_in(
    tx: &mut WriteTransaction<'_>,
    id: &str,
    old: Option<&str>,
    fact: &NewFact,
    words: &str,
    vector: Option<(String, Vec<f32>)>,
    created_ms: i64,
) -> Result<String, String> {
    let held = graph::ids(
        &tx.execute(
            "MATCH (r:Record) WHERE r.id IN $ids RETURN r.id",
            &Parameters::from([("ids", graph::strings(&fact.evidence))]),
        )
        .map_err(fail)?,
    )?;
    if let Some(missing) = fact.evidence.iter().find(|id| !held.contains(id)) {
        return Err(format!("record {missing} is not in memory"));
    }
    if let Some(old) = old
        && tx
            .execute(
                "MATCH (f:Fact {id: $id}) RETURN f.id",
                &Parameters::from([("id", old)]),
            )
            .map_err(fail)?
            .rows()
            .is_empty()
    {
        return Err(format!("there is no fact {old}"));
    }
    if old.is_none()
        && let Some(same) = graph::ids(
            &tx.execute(
                concat!(
                    "MATCH (f:Fact {text: $text}) WHERE ",
                    graph::live!(),
                    " RETURN f.id LIMIT 1"
                ),
                &Parameters::from([("text", Value::from(fact.text.as_str())), graph::now()]),
            )
            .map_err(fail)?,
        )?
        .pop()
    {
        rest_on(tx, &same, fact)?;
        return Ok(same);
    }
    let (model, vector) = match vector {
        Some((model, vector)) => (Value::from(model), graph::vector_value(&vector)),
        None => (Value::Null, Value::Null),
    };
    tx.execute(
        "INSERT (:Fact {id: $id, text: $text, words: $words, vector: $vector, model: $model, \
         valid_from_ms: $from, source: $source, created_ms: $created, style: $style})",
        &Parameters::from([
            ("id", Value::from(id)),
            ("text", Value::from(fact.text.as_str())),
            ("words", Value::from(words)),
            ("vector", vector),
            ("model", model),
            ("from", Value::from(fact.valid_from_ms)),
            ("source", Value::from(fact.source.name())),
            ("created", Value::from(created_ms)),
            ("style", Value::from(fact.style)),
        ]),
    )
    .map_err(fail)?;
    tx.execute(
        "MATCH (f:Fact {id: $id}), (r:Record) WHERE r.id IN $ids INSERT (f)-[:EVIDENCE]->(r)",
        &Parameters::from([
            ("id", Value::from(id)),
            ("ids", graph::strings(&fact.evidence)),
        ]),
    )
    .map_err(fail)?;
    link_entities(tx, id, fact)?;
    if let Some(old) = old {
        replace(tx, id, old)?;
    }
    Ok(id.to_owned())
}

/// Has the fact `id` rest on the records of `fact`, which says the same, and names what it names.
pub(crate) fn rest_on(
    tx: &mut WriteTransaction<'_>,
    id: &str,
    fact: &NewFact,
) -> Result<(), String> {
    let rests_on = graph::ids(
        &tx.execute(
            "MATCH (:Fact {id: $id})-[:EVIDENCE]->(r:Record) RETURN r.id",
            &Parameters::from([("id", id)]),
        )
        .map_err(fail)?,
    )?;
    let more: Vec<String> = fact
        .evidence
        .iter()
        .filter(|id| !rests_on.contains(id))
        .cloned()
        .collect();
    tx.execute(
        "MATCH (f:Fact {id: $id}), (r:Record) WHERE r.id IN $ids INSERT (f)-[:EVIDENCE]->(r)",
        &Parameters::from([("id", Value::from(id)), ("ids", graph::strings(&more))]),
    )
    .map_err(fail)?;
    link_entities(tx, id, fact)
}

/// Has the fact `new` take the place of the fact `old`, which ends as `new` became true, or as it
/// began itself when `new` was true before it.
pub(crate) fn replace(tx: &mut WriteTransaction<'_>, new: &str, old: &str) -> Result<(), String> {
    tx.execute(
        "MATCH (new:Fact {id: $new}), (old:Fact {id: $old}) \
         INSERT (new)-[:SUPERSEDES]->(old) \
         SET old.valid_to_ms = coalesce(old.valid_to_ms, \
         CASE WHEN new.valid_from_ms < old.valid_from_ms THEN old.valid_from_ms \
         ELSE new.valid_from_ms END)",
        &Parameters::from([("new", new), ("old", old)]),
    )
    .map_err(fail)?;
    Ok(())
}

fn link_entities(tx: &mut WriteTransaction<'_>, id: &str, fact: &NewFact) -> Result<(), String> {
    for (naming, entities) in [("ABOUT", &fact.about), ("MENTIONS", &fact.mentions)] {
        for entity in entities {
            let (entity, via) = entity_id(tx, entity)?;
            super::super::alias::link(tx, naming, id, &entity, via.as_deref())?;
        }
    }
    Ok(())
}

pub(crate) fn entity_id(
    tx: &mut WriteTransaction<'_>,
    entity: &EntityName,
) -> Result<(String, Option<String>), String> {
    let named = Parameters::from([
        ("kind", entity.kind.as_str()),
        ("name", entity.name.as_str()),
    ]);
    let found = tx
        .execute(
            "MATCH (e:Entity {kind: $kind, name: $name}) RETURN e.id LIMIT 1",
            &named,
        )
        .map_err(fail)?;
    if let Some(id) = found.rows().first().and_then(|row| text(&row[0])) {
        return Ok((id, None));
    }
    let found = tx
        .execute(
            "MATCH (a:Alias {name: $name})-[:ALIAS_OF*1..]->(e:Entity) \
             WHERE e.kind = $kind OR a.kind = $kind RETURN e.id, a.id LIMIT 1",
            &named,
        )
        .map_err(fail)?;
    if let Some((id, alias)) = found
        .rows()
        .first()
        .and_then(|row| Some((text(&row[0])?, text(&row[1])?)))
    {
        return Ok((id, Some(alias)));
    }
    let id = new_id();
    tx.execute(
        "INSERT (:Entity {id: $id, kind: $kind, name: $name})",
        &Parameters::from([
            ("id", id.as_str()),
            ("kind", entity.kind.as_str()),
            ("name", entity.name.as_str()),
        ]),
    )
    .map_err(fail)?;
    Ok((id, None))
}

impl Graph {
    pub(super) fn insert_fact(
        &self,
        old: Option<&str>,
        fact: &NewFact,
        words: &str,
        vector: Option<(String, Vec<f32>)>,
        created_ms: i64,
    ) -> Result<String, String> {
        let mut tx = self.begin_write()?;
        let id = put_in(&mut tx, &new_id(), old, fact, words, vector, created_ms)?;
        tx.commit().map_err(fail)?;
        Ok(id)
    }
}
