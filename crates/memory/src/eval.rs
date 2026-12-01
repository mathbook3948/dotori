use std::collections::HashSet;
use std::sync::Arc;

use rhizodb::Parameters;
use serde::Deserialize;

use super::DEFAULT_LIMIT;
use super::Meaning;
use super::Memory;
use super::NO_WORDS;
use super::Ranked;
use super::graph::Graph;
use super::graph::ids;
use super::graph::int;
use super::vectors;
use super::wanted;

/// A question from the owner's evaluation set, with words that only the records it should find
/// hold.
#[derive(Clone, Debug, Deserialize)]
pub struct Case {
    pub question: String,
    pub expect: Vec<String>,
}

/// A way of ranking records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Words,
    Meaning,
    Both,
}

/// How well one way of ranking found the records the owner expected.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub method: Method,
    /// Questions whose first hit was one of the expected records.
    pub first: usize,
    /// Questions with an expected record among the hits a search shows.
    pub shown: usize,
    /// The mean of one over the rank of the first expected record, zero when none is shown.
    pub reciprocal: f64,
}

/// What evaluating a set of questions found.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub scored: usize,
    /// Questions that could not be scored, each with why.
    pub left_out: Vec<(String, String)>,
    pub scores: Vec<Score>,
    /// Why ranking by meaning was not scored.
    pub no_meaning: Option<String>,
    /// When meaning was scored: how many records had a vector, out of the records with text.
    pub vectored: Option<(usize, usize)>,
}

/// How many hits a search shows.
pub const HITS: usize = DEFAULT_LIMIT as usize;

impl Memory {
    /// Ranks every question the way memory search does, by words, by meaning, and by both, and
    /// scores each way against the records that hold the expected words. Questions go to the
    /// embedding only while search by meaning can still be scored.
    pub async fn evaluate(self: &Arc<Self>, cases: Vec<Case>) -> Result<Report, String> {
        let embedder = self.embedder();
        let mut no_meaning = match &embedder {
            None => Some(String::from("no embedding is set up")),
            Some(embedder) => {
                let (vectored, _) = coverage(self, embedder.name()).await?;
                (vectored == 0).then(|| String::from("no record has a vector yet"))
            }
        };
        if let (Some(embedder), None) = (&embedder, &no_meaning)
            && let Err(error) = embedder.prepare().await
        {
            no_meaning = Some(format!("search by meaning failed: {error}"));
        }
        let mut found = Vec::new();
        let mut left_out = Vec::new();
        for case in cases {
            let meaning = match &embedder {
                Some(embedder) if no_meaning.is_none() => Some(Meaning {
                    model: embedder.name(),
                    wanted: wanted(embedder, &case.question).await,
                }),
                _ => None,
            };
            if let Some(Meaning {
                wanted: Err(error), ..
            }) = &meaning
            {
                no_meaning = Some(format!("search by meaning failed: {error}"));
            }
            let asked_meaning = matches!(meaning, Some(Meaning { wanted: Ok(_), .. }));
            match rank(self, &case, meaning).await? {
                Outcome::Scored(ranked, expected) => {
                    if asked_meaning && ranked.by_meaning.is_none() && no_meaning.is_none() {
                        no_meaning = Some(
                            ranked
                                .note
                                .as_deref()
                                .map(|note| note.trim_matches(['(', ')']).to_owned())
                                .unwrap_or_else(|| String::from("search by meaning failed")),
                        );
                    }
                    found.push((ranked, expected));
                }
                Outcome::LeftOut(why) => left_out.push((case.question, why)),
            }
        }
        let vectored = match (&embedder, &no_meaning) {
            (Some(embedder), None) => Some(coverage(self, embedder.name()).await?),
            _ => None,
        };
        let mut methods = vec![Method::Words];
        if no_meaning.is_none() {
            methods.extend([Method::Meaning, Method::Both]);
        }
        let scores = methods
            .into_iter()
            .map(|method| score(method, &found))
            .collect();
        Ok(Report {
            scored: found.len(),
            left_out,
            scores,
            no_meaning,
            vectored,
        })
    }
}

enum Outcome {
    Scored(Ranked, HashSet<String>),
    LeftOut(String),
}

async fn rank(
    memory: &Arc<Memory>,
    case: &Case,
    meaning: Option<Meaning>,
) -> Result<Outcome, String> {
    let memory = Arc::clone(memory);
    let case = case.clone();
    tokio::task::spawn_blocking(move || {
        let mut state = memory.lock();
        let ranked = match memory.ranked(&mut state, &case.question, DEFAULT_LIMIT, meaning) {
            Ok(Some(ranked)) => ranked,
            Ok(None) => return Err(String::from("nothing is recorded yet")),
            Err(error) if error == NO_WORDS => {
                return Ok(Outcome::LeftOut(String::from(
                    "it has no words to search for",
                )));
            }
            Err(error) => return Err(error),
        };
        let graph = state.graph.as_ref().ok_or("the memory graph is not open")?;
        let expected = holding(graph, &case.expect)?;
        if expected.is_empty() {
            return Ok(Outcome::LeftOut(String::from(
                "no record holds the words it expects",
            )));
        }
        Ok(Outcome::Scored(ranked, expected))
    })
    .await
    .map_err(|error| error.to_string())?
}

async fn coverage(memory: &Arc<Memory>, model: String) -> Result<(usize, usize), String> {
    let memory = Arc::clone(memory);
    tokio::task::spawn_blocking(move || {
        let mut state = memory.lock();
        let Some((graph, _)) = memory.caught_up(&mut state)? else {
            return Ok((0, 0));
        };
        let count = |query: &str| {
            graph
                .execute(query, &Parameters::from([("model", model.as_str())]))
                .map(|found| {
                    found
                        .rows()
                        .first()
                        .and_then(|row| int(&row[0]))
                        .and_then(|counted| usize::try_from(counted).ok())
                        .unwrap_or(0)
                })
        };
        Ok((
            count("MATCH (r:Record) WHERE r.model = $model RETURN count(r)")?,
            count("MATCH (r:Record) WHERE trim(coalesce(r.text, '')) <> '' RETURN count(r)")?,
        ))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn holding(graph: &Graph, expect: &[String]) -> Result<HashSet<String>, String> {
    let mut held = HashSet::new();
    for words in expect.iter().filter(|words| !words.trim().is_empty()) {
        held.extend(ids(&graph.execute(
            "MATCH (r:Record) WHERE r.text CONTAINS $words RETURN r.id",
            &Parameters::from([("words", words.as_str())]),
        )?)?);
    }
    Ok(held)
}

fn score(method: Method, found: &[(Ranked, HashSet<String>)]) -> Score {
    let mut first = 0;
    let mut shown = 0;
    let mut reciprocal = 0.0;
    for (ranked, expected) in found {
        let meaning = ranked.by_meaning.clone().unwrap_or_default();
        let order = match method {
            Method::Words => ranked.by_words.iter().take(HITS).cloned().collect(),
            Method::Meaning => meaning.into_iter().take(HITS).collect(),
            Method::Both => vectors::fuse(&[ranked.by_words.clone(), meaning], HITS),
        };
        if let Some(rank) = order.iter().position(|id| expected.contains(id)) {
            shown += 1;
            if rank == 0 {
                first += 1;
            }
            reciprocal += 1.0 / (rank + 1) as f64;
        }
    }
    Score {
        method,
        first,
        shown,
        reciprocal: if found.is_empty() {
            0.0
        } else {
            reciprocal / found.len() as f64
        },
    }
}

#[cfg(test)]
#[path = "eval.test.rs"]
mod tests;
