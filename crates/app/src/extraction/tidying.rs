//! Tidying memory: joining a group, fact or entity known twice, and rewording old facts.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use dotori_core::llm::TaskRequest;
use dotori_core::lock::locked;
use dotori_memory::EntityCard;
use dotori_memory::EntityTidying;
use dotori_memory::FoundFact;
use dotori_memory::GroupCard;
use dotori_memory::OldFact;
use dotori_memory::Reworded;
use dotori_memory::Tidying;

use crate::fact_style;
use crate::tidy;

use super::Extraction;
use super::Missed;
use super::Narrowed;
use super::TRIES_ALONE;

impl Extraction {
    /// Compares the next group not compared yet with the groups near it, those sharing its
    /// members and those whose members the facts near its names and members name, and joins one
    /// known under two names. A group with none near is marked compared without asking. Says whether there
    /// was one. It fails like [`Self::tidy`].
    pub(crate) async fn tidy_groups(&self) -> Result<bool, String> {
        let Some(group) = self.memory.untidied_group(tidy::GROUP_ROUND).await? else {
            return Ok(false);
        };
        let mut near: Vec<String> = Vec::new();
        for said in std::iter::once(&group.name)
            .chain(&group.names)
            .chain(&group.members)
        {
            match self
                .memory
                .search_facts(said.clone(), tidy::NEIGHBORS)
                .await
            {
                Ok(found) => near.extend(found.facts.into_iter().map(|fact| fact.id)),
                Err(error) => {
                    eprintln!("dotori: memory tidying finds no facts near a group: {error}");
                }
            }
        }
        let mut shown = vec![group.clone()];
        shown.extend(self.memory.groups_near(group.id.clone(), near).await?);
        let joins = if shown.len() < 2 {
            Vec::new()
        } else {
            match self.ask_tidy_groups(&shown).await {
                Ok(joins) => joins,
                Err(Missed::Provider(error)) => return Err(error),
                Err(Missed::Asked(error)) => {
                    if self.tidy_failed_again(&group.id) < TRIES_ALONE {
                        return Err(error);
                    }
                    eprintln!("dotori: memory tidying leaves a group as it is: {error}");
                    Vec::new()
                }
            }
        };
        self.memory
            .join_groups(tidy::GROUP_ROUND, vec![group.id], joins)
            .await?;
        *locked(&self.tidy_failed) = None;
        Ok(true)
    }

    async fn ask_tidy_groups(
        &self,
        shown: &[GroupCard],
    ) -> Result<Vec<(String, Vec<String>)>, Missed> {
        let ids = shown.iter().map(|shown| shown.id.clone()).collect();
        let apart = self.memory.groups_kept_apart(ids).await?;
        let answer = self
            .model
            .task(TaskRequest {
                instructions: String::from(tidy::GROUP_INSTRUCTIONS),
                input: tidy::group_input(shown),
                tool: tidy::group_spec(),
            })
            .await?;
        Ok(tidy::decide_groups(&answer, shown, &apart)?)
    }

    /// Compares the next fact not compared yet with the facts nearest to it, takes those that
    /// say the same thing into one, ends those a newer one changed, and dates those that hold only
    /// until a set day. A fact with no neighbor is asked about alone, for its day. Says whether
    /// there was one. A fact that fails `TRIES_ALONE` times is counted as compared. A provider
    /// that cannot take the request at all fails nothing.
    pub(crate) async fn tidy(&self) -> Result<bool, String> {
        let Some(fact) = self.memory.untidied_fact(tidy::ROUND).await? else {
            return Ok(false);
        };
        let near = match self
            .memory
            .search_holding_facts(fact.text.clone(), tidy::NEIGHBORS + 1)
            .await
        {
            Ok(found) => found.facts,
            Err(error) => {
                eprintln!("dotori: memory tidying finds no facts near one: {error}");
                Vec::new()
            }
        };
        let mut facts = vec![fact.clone()];
        facts.extend(
            near.into_iter()
                .filter(|near| near.id != fact.id)
                .take(usize::try_from(tidy::NEIGHBORS).unwrap_or(usize::MAX)),
        );
        let tidying = match self.ask_tidy(facts).await {
            Ok(tidying) => tidying,
            Err(Missed::Provider(error)) => return Err(error),
            Err(Missed::Asked(error)) => {
                if self.tidy_failed_again(&fact.id) < TRIES_ALONE {
                    return Err(error);
                }
                eprintln!("dotori: memory tidying leaves a fact as it is: {error}");
                Tidying::default()
            }
        };
        self.memory
            .tidy_facts(tidy::ROUND, vec![fact.id], tidying)
            .await?;
        *locked(&self.tidy_failed) = None;
        Ok(true)
    }

    /// Compares the next person, place or thing not compared yet with the others of its kind
    /// that facts near its own name, joins one known under two names, and puts it in the groups
    /// it belongs to. One with no neighbor is asked about alone, for its groups. Says whether
    /// there was one. It fails like [`Self::tidy`].
    pub(crate) async fn tidy_entities(&self) -> Result<bool, String> {
        let Some(entity) = self.memory.untidied_entity(tidy::ENTITY_ROUND).await? else {
            return Ok(false);
        };
        let mut near: Vec<String> = Vec::new();
        for said in std::iter::once(&entity.name).chain(&entity.facts) {
            match self
                .memory
                .search_facts(said.clone(), tidy::NEIGHBORS)
                .await
            {
                Ok(found) => near.extend(found.facts.into_iter().map(|fact| fact.id)),
                Err(error) => {
                    eprintln!("dotori: memory tidying finds no facts near an entity: {error}");
                }
            }
        }
        let mut shown = vec![entity.clone()];
        shown.extend(
            self.memory
                .entities_named_in(near.clone(), entity.kind.clone(), entity.id.clone())
                .await?
                .into_iter()
                .take(usize::try_from(tidy::NEIGHBORS).unwrap_or(usize::MAX)),
        );
        let tidying = match self.ask_tidy_entities(&shown, near).await {
            Ok(tidying) => tidying,
            Err(Missed::Provider(error)) => return Err(error),
            Err(Missed::Asked(error)) => {
                if self.tidy_failed_again(&entity.id) < TRIES_ALONE {
                    return Err(error);
                }
                eprintln!("dotori: memory tidying leaves an entity as it is: {error}");
                EntityTidying::default()
            }
        };
        self.memory
            .tidy_entities(tidy::ENTITY_ROUND, vec![entity.id], tidying)
            .await?;
        *locked(&self.tidy_failed) = None;
        Ok(true)
    }

