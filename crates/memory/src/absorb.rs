//! Facts that say the same thing, taken into one, facts a newer one changed, ended, and facts
//! that hold only until a set time, ended once it passes. The fact kept absorbs the others: they
//! end, and it shows them and rests on their records too, which are read through what it
//! absorbed and never copied. A fact tidying ended is replaced as extraction replaces one, with a
//! link that says tidying made it. A fact that says several things ends for new facts, its parts,
//! that say one each: each absorbs it, by a link marked `part`, and rests on its records by
//! itself too, so erasing one part leaves the others. A fact that holds until a set time carries it in `ends_ms`.
//! Splitting one off, or keeping one that passed, undoes exactly any of these, so a wrong tidy
//! costs nothing to take back. Two facts split apart are kept apart from then on, and a fact kept
//! is marked `lasting` and never given an end again. Facts carry in `tidied` the round of
//! tidying that last compared them with their neighbors.

use std::sync::Arc;

use rhizodb::Parameters;
use rhizodb::Value;
use rhizodb::WriteTransaction;

use super::Memory;
use super::Redo;
use super::alias;
use super::analyzer::Analyzer;
use super::facts::FoundFact;
use super::facts::new_id;
use super::facts::now_ms;
use super::graph;
use super::graph::fail;

const LAPSES_ALWAYS: i64 = 3;
const LAPSES_ONE_IN: i64 = 3;

/// What tidying does with the facts it compared.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tidying {
    /// The facts kept, each with the facts it absorbs.
    pub merges: Vec<(String, Vec<String>)>,
    /// The newer facts, each with an older fact it ends.
    pub changes: Vec<(String, String)>,
    /// The facts that hold only until a set time, each with that time.
    pub passes: Vec<(String, i64)>,
    /// The facts not worth keeping, which end now unless the owner asked to remember them or they
    /// took the place of another by the owner's words.
    pub lapses: Vec<String>,
    /// The facts that say several things, each to be put in parts.
    pub partings: Vec<Parting>,
}

/// A fact that says several things, and what each of its parts says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parting {
    pub id: String,
    /// The text the parts were written from. A fact that no longer reads so stays whole.
    pub was: String,
    pub parts: Vec<String>,
}

