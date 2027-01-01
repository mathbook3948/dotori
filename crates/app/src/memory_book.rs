//! What dotori remembers, arranged to be read: a chapter for each part of the owner's life, and in
//! it the facts under what they are about. The memory page of this PC and of a phone both read
//! this, so a fact is found in the same place on each.

use std::collections::HashMap;

use dotori_memory::Area;
use dotori_memory::FoundFact;
use dotori_memory::MapEntity;
use dotori_memory::MemoryMap;
use dotori_memory::Naming;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::when::near_day;

/// How many of the newest facts are shown by the day dotori learned them.
pub(crate) const RECENT: usize = 60;
const ENOUGH: usize = 2;

/// A fact in the book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Noted {
    pub(crate) id: String,
    pub(crate) text: String,
    pub(crate) learned_ms: i64,
    /// The name of what it is about, unless that is the owner.
    pub(crate) subject: Option<String>,
}

impl From<&FoundFact> for Noted {
    fn from(fact: &FoundFact) -> Self {
        Self {
            id: fact.id.clone(),
            text: fact.text.clone(),
            learned_ms: fact.created_ms,
            subject: fact.about.first().cloned(),
        }
    }
}

/// What a heading of a chapter names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Person,
    Organization,
    Place,
    Thing,
    /// One of the owner's PCs.
    Pc,
    /// People, places or things that go together, such as the owner's family.
    Group,
}

impl Kind {
    /// Its name to a window on another device.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Organization => "organization",
            Self::Place => "place",
            Self::Thing => "thing",
            Self::Pc => "pc",
            Self::Group => "group",
        }
    }
}

/// The heading of a section: a person, organization, place, thing or group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Heading {
    pub(crate) id: String,
    pub(crate) kind: Kind,
    pub(crate) name: String,
    /// What it is a part of or the group it is in.
    pub(crate) caption: Option<String>,
    /// Its other names, each by the number that splits it off.
    pub(crate) names: Vec<(String, String)>,
    /// The groups it is in, each with the group's other names.
    pub(crate) groups: Vec<(String, Vec<(String, String)>)>,
    /// Who and what is in it, for a group, by id and name.
    pub(crate) members: Vec<(String, String)>,
}

impl Heading {
    /// Whether there is more to it than its name.
    pub(crate) fn holds_more(&self) -> bool {
        !(self.names.is_empty() && self.groups.is_empty() && self.members.is_empty())
    }
}

/// Facts under one heading, newest first. The facts that share no heading come last, under none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Section {
    pub(crate) heading: Option<Heading>,
    pub(crate) facts: Vec<Noted>,
}

/// The facts of one part of the owner's life.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chapter {
    pub(crate) area: Area,
    pub(crate) sections: Vec<Section>,
}

impl Chapter {
    pub(crate) fn count(&self) -> usize {
        self.sections
            .iter()
            .map(|section| section.facts.len())
            .sum()
    }

    pub(crate) fn facts(&self) -> impl Iterator<Item = &Noted> {
        self.sections.iter().flat_map(|section| &section.facts)
    }
}

/// Everything dotori remembers that still holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Book {
    /// The newest facts, newest first.
    pub(crate) recent: Vec<Noted>,
    /// The parts of the owner's life with a fact in them, in the order they are listed.
    pub(crate) chapters: Vec<Chapter>,
}

