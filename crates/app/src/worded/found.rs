//! What a search of the raw record found and the conversation around a found line, worded the
//! way every window shows them, on this PC and on another device.

use std::ops::Range;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use dotori_link::window::Finds;
use dotori_link::window::Hit;
use dotori_link::window::Mark;
use dotori_link::window::PastLine;
use dotori_link::window::PastRun;
use dotori_link::window::ToWindow;
use dotori_link::window::Toward;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use unicode_segmentation::UnicodeSegmentation;

use crate::identity;
use crate::notices;
use crate::past;
use crate::past::Past;
use crate::past::Run;
use crate::past::Said;
use crate::query::Query;
use crate::routines::ROUTINE;
use crate::when::near_day;
use crate::when::said_at;
use crate::when::today;
use crate::words::words;

/// How many lines one look for more finds.
pub(crate) const PAGE: usize = 50;
/// How many records a run reads on each side of a record.
pub(crate) const NEAR: usize = 30;
const LEAD: usize = 12;
const AHEAD: usize = 28;

/// Who said a found line, as the list of found lines names them.
pub(crate) fn who(said: &ToWindow) -> String {
    match said {
        ToWindow::Traffic { channel, place, .. } if channel == ROUTINE => place.clone(),
        ToWindow::Traffic { who, .. } if who == "dotori" => identity::name(),
        ToWindow::Traffic { .. } | ToWindow::Owner { .. } => String::from(words().chat.me),
        _ => identity::name(),
    }
}

/// The words of a found line on one line, cut to start near the first match, and where the
/// matches are in them.
pub(crate) fn snippet(said: &ToWindow, query: &Query) -> (String, Vec<Range<usize>>) {
    let text = past::text_of(said).unwrap_or_default();
    let by_owner = match said {
        ToWindow::Owner { .. } => true,
        ToWindow::Traffic { who, .. } => who != "dotori",
        _ => false,
    };
    let whole = if by_owner {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        notices::flat(text)
    };
    let first = query.places(&whole).into_iter().next();
    let from = first.map_or(0, |place| start_near(&whole, &place));
    let shown = if from == 0 {
        whole
    } else {
        format!("…{}", &whole[from..])
    };
    let places = query.places(&shown);
    (shown, places)
}

/// The day a found line was said, read in `zone` on `today`.
pub(crate) fn day(said: &ToWindow, zone: &TimeZone, today: Date) -> Option<String> {
    said_at(said)
        .and_then(|at| Timestamp::from_millisecond(at).ok())
        .map(|at| near_day(at.to_zoned_datetime(zone.clone()).date(), today))
}

fn start_near(text: &str, place: &Range<usize>) -> usize {
    if text[..place.end].graphemes(true).count() <= AHEAD {
        return 0;
    }
    let lead = text[..place.start]
        .grapheme_indices(true)
        .rev()
        .take(LEAD)
        .last()
        .map_or(place.start, |(at, _)| at);
    text[lead..place.start]
        .find(' ')
        .map_or(lead, |blank| lead + blank + 1)
}

fn units(text: &str, upto: usize) -> u32 {
    u32::try_from(text[..upto].encode_utf16().count()).unwrap_or(u32::MAX)
}

fn hit(
    said: &Said,
    query: &Query,
    zone: &TimeZone,
    today: Date,
    topics: &std::collections::HashMap<String, String>,
) -> Hit {
    let (text, places) = snippet(&said.line, query);
    Hit {
        id: said.id.clone(),
        nth: u32::try_from(said.nth).unwrap_or(u32::MAX),
        who: who(&said.line),
        marks: places
            .iter()
            .map(|place| Mark {
                from: units(&text, place.start),
                to: units(&text, place.end),
            })
            .collect(),
        text,
        day: day(&said.line, zone, today),
        topic: said.topic.as_deref().and_then(|id| topics.get(id)).cloned(),
        channel: match &said.line {
            ToWindow::Traffic { channel, .. } => Some(channel.clone()),
            _ => None,
        },
    }
}

/// What the search for `typed` finds in the record kept in `folder` before the record `before`,
/// for a window on another device. Nothing typed finds nothing.
pub(crate) fn found(
    folder: &Path,
    zone: &TimeZone,
    typed: &str,
    before: Option<&str>,
    wanted: &AtomicBool,
    topics: &std::collections::HashMap<String, String>,
) -> Finds {
    let none = String::from(words().chat.find_none);
    let query = Query::of(typed);
    if query.is_empty() {
        return Finds {
            none,
            ..Finds::default()
        };
    }
    let read = Past::open(folder).and_then(|mut past| past.find(&query, before, PAGE, wanted));
    match read {
        Ok(found) => {
            let today = today(zone);
            Finds {
                hits: found
                    .lines
                    .iter()
                    .map(|said| hit(said, &query, zone, today, topics))
                    .collect(),
                next: found.next,
                none,
                failed: None,
            }
        }
        Err(_) => Finds {
            none,
            failed: Some(String::from(words().chat.find_failed)),
            ..Finds::default()
        },
    }
}

/// The conversation `toward` a side of the record `id` in the record kept in `folder`, for a
/// window on another device.
pub(crate) fn shown(folder: &Path, id: &str, toward: Toward) -> PastRun {
    let read = Past::open(folder).and_then(|mut past| match toward {
        Toward::Around => past.around(id, NEAR),
        Toward::Before => past.before(id, NEAR),
        Toward::After => past.after(id, NEAR),
    });
    match read {
        Ok(Run {
            lines,
            older,
            newer,
        }) => PastRun {
            lines: lines
                .into_iter()
                .map(|said| PastLine {
                    id: said.id,
                    nth: u32::try_from(said.nth).unwrap_or(u32::MAX),
                    line: said.line,
                })
                .collect(),
            older,
            newer,
            failed: None,
        },
        Err(_) => PastRun {
            failed: Some(String::from(words().chat.find_failed)),
            ..PastRun::default()
        },
    }
}

#[cfg(test)]
#[path = "found.test.rs"]
mod tests;