impl Memory {
    /// The fact still holding that was learned first and is not yet compared with its
    /// neighbors in the tidying round `round`.
    pub async fn untidied_fact(self: &Arc<Self>, round: i64) -> Result<Option<FoundFact>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(None);
            };
            let found = graph.execute(
                "MATCH (f:Fact) WHERE f.valid_to_ms IS NULL \
                 AND NOT coalesce(f.tidied = $round, false) \
                 RETURN f.id ORDER BY f.created_ms, f.id LIMIT 1",
                &Parameters::from([("round", round)]),
            )?;
            Ok(graph.found_facts(&graph::ids(&found)?)?.pop())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The pairs among the facts `ids` that tidying must never merge or end one for the other:
    /// the owner split them apart, or split apart facts they absorbed.
    pub async fn kept_apart(
        self: &Arc<Self>,
        ids: Vec<String>,
    ) -> Result<Vec<(String, String)>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                "MATCH (a:Fact)-[:ABSORBS*0..]->(:Fact)-[:APART]-(:Fact)<-[:ABSORBS*0..]-(b:Fact) \
                 WHERE a.id IN $ids AND b.id IN $ids AND a.id < b.id \
                 RETURN DISTINCT a.id, b.id",
                &Parameters::from([("ids", graph::strings(&ids))]),
            )?;
            Ok(found
                .rows()
                .iter()
                .filter_map(|row| Some((graph::text(&row[0])?, graph::text(&row[1])?)))
                .collect())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// The pairs among the facts `ids` that each mention what the other is about, both ways
    /// round, as when one sentence was put under different things it names. A fact about a person
    /// is in none, since two people who name each other are still two.
    pub async fn crossed_facts(
        self: &Arc<Self>,
        ids: Vec<String>,
    ) -> Result<Vec<(String, String)>, String> {
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let Some(graph) = memory.caught_up(&mut state)? else {
                return Ok(Vec::new());
            };
            let found = graph.execute(
                "MATCH (a:Fact)-[:MENTIONS]->(:Entity)<-[:ABOUT]-(b:Fact)\
                 -[:MENTIONS]->(:Entity)<-[:ABOUT]-(a) \
                 WHERE a.id IN $ids AND b.id IN $ids AND a.id <> b.id \
                 AND NOT EXISTS { MATCH (a)-[:ABOUT]->(:Entity {kind: 'person'}) } \
                 AND NOT EXISTS { MATCH (b)-[:ABOUT]->(:Entity {kind: 'person'}) } \
                 RETURN DISTINCT a.id, b.id",
                &Parameters::from([("ids", graph::strings(&ids))]),
            )?;
            Ok(found
                .rows()
                .iter()
                .filter_map(|row| Some((graph::text(&row[0])?, graph::text(&row[1])?)))
                .collect())
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Has each fact kept in `tidying` absorb the facts listed with it, ends each older fact for
    /// the newer one that changed it, gives the facts that pass the time they hold until, ends
    /// those that lapse, and marks every fact in `tidied` as compared in the tidying round
    /// `round`, all in one write. Every fact merged or changed must still hold, and an older fact
    /// must not have become true after the newer one. A newer fact may end more than one. A fact
    /// the owner kept, or one that would pass before it became true, gets no end. Neither does one
    /// that lapses when the owner's words put it or a fact it absorbed in the place of another,
    /// which would leave nothing where memory knew something, when the owner asked to remember it
    /// or a fact it absorbed, or when the round already ended a third of the extracted facts it
    /// compared: a model that finds so many not worth keeping misjudges them.
    /// [`Self::end_passed_facts`] ends a fact once its time passes. A fact in `partings` ends for
    /// its parts, which hold as long as it did and are about what they name of what it was about.
    /// One that is a part itself, that the owner put back together, or whose parts lack one of
    /// its words stays whole.
    pub async fn tidy_facts(
        self: &Arc<Self>,
        round: i64,
        tidied: Vec<String>,
        tidying: Tidying,
    ) -> Result<(), String> {
        if self.config.read_only {
            return Err(String::from("memory is only read here"));
        }
        let memory = Arc::clone(self);
        let parted = !tidying.partings.is_empty();
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let (graph, analyzer) = memory.writer(&mut state)?;
            let mut tx = graph.begin_write()?;
            let at = now_ms();
            for (keep, absorbed) in &tidying.merges {
                for id in absorbed {
                    absorb(&mut tx, keep, id, at)?;
                }
            }
            for (newer, older) in &tidying.changes {
                end(&mut tx, newer, older)?;
            }
            for (id, until) in &tidying.passes {
                tx.execute(
                    "MATCH (f:Fact {id: $id}) WHERE f.valid_to_ms IS NULL AND f.lasting IS NULL \
                     AND f.valid_from_ms < $until SET f.ends_ms = $until",
                    &Parameters::from([
                        ("id", Value::from(id.as_str())),
                        ("until", Value::from(*until)),
                    ]),
                )
                .map_err(fail)?;
            }
            for id in &tidying.lapses {
                lapse(&mut tx, id, round, at)?;
            }
            for parting in &tidying.partings {
                part(&mut tx, analyzer, parting, at)?;
            }
            tx.execute(
                "UNWIND $ids AS id MATCH (f:Fact {id: id}) SET f.tidied = $round",
                &Parameters::from([
                    ("ids", graph::strings(&tidied)),
                    ("round", Value::from(round)),
                ]),
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)
        })
        .await
        .map_err(|error| error.to_string())??;
        if parted {
            self.wake_fill.notify_one();
        }
        Ok(())
    }

    /// Ends every fact still holding whose time passed by `now`, at that time. Says whether
    /// there was one. Only the PC that writes the graph ends them; the others take the ends with
    /// its graph.
    pub async fn end_passed_facts(self: &Arc<Self>, now: i64) -> Result<bool, String> {
        if self.config.read_only || !self.leads() {
            return Ok(false);
        }
        let memory = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut state = memory.lock();
            let graph = memory.writable(&mut state)?;
            let now = Parameters::from([("now", now)]);
            let passed = graph.execute(PASSED, &now)?;
            if passed.rows().is_empty() {
                return Ok(false);
            }
            let mut tx = graph.begin_write()?;
            tx.execute(
                "MATCH (f:Fact) WHERE f.valid_to_ms IS NULL AND f.ends_ms <= $now \
                 SET f.valid_to_ms = f.ends_ms",
                &now,
            )
            .map_err(fail)?;
            tx.commit().map_err(fail)?;
            Ok(true)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    /// Takes the fact `id` back out of the fact that absorbed it, or that tidying ended it for,
    /// or keeps it holding after its time passed: it holds again, with what it absorbed itself.
    /// A fact that was put in parts takes the place of all of them.
    /// Says whether there was one. On a PC that does not write the graph, the split goes to the
    /// PC that does, and comes back with its graph.
    pub fn split_fact(&self, id: &str) -> Result<bool, String> {
        let mut state = self.lock();
        let at = Parameters::from([("id", Value::from(id)), graph::now()]);
        if let Some(copy) = self.elsewhere(&mut state)? {
            let keep = graph::ids(&copy.execute(TAKERS, &at)?)?;
            let passed = !copy.execute(ENDED_BY_TIME, &at)?.rows().is_empty();
            let split = passed || !keep.is_empty();
            let mut owed: Vec<Redo> = keep
                .into_iter()
                .map(|keep| Redo::SplitFact {
                    keep,
                    id: id.to_owned(),
                })
                .collect();
            if passed {
                owed.push(Redo::KeepFact { id: id.to_owned() });
            }
            self.owe(owed)?;
            return Ok(split);
        }
        let graph = self.writable(&mut state)?;
        let mut tx = graph.begin_write()?;
        let keep = graph::ids(
            &tx.execute(TAKERS, &Parameters::from([("id", id)]))
                .map_err(fail)?,
        )?;
        for keep in &keep {
            keep_apart(&mut tx, keep, id)?;
        }
        let passed = keep_lasting(&mut tx, id)?;
        tx.commit().map_err(fail)?;
        Ok(passed || !keep.is_empty())
    }
}

