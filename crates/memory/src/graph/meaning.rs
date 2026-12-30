//! Search by meaning: the embedding model and chunking in use, storing record and fact vectors,
//! and the nearest-neighbor queries over them.

use rhizodb::ErrorKind;
use rhizodb::IndexTarget;
use rhizodb::Parameters;
use rhizodb::QueryResult;
use rhizodb::Value;
use rhizodb::VectorMetric;
use rhizodb::WriteTransaction;

use super::super::chunks;
use super::CHUNKING;
use super::Graph;
use super::META;
use super::Meta;
use super::Waiting;
use super::meta_in;
use super::values::count_value;
use super::values::fail;
use super::values::ids;
use super::values::int;
use super::values::map;
use super::values::strings;
use super::values::text;
use super::values::vector_value;

/// What a record says as it is embedded, with who said it.
pub(crate) fn spoken(sender: Option<&str>, said: &str) -> String {
    match sender {
        Some(sender) => format!("{sender}: {said}"),
        None => said.to_owned(),
    }
}

const CLEAR_BATCH: i64 = 500;
const VECTOR_INDEXES: [(&str, &str); 3] = [
    ("record_vectors", "Record"),
    ("chunk_vectors", "Chunk"),
    ("fact_vectors", "Fact"),
];

fn first_vectors(meta: &Meta, model: &str, dimension: usize) -> Result<bool, String> {
    if meta.model.as_deref() != Some(model) {
        return Err(String::from("the graph keeps vectors of another model now"));
    }
    if !meta.cleared {
        return Err(String::from(
            "the graph is still dropping vectors of another model",
        ));
    }
    match meta.dimension {
        Some(kept) if kept == dimension => Ok(false),
        Some(_) => Err(String::from(
            "the embedding made vectors of another length than before",
        )),
        None => Ok(true),
    }
}

pub(super) fn vector_indexes(
    tx: &mut WriteTransaction<'_>,
    dimension: usize,
) -> Result<(), String> {
    for (name, label) in VECTOR_INDEXES {
        tx.create_vector_index(
            name,
            IndexTarget::Label(label),
            "vector",
            dimension,
            VectorMetric::Cosine,
        )
        .map_err(fail)?;
    }
    Ok(())
}

impl Graph {
    /// Names `model` in a graph that never kept a vector, where there is nothing to clear. A graph
    /// of another model stays as it is until `use_model` clears it.
    pub(crate) fn name_first_model(&self, model: &str) -> Result<(), String> {
        if self.meta()?.model.is_some() {
            return Ok(());
        }
        self.execute(
            "MATCH (m:Meta) WHERE m.model IS NULL SET m.model = $model, m.cleared = true, \
             m.dimension = NULL, m.vector_done = 0, m.chunking = $chunking",
            &Parameters::from([
                ("model", Value::from(model)),
                ("chunking", Value::from(CHUNKING)),
            ]),
        )?;
        Ok(())
    }

