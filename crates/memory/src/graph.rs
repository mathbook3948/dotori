//! The memory graph on RhizoDB: record nodes copied from the raw record, facts with the entities
//! they are about and the records they rest on, and the keyword and vector indexes over both.
//! Every query is a fixed template here, and values only ever go in as parameters.

use std::path::Path;

use rhizodb::Database;
use rhizodb::ErrorKind;
use rhizodb::IndexTarget;
use rhizodb::OpenOptions;
use rhizodb::Parameters;
use rhizodb::QueryResult;
use rhizodb::Role;
use rhizodb::Value;
use rhizodb::VectorMetric;
use rhizodb::WriteTransaction;

use super::analyzer::Analyzer;
use super::chunks;
use super::raw::RawRecord;

/// The format of the graph this build writes. A graph of a newer format is not opened.
pub(crate) const FORMAT: i64 = 1;
/// How much of the graph file stays in memory, so the daemon stays small.
pub(crate) const CACHE_BYTES: usize = 16 << 20;
/// How much log the writer keeps for the other PCs, past which one that fell further behind
/// takes a whole copy again.
pub(crate) const RETAINED_BYTES: u64 = 256 << 20;
const SUMMARY: &str = "summarized";
const CLEAR_BATCH: i64 = 500;
const REWORD_BATCH: i64 = 500;
const KEYWORD_INDEXES: [(&str, &str); 2] = [("record_words", "Record"), ("fact_words", "Fact")];
const VECTOR_INDEXES: [(&str, &str); 3] = [
    ("record_vectors", "Record"),
    ("chunk_vectors", "Chunk"),
    ("fact_vectors", "Fact"),
];
const CHUNKING: i64 = 1;
const PROPERTY_INDEXES: [(&str, &str, &str); 11] = [
    ("record_id", "Record", "id"),
    ("record_pc", "Record", "pc"),
    ("record_seq", "Record", "seq"),
    ("record_extracted", "Record", "extracted"),
    ("record_vector_n", "Record", "vector_n"),
    ("chunk_record", "Chunk", "record"),
    ("fact_id", "Fact", "id"),
    ("erased_fact_id", "ErasedFact", "id"),
    ("entity_id", "Entity", "id"),
    ("entity_name", "Entity", "name"),
    ("alias_name", "Alias", "name"),
];
/// The graph file, opened once per process.
pub(crate) struct Graph {
    db: Database,
}

impl std::fmt::Debug for Graph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Graph").finish_non_exhaustive()
    }
}

/// What the graph keeps about itself on its one `Meta` node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Meta {
    pub(crate) format: i64,
    /// A name for this graph, so another PC knows when it was made again.
    pub(crate) graph: String,
    /// The embedding model of the vectors the graph holds.
    pub(crate) model: Option<String>,
    /// Whether the vectors of models before it are all gone.
    pub(crate) cleared: bool,
    pub(crate) dimension: Option<usize>,
    /// The analyzer that made the words.
    pub(crate) analyzer: Option<String>,
    /// The last record number given, in the order records came into the graph here.
    pub(crate) seq: i64,
    /// Records up to this number have words from the analyzer.
    pub(crate) words_done: i64,
    /// Records up to this number were offered to the embedding.
    pub(crate) vector_done: i64,
    /// The last vector order given.
    pub(crate) vector_n: i64,
    /// How the record vectors are cut into pieces.
    pub(crate) chunking: i64,
    /// For each writer and year of the raw record, the last `arrived` seq of that writer's raw
    /// record copied in, as `writer year:seq`.
    pub(crate) arrived: Vec<String>,
    /// For each writer and year of the raw record, the last `forgotten` row taken, as
    /// `writer year:n`.
    pub(crate) forgotten: Vec<String>,
    /// How many times the writer erased something, so a PC that follows the graph knows to
    /// compact its file.
    pub(crate) erased: i64,
}

/// Texts waiting for vectors, by record number, and the last record looked at.
pub(crate) type Waiting = (Vec<(String, String)>, Option<i64>);

/// A record as a search shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub(crate) record: String,
    pub(crate) at_ms: i64,
    pub(crate) kind: String,
    pub(crate) channel: Option<String>,
    pub(crate) place: Option<String>,
    pub(crate) sender: Option<String>,
    pub(crate) role: Option<String>,
    pub(crate) text: Option<String>,
}

