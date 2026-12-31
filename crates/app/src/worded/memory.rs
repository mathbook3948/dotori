//! The memory page worded for a window on another device, such as a phone: the same overview,
//! facts and detail this PC's page draws, as lines the phone shows as they are.

use dotori_link::window::Around;
use dotori_link::window::FactPage;
use dotori_link::window::FactRow;
use dotori_link::window::HeadingGroup;
use dotori_link::window::HeadingName;
use dotori_link::window::Heard;
use dotori_link::window::Hinted;
use dotori_link::window::MemoryList;
use dotori_link::window::MemoryPart;
use dotori_link::window::MemorySection;
use dotori_link::window::Undo;
use dotori_memory::Area;
use dotori_memory::FactDetail;
use dotori_memory::Memory;
use dotori_memory::Replaced;
use jiff::tz::TimeZone;

use crate::memory_book::Book;
use crate::memory_book::Chapter;
use crate::memory_book::Noted;
use crate::memory_book::by_day;
use crate::when;
use crate::words::words;

const PREVIEWED: usize = 3;
pub(crate) const SEARCH: u64 = 60;

/// The memory page: the newest facts, or those `query` finds when it is not empty.
pub(crate) fn listed(memory: &Memory, query: &str) -> MemoryList {
    let said = &words().memory;
    let query = query.trim();
    let empty = if query.is_empty() {
        Hinted {
            title: said.empty.to_owned(),
            hint: said.empty_hint.to_owned(),
        }
    } else {
        Hinted {
            title: said.no_match.to_owned(),
            hint: String::new(),
        }
    };
    let read = if query.is_empty() {
        memory.whole_map().map(|map| {
            let book = Book::of(&map);
            (book.recent.iter().map(row).collect(), parts(&book))
        })
    } else {
        memory.search_facts_by_words(query, SEARCH).map(|found| {
            (
                found
                    .facts
                    .iter()
                    .map(|fact| row(&Noted::from(fact)))
                    .collect(),
                Vec::new(),
            )
        })
    };
    match (memory.overview(), read) {
        (Ok(overview), Ok((facts, parts))) => MemoryList {
            query: query.to_owned(),
            overview: (said.overview)(overview.records, overview.facts),
            facts,
            parts,
            empty,
            failed: None,
        },
        (Err(error), _) | (_, Err(error)) => {
            eprintln!("dotori: memory for a phone: {error}");
            MemoryList {
                query: query.to_owned(),
                empty,
                failed: Some(said.failed.to_owned()),
                ..MemoryList::default()
            }
        }
    }
}

/// The fact `id` opened, or `None` when there is none by that id or it could not be read.
pub(crate) fn shown(memory: &Memory, id: &str) -> Option<FactPage> {
    match memory.fact_detail(id) {
        Ok(detail) => detail.map(|detail| page(&detail)),
        Err(error) => {
            eprintln!("dotori: a fact for a phone: {error}");
            None
        }
    }
}

fn row(fact: &Noted) -> FactRow {
    FactRow {
        id: fact.id.clone(),
        text: fact.text.clone(),
        learned: date(fact.learned_ms),
        subject: fact.subject.clone().unwrap_or_default(),
    }
}

fn parts(book: &Book) -> Vec<MemoryPart> {
    if book.is_empty() {
        return Vec::new();
    }
    let said = &words().memory;
    let zone = TimeZone::system();
    let days = by_day(&book.recent, &zone, when::today(&zone));
    let learned: Vec<String> = days
        .iter()
        .take(2)
        .map(|(day, facts)| (said.learned_on)(day, facts.len()))
        .collect();
    let recent = MemoryPart {
        id: String::from("recent"),
        name: said.recent.to_owned(),
        about: learned.join(", "),
        count: None,
        sections: days
            .into_iter()
            .enumerate()
            .map(|(at, (day, facts))| MemorySection {
                id: format!("day-{at}"),
                kind: String::from("day"),
                name: day,
                caption: String::new(),
                names: Vec::new(),
                groups: Vec::new(),
                members: Vec::new(),
                facts: facts.into_iter().map(row).collect(),
            })
            .collect(),
    };
    std::iter::once(recent)
        .chain(book.chapters.iter().map(part))
        .collect()
}

fn names_of(names: &[(String, String)]) -> Vec<HeadingName> {
    names
        .iter()
        .map(|(id, name)| HeadingName {
            id: id.clone(),
            name: name.clone(),
        })
        .collect()
}