    /// Makes `model` the model of the graph's vectors. Another model's vectors are dropped,
    /// with their indexes, and every record waits for a vector again.
    pub(crate) fn use_model(&self, model: &str) -> Result<(), String> {
        let meta = self.meta()?;
        if meta.model.as_deref() == Some(model) && meta.cleared {
            return Ok(());
        }
        if meta.model.as_deref() != Some(model) {
            for (name, _) in VECTOR_INDEXES {
                self.db.drop_index(name).map_err(fail)?;
            }
            self.execute(
                "MATCH (m:Meta) SET m.model = $model, m.cleared = false, m.dimension = NULL, \
                 m.vector_done = 0, m.chunking = $chunking",
                &Parameters::from([
                    ("model", Value::from(model)),
                    ("chunking", Value::from(CHUNKING)),
                ]),
            )?;
        }
        let model = Parameters::from([
            ("model", Value::from(model)),
            ("count", Value::from(CLEAR_BATCH)),
        ]);
        for clear in [
            "MATCH (r:Record) WHERE r.model IS NOT NULL AND r.model <> $model WITH r LIMIT $count \
             SET r.vector = NULL, r.model = NULL, r.vector_n = NULL RETURN count(r)",
            "MATCH (f:Fact) WHERE f.model IS NOT NULL AND f.model <> $model WITH f LIMIT $count \
             SET f.vector = NULL, f.model = NULL RETURN count(f)",
            "MATCH (f:Fact) WHERE f.cue_model IS NOT NULL AND f.cue_model <> $model WITH f \
             LIMIT $count SET f.cue_vectors = NULL, f.home_vectors = NULL, f.cue_model = NULL RETURN count(f)",
            "MATCH (c:Chunk) WHERE c.model <> $model WITH c LIMIT $count \
             DETACH DELETE c RETURN count(*)",
        ] {
            while self
                .execute(clear, &model)?
                .rows()
                .first()
                .and_then(|row| int(&row[0]))
                .is_some_and(|cleared| cleared > 0)
            {}
        }
        self.execute("MATCH (m:Meta) SET m.cleared = true", &Parameters::new())?;
        Ok(())
    }

    /// Cuts record vectors into pieces the way `CHUNKING` says. A record that may be longer than
    /// one piece waits for its vectors again, and one that is surely one piece keeps its vector.
    pub(crate) fn use_chunking(&self) -> Result<(), String> {
        if self.meta()?.chunking >= CHUNKING {
            return Ok(());
        }
        let mut after = 0;
        loop {
            let found = self.execute(
                "MATCH (r:Record) WHERE r.seq > $after AND r.model IS NOT NULL \
                 RETURN r.seq, r.id, r.sender_name, r.text ORDER BY r.seq LIMIT $count",
                &Parameters::from([("after", after), ("count", CLEAR_BATCH)]),
            )?;
            let Some(last) = found.rows().last().and_then(|row| int(&row[0])) else {
                break;
            };
            after = last;
            let long: Vec<String> = found
                .rows()
                .iter()
                .filter(|row| {
                    let length =
                        |value: &Value| text(value).map_or(0, |text| text.chars().count() + 2);
                    length(&row[2]) + length(&row[3]) > chunks::ALWAYS_ONE
                })
                .filter_map(|row| text(&row[1]))
                .collect();
            if !long.is_empty() {
                self.execute(
                    "MATCH (r:Record) WHERE r.id IN $ids SET r.model = NULL",
                    &Parameters::from([("ids", strings(&long))]),
                )?;
            }
        }
        self.execute(
            "MATCH (m:Meta) SET m.chunking = $chunking, m.vector_done = 0",
            &Parameters::from([("chunking", CHUNKING)]),
        )?;
        Ok(())
    }

    /// Checks that vectors of `model` with `dimension` numbers go in the graph now, and makes
    /// the vector indexes for the first of them.
    pub(crate) fn ready_for_vectors(&self, model: &str, dimension: usize) -> Result<(), String> {
        if !first_vectors(&self.meta()?, model, dimension)? {
            return Ok(());
        }
        let mut tx = self.begin_write()?;
        let meta = meta_in(&tx.execute(META, &Parameters::new()).map_err(fail)?)?;
        if !first_vectors(&meta, model, dimension)? {
            return Ok(());
        }
        vector_indexes(&mut tx, dimension)?;
        tx.execute(
            "MATCH (m:Meta) SET m.dimension = $dimension",
            &Parameters::from([("dimension", count_value(dimension))]),
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)
    }