impl Book {
    pub(crate) fn of(map: &MemoryMap) -> Self {
        let shelves = Shelves::of(map);
        let noted = |at: usize| {
            let fact = &map.facts[at];
            Noted {
                id: fact.id.clone(),
                text: fact.text.clone(),
                learned_ms: fact.created_ms,
                subject: shelves.homes[at].map(|entity| map.entities[entity].name.clone()),
            }
        };
        let chapters = Area::ALL
            .into_iter()
            .filter_map(|area| {
                let held: Vec<usize> = (0..map.facts.len())
                    .filter(|at| map.facts[*at].area.unwrap_or(Area::Other) == area)
                    .collect();
                (!held.is_empty()).then(|| Chapter {
                    area,
                    sections: shelves
                        .sections(&held)
                        .into_iter()
                        .map(|(under, facts)| Section {
                            heading: under.map(|under| shelves.heading(under)),
                            facts: facts.into_iter().map(noted).collect(),
                        })
                        .collect(),
                })
            })
            .collect();
        Self {
            recent: (0..map.facts.len().min(RECENT)).map(noted).collect(),
            chapters,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.recent.is_empty()
    }

    pub(crate) fn chapter(&self, area: Area) -> Option<&Chapter> {
        self.chapters.iter().find(|chapter| chapter.area == area)
    }

    /// The fact `id`, if the book has it.
    pub(crate) fn fact(&self, id: &str) -> Option<&Noted> {
        self.chapters
            .iter()
            .flat_map(Chapter::facts)
            .find(|fact| fact.id == id)
    }

    /// The part of the owner's life the fact `id` is in, if the book has it.
    pub(crate) fn area_of(&self, id: &str) -> Option<Area> {
        self.chapters
            .iter()
            .find(|chapter| chapter.facts().any(|fact| fact.id == id))
            .map(|chapter| chapter.area)
    }

    pub(crate) fn headings_mut(&mut self) -> impl Iterator<Item = &mut Heading> {
        self.chapters
            .iter_mut()
            .flat_map(|chapter| &mut chapter.sections)
            .filter_map(|section| section.heading.as_mut())
    }
}

/// Puts `fact` among `facts`, which are newest first, where the time it was learned puts it.
pub(crate) fn put_in<'a>(facts: &mut Vec<&'a Noted>, fact: &'a Noted) {
    let order = |fact: &'a Noted| (fact.learned_ms, fact.id.as_str());
    let at = facts.partition_point(|other| order(other) > order(fact));
    facts.insert(at, fact);
}

