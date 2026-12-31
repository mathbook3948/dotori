//! What a conversation is about. A message often leaves out what everyone in it knows, such as
//! which project to merge, and no likeness between that message and a fact can tell. So the lines
//! before it count too: a name said in them, or a fact attached to them, speaks for the entity,
//! less with every line since, and less for a name heard all the time. A fact about what the
//! conversation is about is taken to be nearer. A name is looked for where a word
//! starts, also without its spaces. Any Hangul may follow it, since particles do, so a longer word
//! that starts with it counts as well.
//!
//! Messages looked up together do not know yet what the others got, so those lines speak by the
//! names in them alone.

use std::collections::HashMap;
use std::collections::HashSet;

use rhizodb::Parameters;

use super::analyzer::Analyzer;
use super::cues::rare;
use super::graph;
use super::graph::Graph;
use super::graph::text;

/// How much nearer a fact is when the conversation is about nothing but its entity.
pub(crate) const NEARER: f64 = 0.1;
/// How much farther every fact is then, so that the facts brought nearer take the place of others.
pub(crate) const FARTHER: f64 = 0.0125;
const FADES: f64 = 0.85;
const NAMED: f64 = 3.0;
const ATTACHED: f64 = 1.0;
const SHORTEST_NAME: usize = 2;

/// One line of a conversation, with the facts that were attached to it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub said: String,
    pub facts: Vec<String>,
}

/// What a conversation is about, each from 0 to 1.
#[derive(Debug, Default)]
pub(crate) struct About {
    /// How much it is about the entities of each fact. Facts it is not about are left out.
    pub(crate) facts: HashMap<String, f64>,
    /// How much it is about anything known.
    pub(crate) anything: f64,
}

#[derive(Default)]
struct Entity {
    names: HashSet<String>,
    facts: HashSet<String>,
}

impl Graph {
    /// What the conversation `talk`, whose last line was heard at `heard_ms`, is about.
    pub(crate) fn talked_about(
        &self,
        analyzer: &Analyzer,
        talk: &[Line],
        heard_ms: i64,
    ) -> Result<About, String> {
        let entities = self.entities_of_live_facts()?;
        let lines: Vec<String> = talk.iter().map(|line| line.said.to_lowercase()).collect();
        let named: Vec<Vec<bool>> = entities
            .iter()
            .map(|entity| {
                lines
                    .iter()
                    .map(|line| entity.names.iter().any(|name| says(line, name)))
                    .collect()
            })
            .collect();
        let weights = self.weights(analyzer, &entities, &named, heard_ms)?;
        let mut shares = vec![0.0; entities.len()];
        for (n, line) in talk.iter().enumerate() {
            let attached: Vec<f64> = entities
                .iter()
                .map(|entity| {
                    line.facts
                        .iter()
                        .filter(|fact| entity.facts.contains(*fact))
                        .count() as f64
                })
                .collect();
            let all = attached.iter().sum::<f64>().max(1.0);
            for (entity, share) in shares.iter_mut().enumerate() {
                *share *= FADES;
                *share += ATTACHED * attached[entity] / all;
                if named[entity][n] {
                    *share += weights[entity];
                }
            }
        }
        let sum = shares.iter().sum::<f64>();
        let all = sum.max(1.0);
        let mut about: HashMap<String, f64> = HashMap::new();
        for (entity, share) in entities.into_iter().zip(shares) {
            if share > 0.0 {
                for fact in entity.facts {
                    *about.entry(fact).or_default() += share / all;
                }
            }
        }
        for share in about.values_mut() {
            *share = share.min(1.0);
        }
        Ok(About {
            facts: about,
            anything: sum.min(1.0),
        })
    }

    fn entities_of_live_facts(&self) -> Result<Vec<Entity>, String> {
        let found = self.execute(
            concat!(
                "MATCH (f:Fact)-[:ABOUT]->(e:Entity) WHERE ",
                graph::live!(),
                " RETURN e.id, e.name, f.id"
            ),
            &Parameters::from([graph::now()]),
        )?;
        let mut entities: HashMap<String, Entity> = HashMap::new();
        for row in found.rows() {
            let (Some(id), Some(name), Some(fact)) = (text(&row[0]), text(&row[1]), text(&row[2]))
            else {
                continue;
            };
            let entity = entities.entry(id).or_default();
            entity.facts.insert(fact);
            entity.name(&name);
        }
        let found = self.execute(
            "MATCH (a:Alias)-[:ALIAS_OF*1..]->(e:Entity) RETURN e.id, a.name",
            &Parameters::new(),
        )?;
        for row in found.rows() {
            let (Some(id), Some(name)) = (text(&row[0]), text(&row[1])) else {
                continue;
            };
            if let Some(entity) = entities.get_mut(&id) {
                entity.name(&name);
            }
        }
        Ok(entities.into_values().collect())
    }

    fn weights(
        &self,
        analyzer: &Analyzer,
        entities: &[Entity],
        named: &[Vec<bool>],
        heard_ms: i64,
    ) -> Result<Vec<f64>, String> {
        if !named.iter().flatten().any(|named| *named) {
            return Ok(vec![0.0; entities.len()]);
        }
        let heard = self.words_heard_before(heard_ms)?;
        let heard: Vec<HashSet<&str>> = heard
            .iter()
            .map(|words| words.split(' ').collect())
            .collect();
        Ok(entities
            .iter()
            .zip(named)
            .map(|(entity, named)| {
                if !named.contains(&true) {
                    return 0.0;
                }
                let names: Vec<Vec<String>> = entity
                    .names
                    .iter()
                    .map(|name| analyzer.terms(name))
                    .collect();
                let said = heard
                    .iter()
                    .filter(|words| {
                        names.iter().any(|name| {
                            !name.is_empty()
                                && name.iter().all(|term| words.contains(term.as_str()))
                        })
                    })
                    .count();
                NAMED * rare(said as f64, heard.len() as f64).min(1.0)
            })
            .collect())
    }
}

impl Entity {
    fn name(&mut self, name: &str) {
        let name = name.trim().to_lowercase();
        if name.chars().count() >= SHORTEST_NAME {
            self.names.insert(name.split_whitespace().collect());
            self.names.insert(name);
        }
    }
}

fn says(text: &str, name: &str) -> bool {
    let hangul = |it: char| matches!(it, '가'..='힣' | 'ㄱ'..='ㅣ');
    let bare = !name.ends_with(hangul);
    text.match_indices(name).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + name.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric)
            && !(bare && after.is_some_and(|it| it.is_alphanumeric() && !hangul(it)))
    })
}

#[cfg(test)]
#[path = "talk.test.rs"]
mod tests;