    /// Texts of the next records waiting for a vector of `model`, and the last record looked
    /// at.
    pub(crate) fn waiting_for_vectors(&self, model: &str, count: i64) -> Result<Waiting, String> {
        let meta = self.meta()?;
        let found = self.execute(
            "MATCH (r:Record) WHERE r.seq > $done \
             RETURN r.seq, r.id, r.sender_name, r.text, r.model ORDER BY r.seq LIMIT $count",
            &Parameters::from([
                ("done", Value::from(meta.vector_done)),
                ("count", Value::from(count)),
            ]),
        )?;
        let last = found.rows().last().and_then(|row| int(&row[0]));
        let texts = found
            .rows()
            .iter()
            .filter(|row| text(&row[4]).as_deref() != Some(model))
            .filter_map(|row| {
                let id = text(&row[1])?;
                let said = text(&row[3]).filter(|said| !said.trim().is_empty())?;
                Some((id, spoken(text(&row[2]).as_deref(), &said)))
            })
            .collect();
        Ok((texts, last))
    }

    /// Keeps the vectors `model` made for the pieces of records, and moves past `last`. A
    /// record holds the vector of its first piece, and a `Chunk` holds each other one.
    pub(crate) fn store_vectors(
        &self,
        model: &str,
        made: &[(String, Vec<Vec<f32>>)],
        last: i64,
    ) -> Result<(), String> {
        let mut lengths = made.iter().flat_map(|(_, vectors)| vectors).map(Vec::len);
        if let Some(first) = lengths.next() {
            if lengths.any(|length| length != first) {
                return Err(String::from(
                    "the embedding made vectors of another length than before",
                ));
            }
            self.ready_for_vectors(model, first)?;
        }
        let mut tx = self.begin_write()?;
        let meta = meta_in(&tx.execute(META, &Parameters::new()).map_err(fail)?)?;
        if meta.model.as_deref() != Some(model) {
            return Err(String::from("the graph keeps vectors of another model now"));
        }
        let mut n = meta.vector_n;
        let mut records = Vec::new();
        let mut pieces = Vec::new();
        for (id, vectors) in made {
            let Some((first, rest)) = vectors.split_first() else {
                continue;
            };
            n += 1;
            records.push(map([
                ("id", Value::from(id.as_str())),
                ("vector", vector_value(first)),
                ("n", Value::from(n)),
            ]));
            for (at, vector) in rest.iter().enumerate() {
                pieces.push(map([
                    ("record", Value::from(id.as_str())),
                    ("n", Value::from(i64::try_from(at + 1).unwrap_or(i64::MAX))),
                    ("vector", vector_value(vector)),
                ]));
            }
        }
        let ids: Vec<String> = made.iter().map(|(id, _)| id.clone()).collect();
        let model = Value::from(model);
        tx.execute(
            "MATCH (c:Chunk) WHERE c.record IN $ids DETACH DELETE c",
            &Parameters::from([("ids", strings(&ids))]),
        )
        .map_err(fail)?;
        tx.execute(
            "UNWIND $rows AS row MATCH (r:Record {id: row.id}) \
             SET r.vector = row.vector, r.model = $model, r.vector_n = row.n",
            &Parameters::from([("rows", Value::List(records)), ("model", model.clone())]),
        )
        .map_err(fail)?;
        tx.execute(
            "UNWIND $rows AS row MATCH (r:Record {id: row.record}) \
             INSERT (:Chunk {record: row.record, n: row.n, vector: row.vector, model: $model})",
            &Parameters::from([("rows", Value::List(pieces)), ("model", model)]),
        )
        .map_err(fail)?;
        tx.execute(
            "MATCH (m:Meta) SET m.vector_done = $last, m.vector_n = $n",
            &Parameters::from([("last", last), ("n", n)]),
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)
    }