    async fn ask_tidy_entities(
        &self,
        shown: &[EntityCard],
        near: Vec<String>,
    ) -> Result<EntityTidying, Missed> {
        let ids = shown.iter().map(|shown| shown.id.clone()).collect();
        let apart = self.memory.entities_kept_apart(ids).await?;
        let names = shown
            .iter()
            .flat_map(|shown| std::iter::once(shown.name.clone()).chain(shown.aliases.clone()))
            .collect();
        let groups = self.memory.group_names_near(near, names).await?;
        let answer = self
            .model
            .task(TaskRequest {
                instructions: String::from(tidy::ENTITY_INSTRUCTIONS),
                input: tidy::entity_input(shown, &groups),
                tool: tidy::entity_spec(),
            })
            .await?;
        Ok(tidy::decide_entities(&answer, shown, &apart)?)
    }

    fn tidy_failed_again(&self, id: &str) -> u32 {
        let mut held = locked(&self.tidy_failed);
        let failed = held
            .as_ref()
            .filter(|(failed_id, _)| failed_id == id)
            .map_or(0, |(_, failed)| *failed)
            + 1;
        *held = Some((id.to_owned(), failed));
        failed
    }

    async fn ask_tidy(&self, facts: Vec<FoundFact>) -> Result<Tidying, Missed> {
        let ids: Vec<String> = facts.iter().map(|fact| fact.id.clone()).collect();
        let crossed = self.memory.crossed_facts(ids.clone()).await?;
        let memory = Arc::clone(&self.memory);
        let zone = self.routines.zone();
        let shown = tokio::task::spawn_blocking(move || {
            facts
                .into_iter()
                .map(|fact| {
                    let mut said: Vec<tidy::Said> = memory
                        .fact_detail(&fact.id)?
                        .map(|detail| {
                            detail
                                .records
                                .into_iter()
                                .filter_map(|record| {
                                    Some(tidy::Said {
                                        at_ms: record.at_ms,
                                        text: record.text?,
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    said.sort_by_key(|said| std::cmp::Reverse(said.at_ms));
                    let crossed = crossed
                        .iter()
                        .filter(|(a, _)| *a == fact.id)
                        .map(|(_, b)| b.clone())
                        .collect();
                    Ok(tidy::Shown {
                        fact,
                        said,
                        crossed,
                    })
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .await
        .map_err(|error| error.to_string())??;
        let apart = self.memory.kept_apart(ids).await?;
        let answer = self
            .model
            .task(TaskRequest {
                instructions: String::from(tidy::INSTRUCTIONS),
                input: tidy::input(&shown, &zone),
                tool: tidy::spec(),
            })
            .await?;
        Ok(tidy::decide(&answer, &shown, &apart, &zone)?)
    }

    /// Writes again the next facts written in an older way. Says whether there were any. After
    /// a batch fails, the next one from the same fact holds half as many facts, and a fact that
    /// still fails alone is left as it is. A provider that cannot take the request at all fails
    /// nothing. Once none are left, this process asks no more, since
    /// every fact it writes is in the way facts are written now.
    pub(crate) async fn reword(&self) -> Result<bool, String> {
        if self.restyled.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let mut old = self
            .memory
            .facts_written_before(fact_style::STYLE, fact_style::AT_ONCE)
            .await?;
        let Some(first) = old.first().map(|old| old.fact.id.clone()) else {
            self.restyled.store(true, Ordering::SeqCst);
            return Ok(false);
        };
        let narrowed = locked(&self.reword_narrowed)
            .clone()
            .filter(|narrowed| narrowed.first == first);
        old.truncate(narrowed.as_ref().map_or(old.len(), |it| it.most));
        let reworded = match self.ask_reword(&old).await {
            Ok(reworded) => reworded,
            Err(Missed::Provider(error)) => return Err(error),
            Err(Missed::Asked(error)) => {
                let failed_alone =
                    narrowed.map_or(0, |it| it.failed_alone) + u32::from(old.len() == 1);
                if failed_alone < TRIES_ALONE {
                    *locked(&self.reword_narrowed) = Some(Narrowed {
                        first,
                        most: (old.len() / 2).max(1),
                        failed_alone,
                    });
                    return Err(error);
                }
                eprintln!("dotori: memory rewording leaves a fact as it was written: {error}");
                Vec::new()
            }
        };
        let read = old.into_iter().map(|old| old.fact.id).collect();
        self.memory
            .reword_facts(fact_style::STYLE, read, reworded)
            .await?;
        *locked(&self.reword_narrowed) = None;
        Ok(true)
    }

    async fn ask_reword(&self, old: &[OldFact]) -> Result<Vec<Reworded>, Missed> {
        let answer = self
            .model
            .task(TaskRequest {
                instructions: String::from(fact_style::INSTRUCTIONS),
                input: fact_style::input(old),
                tool: fact_style::spec(),
            })
            .await?;
        Ok(fact_style::decide(&answer, old)?)
    }
}
