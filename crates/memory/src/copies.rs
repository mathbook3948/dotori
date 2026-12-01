//! Vectors the PC that makes them shares with the owner's other PCs, so the embedding is paid
//! once. A PC asks for the vectors made since the last ones it got, in the order they were made,
//! and keeps them until their records reach its own graph.

use rhizodb::Parameters;
use rhizodb::Value;

use super::Memory;
use super::graph;
use super::graph::Graph;
use super::graph::fail;
use super::graph::floats;
use super::graph::int;
use super::graph::text;
use super::raw;

const SHARED_BATCH: i64 = 200;
const MERGE_BATCH: i64 = 500;

/// One vector as it moves between the owner's PCs: the record it is for, the model that made
/// it, and its numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedVector {
    pub record: String,
    pub model: String,
    pub vector: Vec<f32>,
}

impl Memory {
    /// The vectors made here after the `after`th one in the graph named `graph`, the place of the
    /// last one given, and this graph's name. A graph made again since starts from the first.
    pub fn vectors_made_after(
        &self,
        graph: &str,
        after: i64,
    ) -> Result<(Vec<SharedVector>, i64, String), String> {
        let mut state = self.lock();
        let held = self.writable(&mut state)?;
        let name = held.meta()?.graph;
        let after = if graph == name { after } else { 0 };
        let found = held.execute(
            "MATCH (r:Record) WHERE r.vector_n > $after \
             RETURN r.vector_n, r.id, r.model, r.vector ORDER BY r.vector_n LIMIT $count",
            &Parameters::from([
                ("after", Value::from(after)),
                ("count", Value::from(SHARED_BATCH)),
            ]),
        )?;
        let last = found
            .rows()
            .last()
            .and_then(|row| int(&row[0]))
            .unwrap_or(after);
        let shared = found
            .rows()
            .iter()
            .filter_map(|row| {
                Some(SharedVector {
                    record: text(&row[1])?,
                    model: text(&row[2])?,
                    vector: floats(&row[3])?,
                })
            })
            .collect();
        Ok((shared, last, name))
    }

    /// Keeps vectors from the PC `from` until their records are in the graph here, and how far
    /// this PC got with that PC's graph `graph`. A vector of a record the raw record forgot is not
    /// kept.
    pub fn keep_copied_vectors(
        &self,
        from: &str,
        vectors: &[SharedVector],
        graph: &str,
        upto: i64,
    ) -> Result<(), String> {
        let records: Vec<String> = vectors.iter().map(|one| one.record.clone()).collect();
        let forgotten = raw::forgotten(&self.config.record, &records)
            .map_err(|error| format!("the raw record: {error}"))?;
        let rows: Vec<Value> = vectors
            .iter()
            .filter(|one| !forgotten.contains(&one.record))
            .map(|one| {
                graph::map([
                    ("record", Value::from(one.record.as_str())),
                    ("model", Value::from(one.model.as_str())),
                    ("vector", graph::vector_value(&one.vector)),
                ])
            })
            .collect();
        let mut state = self.lock();
        let held = self.writable(&mut state)?;
        let mut tx = held.begin_write()?;
        tx.execute(
            "UNWIND $rows AS row MERGE (c:CopiedVector {record: row.record, model: row.model}) \
             SET c.vector = row.vector",
            &Parameters::from([("rows", Value::List(rows))]),
        )
        .map_err(fail)?;
        tx.execute(
            "MERGE (s:VectorSource {key: $from}) SET s.upto = $upto, s.graph = $graph",
            &Parameters::from([
                ("from", Value::from(from)),
                ("upto", Value::from(upto)),
                ("graph", Value::from(graph)),
            ]),
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)
    }

    /// How far this PC got with the vectors of the PC `from`, and the name of that PC's graph
    /// then.
    pub fn copied_upto(&self, from: &str) -> Result<(i64, String), String> {
        let mut state = self.lock();
        let held = self.writable(&mut state)?;
        let found = held.execute(
            "MATCH (s:VectorSource {key: $from}) RETURN s.upto, s.graph",
            &Parameters::from([("from", from)]),
        )?;
        Ok(found
            .rows()
            .first()
            .map(|row| (int(&row[0]).unwrap_or(0), text(&row[1]).unwrap_or_default()))
            .unwrap_or_default())
    }
}

impl Graph {
    /// Moves vectors of `model` another PC made onto their records once they are here. Copies of
    /// other models are dropped once their records are here. Says whether any moved.
    pub(crate) fn merge_copies(&self, model: &str) -> Result<bool, String> {
        self.execute(
            "MATCH (c:CopiedVector) WHERE c.model <> $model \
             AND EXISTS { MATCH (r:Record) WHERE r.id = c.record } DELETE c",
            &Parameters::from([("model", model)]),
        )?;
        let mut merged = false;
        loop {
            let found = self.execute(
                "MATCH (c:CopiedVector {model: $model}) MATCH (r:Record {id: c.record}) \
                 RETURN c.record, c.vector LIMIT $count",
                &Parameters::from([
                    ("model", Value::from(model)),
                    ("count", Value::from(MERGE_BATCH)),
                ]),
            )?;
            let copies: Vec<(String, Vec<f32>)> = found
                .rows()
                .iter()
                .filter_map(|row| Some((text(&row[0])?, floats(&row[1])?)))
                .collect();
            let Some((_, first)) = copies.first() else {
                return Ok(merged);
            };
            let meta = self.meta()?;
            let width = match meta.dimension {
                Some(dimension) if meta.model.as_deref() == Some(model) => dimension,
                _ => first.len(),
            };
            let fitting: Vec<&(String, Vec<f32>)> = copies
                .iter()
                .filter(|(_, vector)| vector.len() == width)
                .collect();
            if let Some((_, first)) = fitting.first() {
                self.ready_for_vectors(model, first.len())?;
            }
            let mut tx = self.begin_write()?;
            let mut n =
                graph::meta_in(&tx.execute(graph::META, &Parameters::new()).map_err(fail)?)?
                    .vector_n;
            let rows: Vec<Value> = fitting
                .iter()
                .map(|(record, vector)| {
                    n += 1;
                    graph::map([
                        ("id", Value::from(record.as_str())),
                        ("vector", graph::vector_value(vector)),
                        ("n", Value::from(n)),
                    ])
                })
                .collect();
            tx.execute(
                "UNWIND $rows AS row MATCH (r:Record {id: row.id}) \
                 SET r.vector = row.vector, r.model = $model, r.vector_n = row.n",
                &Parameters::from([("rows", Value::List(rows)), ("model", Value::from(model))]),
            )
            .map_err(fail)?;
            let records: Vec<String> = copies.iter().map(|(record, _)| record.clone()).collect();
            tx.execute(
                "MATCH (c:CopiedVector {model: $model}) WHERE c.record IN $records DELETE c",
                &Parameters::from([
                    ("model", Value::from(model)),
                    ("records", graph::strings(&records)),
                ]),
            )
            .map_err(fail)?;
            tx.execute(
                "MATCH (m:Meta) SET m.vector_n = $n",
                &Parameters::from([("n", n)]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)?;
            merged |= !fitting.is_empty();
        }
    }
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;