const PASSED: &str =
    "MATCH (f:Fact) WHERE f.valid_to_ms IS NULL AND f.ends_ms <= $now RETURN f.id LIMIT 1";

/// The fact `$id` if it ended because its time passed.
/// One whose time passed before [`Memory::end_passed_facts`] ended it counts too. It reads `$now`.
pub(crate) const ENDED_BY_TIME: &str = "MATCH (f:Fact {id: $id}) WHERE f.ends_ms IS NOT NULL \
     AND coalesce(f.valid_to_ms = f.ends_ms, f.ends_ms <= $now) RETURN f.id";

/// Has the fact `id` hold again if it ended because its time passed, and never end by time
/// again. Says whether it had ended so.
pub(crate) fn keep_lasting(tx: &mut WriteTransaction<'_>, id: &str) -> Result<bool, String> {
    let at = Parameters::from([("id", Value::from(id)), graph::now()]);
    let passed = !tx
        .execute(ENDED_BY_TIME, &at)
        .map_err(fail)?
        .rows()
        .is_empty();
    if passed {
        tx.execute(
            "MATCH (f:Fact {id: $id}) SET f.valid_to_ms = NULL, f.ends_ms = NULL, f.lasting = true",
            &at,
        )
        .map_err(fail)?;
    }
    Ok(passed)
}

/// The facts that took the fact `$id` in: the one that absorbed it, or the one tidying ended it
/// for.
pub(crate) const TAKERS: &str = "MATCH (k:Fact)-[:ABSORBS]->(:Fact {id: $id}) RETURN k.id \
     UNION MATCH (k:Fact)-[link:SUPERSEDES]->(:Fact {id: $id}) WHERE link.tidying = true \
     RETURN k.id";