    /// Whether any record or fact holds a vector of `model`.
    pub(crate) fn any_vector(&self, model: &str) -> Result<bool, String> {
        let model = Parameters::from([("model", model)]);
        for query in [
            "MATCH (r:Record) WHERE r.model = $model RETURN r.id LIMIT 1",
            "MATCH (f:Fact) WHERE f.model = $model AND f.vector IS NOT NULL RETURN f.id LIMIT 1",
        ] {
            if !self.execute(query, &model)?.rows().is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The nodes of the vector index `index` whose vectors of `model` are closest to `wanted`,
    /// closest first.
    pub(crate) fn nearest_in(
        &self,
        index: &'static str,
        model: &str,
        wanted: &[f32],
        count: u64,
    ) -> Result<Vec<String>, String> {
        self.by_meaning(
            &format!(
                "CALL db.index.vector.queryNodes('{index}', $wanted, $count) YIELD node \
                 WHERE node.model = $model RETURN node.id"
            ),
            model,
            wanted,
            count,
        )
    }

    pub(crate) fn by_meaning(
        &self,
        query: &str,
        model: &str,
        wanted: &[f32],
        count: u64,
    ) -> Result<Vec<String>, String> {
        match self.meaning_query(query, model, wanted, count)? {
            Some(found) => ids(&found),
            None => Ok(Vec::new()),
        }
    }

    /// What `query` finds by meaning with how near each is, nearest first. The query returns a
    /// number and its score.
    pub(crate) fn scored_by_meaning(
        &self,
        query: &str,
        model: &str,
        wanted: &[f32],
        count: u64,
    ) -> Result<Vec<(String, f64)>, String> {
        let Some(found) = self.meaning_query(query, model, wanted, count)? else {
            return Ok(Vec::new());
        };
        Ok(found
            .rows()
            .iter()
            .filter_map(|row| match row.as_slice() {
                [id, Value::Float(score)] => Some((text(id)?, *score)),
                _ => None,
            })
            .collect())
    }

    /// The records whose vectors of `model`, of any of their pieces, are closest to `wanted`,
    /// closest first. A record counts once, by its closest piece, which is given by its place
    /// among the pieces.
    pub(crate) fn nearest_records(
        &self,
        model: &str,
        wanted: &[f32],
        count: u64,
    ) -> Result<Vec<(String, usize)>, String> {
        let mut scored = Vec::new();
        for query in [
            "CALL db.index.vector.queryNodes('record_vectors', $wanted, $count) YIELD node, score \
             WHERE node.model = $model RETURN node.id, score, 0",
            "CALL db.index.vector.queryNodes('chunk_vectors', $wanted, $count) YIELD node, score \
             WHERE node.model = $model RETURN node.record, score, node.n",
        ] {
            let Some(found) = self.meaning_query(query, model, wanted, count)? else {
                continue;
            };
            scored.extend(found.rows().iter().filter_map(|row| match row.as_slice() {
                [id, Value::Float(score), piece] => {
                    Some((text(id)?, *score, usize::try_from(int(piece)?).ok()?))
                }
                _ => None,
            }));
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut seen = std::collections::HashSet::new();
        Ok(scored
            .into_iter()
            .filter(|(id, _, _)| seen.insert(id.clone()))
            .map(|(id, _, piece)| (id, piece))
            .take(usize::try_from(count).unwrap_or(usize::MAX))
            .collect())
    }

    fn meaning_query(
        &self,
        query: &str,
        model: &str,
        wanted: &[f32],
        count: u64,
    ) -> Result<Option<QueryResult>, String> {
        let meta = self.meta()?;
        let Some(dimension) = meta
            .dimension
            .filter(|_| meta.model.as_deref() == Some(model))
        else {
            return Ok(None);
        };
        if wanted.len() != dimension {
            return Err(format!(
                "the query vector has {} numbers and the stored ones {dimension}",
                wanted.len()
            ));
        }
        match self.db.execute(
            query,
            &Parameters::from([
                ("wanted", vector_value(wanted)),
                ("count", count_value(count)),
                ("model", Value::from(model)),
            ]),
        ) {
            Ok(found) => Ok(Some(found)),
            Err(error) if error.kind() == ErrorKind::IndexNotFound => Ok(None),
            Err(error) => Err(fail(error)),
        }
    }
}