impl Graph {
    /// Opens the graph at `path`, shared with other processes that read it, and makes it when
    /// there is none. One that `follows` another PC's graph writes nothing, and when it is new
    /// it starts as a copy that waits for that PC's changes.
    pub(crate) fn open(path: &Path, follows: bool) -> Result<Self, String> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        let db = OpenOptions::new()
            .multi_process(true)
            .replica(follows && !path.exists())
            .cache_bytes(CACHE_BYTES)
            .max_retained_bytes(RETAINED_BYTES)
            .open(path)
            .map_err(fail)?;
        let graph = Self { db };
        if follows || graph.db.role() != Role::Writer {
            graph.check_format()?;
        } else {
            graph.settle()?;
        }
        Ok(graph)
    }

    /// Opens the graph at `path` only to read it. There is none yet when it was never made.
    pub(crate) fn open_read_only(path: &Path) -> Result<Option<Self>, String> {
        let db = match OpenOptions::new()
            .read_only(true)
            .cache_bytes(CACHE_BYTES)
            .open(path)
        {
            Ok(db) => db,
            Err(error) if error.kind() == ErrorKind::DatabaseNotFound => return Ok(None),
            Err(error) => return Err(fail(error)),
        };
        let graph = Self { db };
        graph.check_format()?;
        Ok(Some(graph))
    }

    fn check_format(&self) -> Result<(), String> {
        if let Some(meta) = self.meta_once_upgraded()?
            && meta.format > FORMAT
        {
            return Err(newer(meta.format));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Self {
        let graph = Self {
            db: Database::in_memory().expect("a graph in memory"),
        };
        graph.settle().expect("settled");
        graph
    }

    pub(crate) fn settle(&self) -> Result<(), String> {
        let mut tx = self.db.begin_write().map_err(fail)?;
        let found = tx.execute(META, &Parameters::new()).map_err(fail)?;
        let dimension = if found.rows().is_empty() {
            tx.execute(
                "INSERT (:Meta {format: $format, graph: $graph, seq: 0, words_done: 0, \
                 vector_done: 0, vector_n: 0, chunking: $chunking, arrived: [], forgotten: [], \
                 erased: 0})",
                &Parameters::from([
                    ("format", Value::from(FORMAT)),
                    ("chunking", Value::from(CHUNKING)),
                    ("graph", Value::from(uuid::Uuid::now_v7().to_string())),
                ]),
            )
            .map_err(fail)?;
            None
        } else {
            let meta = meta_in(&found)?;
            if meta.format > FORMAT {
                return Err(newer(meta.format));
            }
            meta.dimension
        };
        for (name, label) in KEYWORD_INDEXES {
            tx.create_keyword_index(name, IndexTarget::Label(label), &["words"])
                .map_err(fail)?;
        }
        for (name, label, property) in PROPERTY_INDEXES {
            tx.create_property_index(name, IndexTarget::Label(label), property)
                .map_err(fail)?;
        }
        if let Some(dimension) = dimension {
            vector_indexes(&mut tx, dimension)?;
        }
        tx.commit().map_err(fail)
    }

    pub(crate) fn db(&self) -> &Database {
        &self.db
    }

    pub(crate) fn execute(
        &self,
        query: &str,
        parameters: &Parameters,
    ) -> Result<QueryResult, String> {
        self.db.execute(query, parameters).map_err(fail)
    }

    pub(crate) fn begin_write(&self) -> Result<WriteTransaction<'_>, String> {
        self.db.begin_write().map_err(fail)
    }

    /// Moves the live data to the start of the file and cuts off the rest, so what was erased
    /// leaves the file.
    pub(crate) fn compact(&self) -> Result<(), String> {
        self.db.compact().map_err(fail)
    }

    pub(crate) fn meta(&self) -> Result<Meta, String> {
        meta_in(&self.execute(META, &Parameters::new())?)
    }

    /// The graph's meta, or none while the graph waits for its writer to upgrade the storage
    /// format it was written in. Only a write ends that wait: this PC's promotion, or the
    /// writer's upgrade applied here.
    pub(crate) fn meta_once_upgraded(&self) -> Result<Option<Meta>, String> {
        match self.db.execute(META, &Parameters::new()) {
            Ok(found) => meta_in(&found).map(Some),
            Err(error) if error.kind() == ErrorKind::FormatUpgradePending => Ok(None),
            Err(error) => Err(fail(error)),
        }
    }

    /// Whether the graph holds no record yet.
    pub(crate) fn no_records(&self) -> Result<bool, String> {
        Ok(self
            .execute("MATCH (r:Record) RETURN r.id LIMIT 1", &Parameters::new())?
            .rows()
            .is_empty())
    }

    /// Copies records of a writer's year of the raw record, its cursor `place`, into the graph,
    /// with words from `analyzer`, and moves that cursor to `arrived`. Summaries get no node, and
    /// a record already in the graph is left as it is.
    pub(crate) fn add_records(
        &self,
        place: &str,
        arrived: i64,
        records: &[RawRecord],
        analyzer: &Analyzer,
    ) -> Result<(), String> {
        let mut tx = self.begin_write()?;
        let meta = meta_in(&tx.execute(META, &Parameters::new()).map_err(fail)?)?;
        let asked: Vec<String> = records.iter().map(|record| record.id.clone()).collect();
        let held = ids(&tx
            .execute(
                "MATCH (r:Record) WHERE r.id IN $ids RETURN r.id",
                &Parameters::from([("ids", strings(&asked))]),
            )
            .map_err(fail)?)?;
        let mut seq = meta.seq;
        let mut rows = Vec::new();
        for record in records
            .iter()
            .filter(|record| record.kind != SUMMARY && !held.contains(&record.id))
        {
            seq += 1;
            rows.push(map([
                ("id", Value::from(record.id.as_str())),
                ("seq", Value::from(seq)),
                ("text", optional(record.text.as_deref())),
                ("words", Value::from(words(analyzer, record))),
                ("at_ms", Value::from(record.at_ms)),
                ("kind", Value::from(record.kind.as_str())),
                ("channel", optional(record.channel.as_deref())),
                ("place", optional(record.place.as_deref())),
                ("sender_name", optional(record.sender_name.as_deref())),
                ("role", optional(record.role.as_deref())),
                ("pc", optional(record.pc.as_deref())),
            ]));
        }
        if !rows.is_empty() {
            tx.execute(
                "UNWIND $rows AS row MERGE (r:Record {id: row.id}) ON CREATE SET \
                 r.seq = row.seq, r.text = row.text, r.words = row.words, r.at_ms = row.at_ms, \
                 r.kind = row.kind, r.channel = row.channel, r.place = row.place, \
                 r.sender_name = row.sender_name, r.role = row.role, r.pc = row.pc, \
                 r.extracted = false",
                &Parameters::from([("rows", Value::List(rows))]),
            )
            .map_err(fail)?;
        }
        let words_done = if meta.words_done >= meta.seq {
            seq
        } else {
            meta.words_done
        };
        tx.execute(
            "MATCH (m:Meta) SET m.seq = $seq, m.words_done = $words_done, m.arrived = $arrived",
            &Parameters::from([
                ("seq", Value::from(seq)),
                ("words_done", Value::from(words_done)),
                ("arrived", strings(&moved(&meta.arrived, place, arrived))),
            ]),
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)
    }

    /// Starts making every word again with `analyzer` when another one made them: the facts at
    /// once, the records by [`Graph::reword_some`].
    pub(crate) fn use_analyzer(&self, analyzer: &Analyzer) -> Result<(), String> {
        if self.meta()?.analyzer.as_deref() == Some(analyzer.name()) {
            return Ok(());
        }
        let facts = self.execute("MATCH (f:Fact) RETURN f.id, f.text", &Parameters::new())?;
        for chunk in facts.rows().chunks(REWORD_BATCH as usize) {
            let rows: Vec<Value> = chunk
                .iter()
                .map(|row| {
                    let text = text(&row[1]).unwrap_or_default();
                    map([
                        ("id", row[0].clone()),
                        ("words", Value::from(analyzer.terms(&text).join(" "))),
                    ])
                })
                .collect();
            self.execute(
                "UNWIND $rows AS row MATCH (f:Fact {id: row.id}) SET f.words = row.words",
                &Parameters::from([("rows", Value::List(rows))]),
            )?;
        }
        self.execute(
            "MATCH (m:Meta) SET m.analyzer = $analyzer, m.words_done = 0",
            &Parameters::from([("analyzer", analyzer.name())]),
        )?;
        Ok(())
    }

    /// Makes the words of the next records again. Says whether any were left.
    pub(crate) fn reword_some(&self, analyzer: &Analyzer) -> Result<bool, String> {
        let mut tx = self.begin_write()?;
        let meta = meta_in(&tx.execute(META, &Parameters::new()).map_err(fail)?)?;
        let found = tx
            .execute(
                "MATCH (r:Record) WHERE r.seq > $done \
                 RETURN r.seq, r.id, r.text, r.sender_name ORDER BY r.seq LIMIT $count",
                &Parameters::from([
                    ("done", Value::from(meta.words_done)),
                    ("count", Value::from(REWORD_BATCH)),
                ]),
            )
            .map_err(fail)?;
        let Some(last) = found.rows().last().and_then(|row| int(&row[0])) else {
            return Ok(false);
        };
        let rows: Vec<Value> = found
            .rows()
            .iter()
            .map(|row| {
                let record = RawRecord {
                    text: text(&row[2]),
                    sender_name: text(&row[3]),
                    ..RawRecord::default()
                };
                map([
                    ("id", row[1].clone()),
                    ("words", Value::from(words(analyzer, &record))),
                ])
            })
            .collect();
        tx.execute(
            "UNWIND $rows AS row MATCH (r:Record {id: row.id}) SET r.words = row.words",
            &Parameters::from([("rows", Value::List(rows))]),
        )
        .map_err(fail)?;
        tx.execute(
            "MATCH (m:Meta) SET m.words_done = $done",
            &Parameters::from([("done", last)]),
        )
        .map_err(fail)?;
        tx.commit().map_err(fail)?;
        Ok(true)
    }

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
                let said = match text(&row[2]) {
                    Some(sender) => format!("{sender}: {said}"),
                    None => said,
                };
                Some((id, said))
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

    /// The nodes of the keyword index `index` whose words best match `query`, best first.
    pub(crate) fn by_words(
        &self,
        index: &'static str,
        query: &str,
        count: u64,
    ) -> Result<Vec<String>, String> {
        ids(&self.execute(
            &format!(
                "CALL db.index.keyword.queryNodes('{index}', $query, $count) YIELD node \
                 RETURN node.id"
            ),
            &Parameters::from([("query", Value::from(query)), ("count", count_value(count))]),
        )?)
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

    /// The records whose vectors of `model`, of any of their pieces, are closest to `wanted`,
    /// closest first. A record counts once, by its closest piece.
    pub(crate) fn nearest_records(
        &self,
        model: &str,
        wanted: &[f32],
        count: u64,
    ) -> Result<Vec<String>, String> {
        let mut scored = Vec::new();
        for query in [
            "CALL db.index.vector.queryNodes('record_vectors', $wanted, $count) YIELD node, score \
             WHERE node.model = $model RETURN node.id, score",
            "CALL db.index.vector.queryNodes('chunk_vectors', $wanted, $count) YIELD node, score \
             WHERE node.model = $model RETURN node.record, score",
        ] {
            let Some(found) = self.meaning_query(query, model, wanted, count)? else {
                continue;
            };
            scored.extend(found.rows().iter().filter_map(|row| match row.as_slice() {
                [id, Value::Float(score)] => Some((text(id)?, *score)),
                _ => None,
            }));
        }
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut seen = std::collections::HashSet::new();
        Ok(scored
            .into_iter()
            .filter(|(id, _)| seen.insert(id.clone()))
            .map(|(id, _)| id)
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

    /// The records `ids` as a search shows them, in that order.
    pub(crate) fn hits(&self, ids: &[String]) -> Result<Vec<Hit>, String> {
        let found = self.execute(
            "MATCH (r:Record) WHERE r.id IN $ids RETURN r.id, r.at_ms, r.kind, r.channel, \
             r.place, r.sender_name, r.role, r.text",
            &Parameters::from([("ids", strings(ids))]),
        )?;
        let hits: Vec<Hit> = found
            .rows()
            .iter()
            .filter_map(|row| {
                Some(Hit {
                    record: text(&row[0])?,
                    at_ms: int(&row[1])?,
                    kind: text(&row[2])?,
                    channel: text(&row[3]),
                    place: text(&row[4]),
                    sender: text(&row[5]),
                    role: text(&row[6]),
                    text: text(&row[7]),
                })
            })
            .collect();
        Ok(ids
            .iter()
            .filter_map(|id| hits.iter().find(|hit| &hit.record == id).cloned())
            .collect())
    }
}

pub(crate) const META: &str = "MATCH (m:Meta) RETURN m.format, m.graph, m.model, m.dimension, m.analyzer, \
                    m.seq, m.words_done, m.vector_done, m.vector_n, m.arrived, m.forgotten, m.cleared, \
                    m.erased, m.chunking";

fn first_vectors(meta: &Meta, model: &str, dimension: usize) -> Result<bool, String> {
    if meta.model.as_deref() != Some(model) {
        return Err(String::from("the graph keeps vectors of another model now"));
    }
    match meta.dimension {
        Some(kept) if kept == dimension => Ok(false),
        Some(_) => Err(String::from(
            "the embedding made vectors of another length than before",
        )),
        None => Ok(true),
    }
}

fn vector_indexes(tx: &mut WriteTransaction<'_>, dimension: usize) -> Result<(), String> {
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

/// What the `Meta` node says, or what a graph that has none yet holds: nothing, as a copy that
/// waits for its first changes.
pub(crate) fn meta_in(found: &QueryResult) -> Result<Meta, String> {
    let Some(row) = found.rows().first() else {
        return Ok(Meta::default());
    };
    let listed = |value: &Value| match value {
        Value::List(items) => items.iter().filter_map(text).collect(),
        _ => Vec::new(),
    };
    Ok(Meta {
        format: int(&row[0]).unwrap_or(0),
        graph: text(&row[1]).unwrap_or_default(),
        model: text(&row[2]),
        dimension: int(&row[3]).and_then(|dimension| usize::try_from(dimension).ok()),
        analyzer: text(&row[4]),
        seq: int(&row[5]).unwrap_or(0),
        words_done: int(&row[6]).unwrap_or(0),
        vector_done: int(&row[7]).unwrap_or(0),
        vector_n: int(&row[8]).unwrap_or(0),
        arrived: listed(&row[9]),
        forgotten: listed(&row[10]),
        cleared: matches!(row[11], Value::Boolean(true)),
        erased: int(&row[12]).unwrap_or(0),
        chunking: int(&row[13]).unwrap_or(0),
    })
}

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
    let ids = super::absorb::with_absorbed(tx, ids)?;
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
    Ok(())
}

fn words(analyzer: &Analyzer, record: &RawRecord) -> String {
    let Some(text) = &record.text else {
        return String::new();
    };
    let mut terms = analyzer.terms(text);
    if let Some(sender) = &record.sender_name {
        terms.extend(analyzer.terms(sender));
    }
    terms.join(" ")
}

/// The keyword query that matches any of `terms`, each as it is and never as query syntax.
pub(crate) fn any_of(terms: &[String]) -> String {
    terms
        .iter()
        .map(|term| format!("\"{}\"", term.replace('"', " ")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The name of the cursor of `writer`'s raw record in `year`. The writer before any PC took
/// over names none.
pub(crate) fn place(writer: &str, year: &str) -> String {
    if writer.is_empty() {
        year.to_owned()
    } else {
        format!("{writer} {year}")
    }
}

/// The cursor of `year` in a list of `year:seq`.
pub(crate) fn cursor(list: &[String], year: &str) -> i64 {
    list.iter()
        .filter_map(|entry| entry.split_once(':'))
        .find(|(of, _)| *of == year)
        .and_then(|(_, seq)| seq.parse().ok())
        .unwrap_or(0)
}

fn moved(list: &[String], year: &str, seq: i64) -> Vec<String> {
    let mut moved: Vec<String> = list
        .iter()
        .filter(|entry| entry.split_once(':').is_none_or(|(of, _)| of != year))
        .cloned()
        .collect();
    moved.push(format!("{year}:{seq}"));
    moved.sort();
    moved
}

pub(crate) fn fail(error: rhizodb::Error) -> String {
    format!("the memory graph: {error}")
}

fn newer(format: i64) -> String {
    format!(
        "the memory graph is in format {format}, newer than this dotori reads ({FORMAT}); update dotori"
    )
}

pub(crate) fn map<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::Map(
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

pub(crate) fn optional(value: Option<&str>) -> Value {
    value.map_or(Value::Null, Value::from)
}

macro_rules! live {
    () => {
        "f.valid_to_ms IS NULL AND NOT coalesce(f.ends_ms <= $now, false)"
    };
}
pub(crate) use live;

/// The parameter `$now` that the condition `live!()` reads: a fact holds while it has not
/// ended and the day it held until has not passed, even before
/// [`super::Memory::end_passed_facts`] ends it. Every read of the facts that hold uses it.
pub(crate) fn now() -> (&'static str, Value) {
    ("now", Value::from(super::facts::now_ms()))
}

pub(crate) fn strings(values: &[String]) -> Value {
    Value::List(
        values
            .iter()
            .map(|value| Value::from(value.as_str()))
            .collect(),
    )
}

pub(crate) fn vector_value(vector: &[f32]) -> Value {
    Value::List(
        vector
            .iter()
            .map(|value| Value::Float(f64::from(*value)))
            .collect(),
    )
}

pub(crate) fn count_value(count: impl TryInto<i64>) -> Value {
    Value::from(count.try_into().unwrap_or(i64::MAX))
}

pub(crate) fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

pub(crate) fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Integer(number) => Some(*number),
        _ => None,
    }
}

pub(crate) fn ids(found: &QueryResult) -> Result<Vec<String>, String> {
    Ok(found
        .rows()
        .iter()
        .filter_map(|row| text(&row[0]))
        .collect())
}

#[cfg(test)]
#[path = "graph.test.rs"]
mod tests;