/// Takes the fact `id` back out of the fact `keep` if `keep` absorbed it or tidying ended it for
/// `keep`, and keeps the two apart from then on. When `keep` is a part of `id`, `id` takes the
/// place of all its parts instead.
pub(crate) fn keep_apart(
    tx: &mut WriteTransaction<'_>,
    keep: &str,
    id: &str,
) -> Result<(), String> {
    let pair = Parameters::from([("keep", keep), ("id", id)]);
    let parted = tx
        .execute(
            "MATCH (k:Fact {id: $keep})-[:ABSORBS {part: true}]->(a:Fact {id: $id}) RETURN k.id",
            &pair,
        )
        .map_err(fail)?;
    if !parted.rows().is_empty() {
        return put_together(tx, id);
    }
    for query in [
        "MATCH (k:Fact {id: $keep})-[link:ABSORBS]->(a:Fact {id: $id}) \
         DELETE link SET a.valid_to_ms = NULL, a.tidied = k.tidied",
        "MATCH (k:Fact {id: $keep})-[link:SUPERSEDES]->(a:Fact {id: $id}) \
         WHERE link.tidying = true \
         DELETE link SET a.valid_to_ms = NULL, a.tidied = k.tidied",
        "MATCH (k:Fact {id: $keep}), (a:Fact {id: $id}) \
         WHERE NOT EXISTS { MATCH (k)-[:APART]->(a) } INSERT (k)-[:APART]->(a)",
    ] {
        tx.execute(query, &pair).map_err(fail)?;
    }
    Ok(())
}