/// `facts`, newest first, by the day dotori learned them, each day named from `today`.
pub(crate) fn by_day<'a>(
    facts: impl IntoIterator<Item = &'a Noted>,
    zone: &TimeZone,
    today: Date,
) -> Vec<(String, Vec<&'a Noted>)> {
    let mut days: Vec<(Option<Date>, Vec<&Noted>)> = Vec::new();
    for fact in facts {
        let day = Timestamp::from_millisecond(fact.learned_ms)
            .ok()
            .map(|at| at.to_zoned_datetime(zone.clone()).date());
        match days.last_mut() {
            Some((last, facts)) if *last == day => facts.push(fact),
            _ => days.push((day, vec![fact])),
        }
    }
    days.into_iter()
        .map(|(day, facts)| {
            let name = day.map(|day| near_day(day, today)).unwrap_or_default();
            (name, facts)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Under {
    Entity(usize),
    Group(usize),
}

struct Shelves<'a> {
    map: &'a MemoryMap,
    homes: Vec<Option<usize>>,
    entities: HashMap<&'a str, usize>,
    groups: HashMap<&'a str, usize>,
}

impl<'a> Shelves<'a> {
    fn of(map: &'a MemoryMap) -> Self {
        let entities: HashMap<&str, usize> = map
            .entities
            .iter()
            .enumerate()
            .map(|(at, entity)| (entity.id.as_str(), at))
            .collect();
        let facts: HashMap<&str, usize> = map
            .facts
            .iter()
            .enumerate()
            .map(|(at, fact)| (fact.id.as_str(), at))
            .collect();
        let mut named: Vec<[Vec<usize>; 2]> = vec![Default::default(); map.facts.len()];
        let mut counts = vec![0usize; map.entities.len()];
        for link in &map.links {
            if let (Some(fact), Some(entity)) = (
                facts.get(link.fact.as_str()),
                entities.get(link.entity.as_str()),
            ) {
                named[*fact][usize::from(link.naming == Naming::Mentions)].push(*entity);
                counts[*entity] += 1;
            }
        }
        let homes = named
            .into_iter()
            .map(|[about, mentions]| {
                let named = if about.is_empty() { mentions } else { about };
                named.into_iter().min_by(|a, b| {
                    counts[*b]
                        .cmp(&counts[*a])
                        .then_with(|| map.entities[*a].id.cmp(&map.entities[*b].id))
                })
            })
            .collect();
        Self {
            map,
            homes,
            entities,
            groups: map
                .groups
                .iter()
                .enumerate()
                .map(|(at, group)| (group.name.as_str(), at))
                .collect(),
        }
    }

    fn sections(&self, held: &[usize]) -> Vec<(Option<Under>, Vec<usize>)> {
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for home in held.iter().filter_map(|at| self.homes[*at]) {
            *counts.entry(home).or_default() += 1;
        }
        let own = |entity: usize| {
            counts
                .get(&entity)
                .is_some_and(|count| *count >= ENOUGH || !self.entity(entity).aliases.is_empty())
        };
        let mut grouped: HashMap<usize, usize> = HashMap::new();
        for (entity, count) in &counts {
            if !own(*entity)
                && let Some(group) = self.group(*entity)
            {
                *grouped.entry(group).or_default() += count;
            }
        }
        let place = |entity: usize| {
            if own(entity) {
                return Some(Under::Entity(entity));
            }
            let group = self.group(entity);
            if let Some(group) = group.filter(|group| grouped[group] >= ENOUGH) {
                return Some(Under::Group(group));
            }
            self.whole(&self.entity(entity).part_of)
                .filter(|whole| own(*whole))
                .or(group.map(|_| entity))
                .map(Under::Entity)
        };
        let mut sections: Vec<(Option<Under>, Vec<usize>)> = Vec::new();
        for at in held {
            let under = self.homes[*at].and_then(place);
            match sections.iter_mut().find(|(known, _)| *known == under) {
                Some((_, facts)) => facts.push(*at),
                None => sections.push((under, vec![*at])),
            }
        }
        sections.sort_by_key(|(under, _)| under.is_none());
        sections
    }

    fn entity(&self, at: usize) -> &'a MapEntity {
        &self.map.entities[at]
    }

    fn group(&self, entity: usize) -> Option<usize> {
        let name = self.entity(entity).groups.first()?;
        self.groups.get(name.as_str()).copied()
    }

    fn whole(&self, part_of: &[String]) -> Option<usize> {
        self.entities.get(part_of.first()?.as_str()).copied()
    }

    fn heading(&self, under: Under) -> Heading {
        let whole = |part_of: &[String]| {
            self.whole(part_of)
                .map(|whole| self.entity(whole).name.clone())
        };
        match under {
            Under::Entity(at) => {
                let entity = self.entity(at);
                Heading {
                    id: entity.id.clone(),
                    kind: match entity.kind.as_str() {
                        "person" => Kind::Person,
                        "organization" => Kind::Organization,
                        "place" => Kind::Place,
                        _ if entity.pc => Kind::Pc,
                        _ => Kind::Thing,
                    },
                    name: entity.name.clone(),
                    caption: whole(&entity.part_of).or_else(|| entity.groups.first().cloned()),
                    names: entity.aliases.clone(),
                    groups: entity
                        .groups
                        .iter()
                        .map(|name| {
                            let names = self
                                .groups
                                .get(name.as_str())
                                .map(|at| self.map.groups[*at].names.clone());
                            (name.clone(), names.unwrap_or_default())
                        })
                        .collect(),
                    members: Vec::new(),
                }
            }
            Under::Group(at) => {
                let group = &self.map.groups[at];
                Heading {
                    id: group.id.clone(),
                    kind: Kind::Group,
                    name: group.name.clone(),
                    caption: whole(&group.part_of),
                    names: group.names.clone(),
                    groups: Vec::new(),
                    members: self
                        .map
                        .entities
                        .iter()
                        .filter(|entity| entity.groups.contains(&group.name))
                        .map(|entity| (entity.id.clone(), entity.name.clone()))
                        .collect(),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "memory_book.test.rs"]
mod tests;