fn part(chapter: &Chapter) -> MemoryPart {
    let headings = chapter
        .sections
        .iter()
        .filter_map(|section| Some(section.heading.as_ref()?.name.as_str()));
    let subjects = chapter
        .sections
        .iter()
        .filter(|section| section.heading.is_none())
        .flat_map(|section| &section.facts)
        .filter_map(|fact| fact.subject.as_deref());
    let mut names: Vec<&str> = Vec::new();
    for name in headings.chain(subjects) {
        if names.len() < PREVIEWED && !names.contains(&name) {
            names.push(name);
        }
    }
    let alone = chapter.sections.len() == 1;
    MemoryPart {
        id: chapter.area.name().to_owned(),
        name: area_name(chapter.area).to_owned(),
        about: names.join(", "),
        count: Some(chapter.count()),
        sections: chapter
            .sections
            .iter()
            .map(|section| {
                let facts = section
                    .facts
                    .iter()
                    .map(|fact| FactRow {
                        subject: String::new(),
                        ..row(fact)
                    })
                    .collect();
                match &section.heading {
                    Some(heading) => MemorySection {
                        id: heading.id.clone(),
                        kind: heading.kind.name().to_owned(),
                        name: heading.name.clone(),
                        caption: heading.caption.clone().unwrap_or_default(),
                        names: names_of(&heading.names),
                        groups: heading
                            .groups
                            .iter()
                            .map(|(name, names)| HeadingGroup {
                                name: name.clone(),
                                names: names_of(names),
                            })
                            .collect(),
                        members: names_of(&heading.members),
                        facts,
                    },
                    None => MemorySection {
                        id: String::from("rest"),
                        kind: String::from("rest"),
                        name: if alone {
                            String::new()
                        } else {
                            words().memory.other.to_owned()
                        },
                        caption: String::new(),
                        names: Vec::new(),
                        groups: Vec::new(),
                        members: Vec::new(),
                        facts,
                    },
                }
            })
            .collect(),
    }
}

fn page(detail: &FactDetail) -> FactPage {
    let said = &words().memory;
    let heard = detail
        .records
        .iter()
        .map(|record| Heard {
            id: record.record.clone(),
            text: record.text.clone().unwrap_or_default(),
            channel: record.channel.clone().filter(|channel| channel != "app"),
            at: stamp(record.at_ms),
        })
        .collect();
    let undo = |fact: &str, label: &str| {
        Some(Undo {
            fact: fact.to_owned(),
            label: label.to_owned(),
        })
    };
    let mut around: Vec<Around> = detail
        .absorbed
        .iter()
        .map(|fact| Around {
            id: fact.id.clone(),
            label: said.absorbed.to_owned(),
            text: fact.text.clone(),
            when: date(fact.valid_from_ms),
            opens: false,
            undo: undo(&fact.id, said.split),
        })
        .collect();
    let related = |label: &str, replaced: &Replaced, taken_back: &str| Around {
        id: replaced.fact.id.clone(),
        label: label.to_owned(),
        text: replaced.fact.text.clone(),
        when: match replaced.fact.valid_to_ms {
            Some(end) => format!("{} ~ {}", date(replaced.fact.valid_from_ms), date(end)),
            None => date(replaced.fact.valid_from_ms),
        },
        opens: true,
        undo: if replaced.by_tidying {
            undo(taken_back, said.undo_change)
        } else {
            None
        },
    };
    around.extend(
        detail
            .previous
            .iter()
            .map(|previous| related(said.previous, previous, &previous.fact.id)),
    );
    around.extend(
        detail
            .next
            .iter()
            .map(|next| related(said.next, next, &detail.fact.id)),
    );
    if detail.passed
        && let Some(end) = detail.fact.valid_to_ms
    {
        around.push(Around {
            id: String::from("passed"),
            label: said.last_day.to_owned(),
            text: date(end - 1),
            when: String::new(),
            opens: false,
            undo: undo(&detail.fact.id, said.undo_change),
        });
    }
    FactPage {
        id: detail.fact.id.clone(),
        text: detail.fact.text.clone(),
        learned: date(detail.fact.created_ms),
        heard,
        around,
    }
}

/// The name of a part of the owner's life.
pub(crate) fn area_name(area: Area) -> &'static str {
    let said = &words().memory;
    match area {
        Area::Work => said.work,
        Area::Projects => said.projects,
        Area::People => said.people,
        Area::Life => said.life,
        Area::Money => said.money,
        Area::Devices => said.devices,
        Area::Other => said.other,
    }
}

/// The day of `at_ms`, as the owner reads it today.
pub(crate) fn date(at_ms: i64) -> String {
    let zone = TimeZone::system();
    when::day_of(at_ms, &zone, when::today(&zone))
}

/// The day and the time of `at_ms`, as the owner reads them today.
pub(crate) fn stamp(at_ms: i64) -> String {
    let zone = TimeZone::system();
    when::moment(at_ms, &zone, when::today(&zone))
}