fn absorb(tx: &mut WriteTransaction<'_>, keep: &str, id: &str, at: i64) -> Result<(), String> {
    let pair = Parameters::from([("keep", Value::from(keep)), ("id", Value::from(id))]);
    let holding = graph::ids(
        &tx.execute(
            "MATCH (f:Fact) WHERE f.id IN [$keep, $id] AND f.valid_to_ms IS NULL RETURN f.id",
            &pair,
        )
        .map_err(fail)?,
    )?;
    if keep == id || holding.len() != 2 {
        return Err(format!("fact {keep} cannot absorb fact {id}"));
    }
    tx.execute(
        "MATCH (k:Fact {id: $keep}), (a:Fact {id: $id}) \
         INSERT (k)-[:ABSORBS]->(a) SET a.valid_to_ms = $at",
        &Parameters::from([
            ("keep", Value::from(keep)),
            ("id", Value::from(id)),
            ("at", Value::from(at)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

fn part(
    tx: &mut WriteTransaction<'_>,
    analyzer: &Analyzer,
    parting: &Parting,
    at: i64,
) -> Result<(), String> {
    let whole = Parameters::from([("id", parting.id.as_str()), ("was", parting.was.as_str())]);
    let parts = tx
        .execute(
            "MATCH (f:Fact {id: $id, text: $was}) WHERE f.valid_to_ms IS NULL \
             AND f.whole IS NULL AND NOT EXISTS { MATCH (f)-[:ABSORBS {part: true}]->(:Fact) } \
             RETURN f.id",
            &whole,
        )
        .map_err(fail)?;
    if parts.rows().is_empty()
        || parting.parts.len() < 2
        || !analyzer.keep_all(&parting.was, &parting.parts.join(" "))
    {
        return Ok(());
    }
    let named = tx
        .execute(
            "MATCH (:Fact {id: $id})-[link:ABOUT|MENTIONS]->(e:Entity) \
             OPTIONAL MATCH (a:Alias)-[:ALIAS_OF*1..]->(e) \
             RETURN type(link), e.id, link.via, e.name, collect(a.name)",
            &Parameters::from([("id", parting.id.as_str())]),
        )
        .map_err(fail)?;
    let links: Vec<Link> = named
        .rows()
        .iter()
        .filter_map(|row| Link::of(row))
        .collect();
    let named_nowhere = |link: &Link| !parting.parts.iter().any(|text| link.named_in(text));
    for text in &parting.parts {
        let id = new_id();
        let pair = Parameters::from([
            ("id", Value::from(id.as_str())),
            ("whole", Value::from(parting.id.as_str())),
            ("text", Value::from(text.as_str())),
            ("words", Value::from(analyzer.terms(text).join(" "))),
        ]);
        for query in [
            "MATCH (w:Fact {id: $whole}) INSERT (:Fact {id: $id, text: $text, words: $words, \
             valid_from_ms: w.valid_from_ms, source: w.source, created_ms: w.created_ms, \
             style: w.style, ends_ms: w.ends_ms, lasting: w.lasting})\
             -[:ABSORBS {part: true}]->(w)",
            "MATCH (w:Fact {id: $whole})-[:ABSORBS*0..]->(:Fact)-[:EVIDENCE]->(r:Record) \
             WITH DISTINCT r MATCH (f:Fact {id: $id}) INSERT (f)-[:EVIDENCE]->(r)",
        ] {
            tx.execute(query, &pair).map_err(fail)?;
        }
        let says_about = links.iter().any(|link| link.about && link.named_in(text));
        for link in links.iter().filter(|link| {
            link.named_in(text) || (link.about && !says_about) || named_nowhere(link)
        }) {
            let naming = if link.about { "ABOUT" } else { "MENTIONS" };
            alias::link(tx, naming, &id, &link.entity, link.via.as_deref())?;
        }
    }
    tx.execute(
        "MATCH (f:Fact {id: $id}) SET f.valid_to_ms = $at",
        &Parameters::from([
            ("id", Value::from(parting.id.as_str())),
            ("at", Value::from(at)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

struct Link {
    about: bool,
    entity: String,
    via: Option<String>,
    names: Vec<String>,
}

impl Link {
    fn of(row: &[Value]) -> Option<Self> {
        let mut names = match &row[4] {
            Value::List(names) => names.iter().filter_map(graph::text).collect(),
            _ => Vec::new(),
        };
        names.push(graph::text(&row[3])?);
        Some(Self {
            about: graph::text(&row[0])? == "ABOUT",
            entity: graph::text(&row[1])?,
            via: graph::text(&row[2]),
            names: names.iter().map(|name| name.to_lowercase()).collect(),
        })
    }

    fn named_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.names.iter().any(|name| text.contains(name))
    }
}

fn put_together(tx: &mut WriteTransaction<'_>, id: &str) -> Result<(), String> {
    let whole = Parameters::from([("id", id)]);
    let links = tx
        .execute(
            "MATCH (:Fact {id: $id})<-[:ABSORBS {part: true}]-(:Fact)\
             -[link:ABOUT|MENTIONS]->(e:Entity) RETURN DISTINCT type(link), e.id, link.via",
            &whole,
        )
        .map_err(fail)?;
    for row in links.rows() {
        if let (Some(naming), Some(entity)) = (graph::text(&row[0]), graph::text(&row[1])) {
            alias::link(tx, &naming, id, &entity, graph::text(&row[2]).as_deref())?;
        }
    }
    for query in [
        "MATCH (w:Fact {id: $id})<-[:ABSORBS {part: true}]-(:Fact)-[:EVIDENCE]->(r:Record) \
         WITH DISTINCT w, r WHERE NOT EXISTS { MATCH (w)-[:EVIDENCE]->(r) } \
         INSERT (w)-[:EVIDENCE]->(r)",
        "MATCH (w:Fact {id: $id})<-[:ABSORBS {part: true}]-(p:Fact)-[:ABSORBS]->(a:Fact) \
         WHERE a.id <> $id INSERT (w)-[:ABSORBS]->(a)",
        "MATCH (w:Fact {id: $id})<-[:ABSORBS {part: true}]-(p:Fact)-[link:SUPERSEDES]->(o:Fact) \
         INSERT (w)-[:SUPERSEDES {tidying: link.tidying}]->(o)",
        "MATCH (w:Fact {id: $id})<-[:ABSORBS {part: true}]-(p:Fact)-[:APART]-(o:Fact) \
         INSERT (w)-[:APART]->(o)",
        "MATCH (w:Fact {id: $id})<-[:ABSORBS {part: true}]-(p:Fact) \
         SET w.valid_to_ms = NULL, w.whole = true, w.tidied = p.tidied",
        "MATCH (w:Fact {id: $id})<-[:ABSORBS {part: true}]-(p:Fact) \
         WHERE p.valid_to_ms IS NOT NULL SET w.tidied = NULL",
        "MATCH (:Fact {id: $id})<-[:ABSORBS {part: true}]-(p:Fact) DETACH DELETE p",
    ] {
        tx.execute(query, &whole).map_err(fail)?;
    }
    Ok(())
}

fn end(tx: &mut WriteTransaction<'_>, newer: &str, older: &str) -> Result<(), String> {
    let pair = Parameters::from([("newer", Value::from(newer)), ("older", Value::from(older))]);
    let holding = tx
        .execute(
            "MATCH (n:Fact {id: $newer}), (o:Fact {id: $older}) \
             WHERE n.valid_to_ms IS NULL AND o.valid_to_ms IS NULL \
             AND o.valid_from_ms <= n.valid_from_ms RETURN n.id",
            &pair,
        )
        .map_err(fail)?;
    if newer == older || holding.rows().is_empty() {
        return Err(format!("fact {newer} cannot end fact {older}"));
    }
    tx.execute(
        "MATCH (n:Fact {id: $newer}), (o:Fact {id: $older}) \
         INSERT (n)-[:SUPERSEDES {tidying: true}]->(o) SET o.valid_to_ms = n.valid_from_ms",
        &pair,
    )
    .map_err(fail)?;
    Ok(())
}

fn lapse(tx: &mut WriteTransaction<'_>, id: &str, round: i64, at: i64) -> Result<(), String> {
    let compared = tx
        .execute(
            "MATCH (f:Fact {source: 'extracted'}) WHERE f.tidied = $round OR f.lapsed = $round \
             RETURN count(f), count(CASE WHEN f.lapsed = $round THEN 1 END)",
            &Parameters::from([("round", round)]),
        )
        .map_err(fail)?;
    let count = |column: usize| {
        compared
            .rows()
            .first()
            .and_then(|row| graph::int(&row[column]))
            .unwrap_or_default()
    };
    let (compared, lapsed) = (count(0) + 1, count(1) + 1);
    if lapsed > LAPSES_ALWAYS && lapsed * LAPSES_ONE_IN > compared {
        eprintln!(
            "dotori: memory tidying keeps a fact it would end, since it ended {} of {compared}",
            lapsed - 1
        );
        return Ok(());
    }
    tx.execute(
        "MATCH (f:Fact {id: $id}) WHERE f.valid_to_ms IS NULL \
         AND f.lasting IS NULL AND f.valid_from_ms < $at \
         AND NOT EXISTS { MATCH (f)-[:ABSORBS*0..]->(:Fact {source: 'told'}) } \
         AND NOT EXISTS { MATCH (f)-[:ABSORBS*0..]->(:Fact)-[s:SUPERSEDES]->(:Fact) \
         WHERE s.tidying IS NULL } \
         SET f.ends_ms = $at, f.valid_to_ms = $at, f.lapsed = $round",
        &Parameters::from([
            ("id", Value::from(id)),
            ("at", Value::from(at)),
            ("round", Value::from(round)),
        ]),
    )
    .map_err(fail)?;
    Ok(())
}

/// The facts `ids` with every fact they absorbed, and every fact those absorbed, and so on.
pub(crate) fn with_absorbed(
    tx: &mut WriteTransaction<'_>,
    ids: &[String],
) -> Result<Vec<String>, String> {
    let mut all = ids.to_vec();
    let mut next = ids.to_vec();
    while !next.is_empty() {
        next = graph::ids(
            &tx.execute(
                "MATCH (f:Fact)-[:ABSORBS]->(a:Fact) WHERE f.id IN $ids RETURN a.id",
                &Parameters::from([("ids", graph::strings(&next))]),
            )
            .map_err(fail)?,
        )?;
        next.retain(|id| !all.contains(id));
        all.extend(next.iter().cloned());
    }
    Ok(all)
}

#[cfg(test)]
#[path = "absorb.test.rs"]
mod tests;
