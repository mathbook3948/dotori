//! The memory page worded for a window on another device, such as a phone: the same overview,
//! facts and detail this PC's page draws, as lines the phone shows as they are.

use dotori_link::window::Around;
use dotori_link::window::FactPage;
use dotori_link::window::FactRow;
use dotori_link::window::Heard;
use dotori_link::window::Hinted;
use dotori_link::window::MemoryList;
use dotori_link::window::Undo;
use dotori_memory::FactDetail;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use dotori_memory::Replaced;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::words::words;

pub(crate) const LIST: u64 = 60;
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
    let facts = if query.is_empty() {
        memory.latest_facts(LIST)
    } else {
        memory
            .search_facts_by_words(query, SEARCH)
            .map(|found| found.facts)
    };
    match (memory.overview(), facts) {
        (Ok(overview), Ok(facts)) => MemoryList {
            query: query.to_owned(),
            overview: (said.overview)(overview.records, overview.facts),
            facts: facts.iter().map(row).collect(),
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

fn row(fact: &FoundFact) -> FactRow {
    FactRow {
        id: fact.id.clone(),
        text: fact.text.clone(),
        learned: date(fact.created_ms),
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

pub(crate) fn date(at_ms: i64) -> String {
    stamp_with(at_ms, "%Y-%m-%d")
}

pub(crate) fn stamp(at_ms: i64) -> String {
    stamp_with(at_ms, "%Y-%m-%d %H:%M")
}

pub(crate) fn stamp_with(at_ms: i64, format: &str) -> String {
    Timestamp::from_millisecond(at_ms)
        .map(|at| {
            at.to_zoned_datetime(TimeZone::system())
                .strftime(format)
                .to_string()
        })
        .unwrap_or_default()
}
