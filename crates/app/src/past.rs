//! Finding what was said in the whole raw record, however long ago, and reading the
//! conversation around it. A chat window reads the record itself, off its drawing thread, since
//! the daemon hands it only the latest lines.

use std::collections::HashMap;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_connectors::channel::DECISION;
use dotori_connectors::record::sqlite;
use dotori_connectors::record::sqlite::Numbered;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::message::Address;
use dotori_core::record::RecordError;
use dotori_link::window::ToWindow;

use crate::greeting;
use crate::history;
use crate::query::Query;
use crate::routines;
use crate::routines::ROUTINE;

/// A line of the conversation and where the record keeps it: the number of its record and its
/// place among the lines of that record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    pub(crate) id: String,
    pub(crate) nth: usize,
    pub(crate) line: ToWindow,
    pub(crate) topic: Option<String>,
}

/// Lines found, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) lines: Vec<Said>,
    /// The record to look before for more, when there may be more.
    pub(crate) next: Option<String>,
}

/// A run of the conversation, oldest first, and whether the record holds more on either side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) lines: Vec<Said>,
    pub(crate) older: Option<String>,
    pub(crate) newer: Option<String>,
}

/// The raw record as a conversation.
pub(crate) struct Past {
    record: sqlite::Past,
    places: HashMap<(Option<String>, ThreadRef), Option<Address>>,
}

impl Past {
    /// Opens the record kept in `folder`, only to read.
    pub(crate) fn open(folder: &Path) -> Result<Self, RecordError> {
        Ok(Self {
            record: sqlite::Past::open(folder)?,
            places: HashMap::new(),
        })
    }

    /// The newest lines before the record `before` that hold every word of `query`, about
    /// `count` of them. It gives up with nothing once `wanted` turns false, such as when the
    /// owner typed on.
    pub(crate) fn find(
        &mut self,
        query: &Query,
        before: Option<&str>,
        count: usize,
        wanted: &AtomicBool,
    ) -> Result<Found, RecordError> {
        let Self { record, places } = self;
        let mut found = Found::default();
        let mut failed = None;
        record.texts(before, |id, text| {
            if !wanted.load(Ordering::Relaxed) {
                found = Found::default();
                return ControlFlow::Break(());
            }
            if !query.finds(&[text]) {
                return ControlFlow::Continue(());
            }
            match record
                .record(id)
                .and_then(|kept| kept.map_or(Ok(Vec::new()), |kept| lines(record, places, &kept)))
            {
                Ok(lines) => {
                    found.lines.extend(lines.into_iter().rev().filter(|said| {
                        text_of(&said.line).is_some_and(|text| query.finds(&[text]))
                    }))
                }
                Err(error) => {
                    failed = Some(error);
                    return ControlFlow::Break(());
                }
            }
            if found.lines.len() >= count {
                found.next = Some(id.to_owned());
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        })?;
        failed.map_or(Ok(found), Err)
    }

    /// The conversation around the record `id` in its topic, with up to `count` records on either
    /// side.
    pub(crate) fn around(&mut self, id: &str, count: usize) -> Result<Run, RecordError> {
        let here = self.record.record(id)?;
        let topic = here.as_ref().and_then(|kept| kept.record.topic.clone());
        let mut run = self.before_in_topic(id, topic.as_deref(), count)?;
        if let Some(here) = here {
            run.lines
                .extend(lines(&self.record, &mut self.places, &here)?);
        }
        let after = self.after_in_topic(id, topic.as_deref(), count)?;
        run.lines.extend(after.lines);
        run.newer = after.newer;
        Ok(run)
    }

    /// The lines of the `count` records before `id` in `id`'s topic.
    pub(crate) fn before(&mut self, id: &str, count: usize) -> Result<Run, RecordError> {
        let Some(kept) = self.record.record(id)? else {
            return Ok(Run {
                lines: Vec::new(),
                older: None,
                newer: None,
            });
        };
        self.before_in_topic(id, kept.record.topic.as_deref(), count)
    }

    /// The lines of the `count` records after `id` in `id`'s topic.
    pub(crate) fn after(&mut self, id: &str, count: usize) -> Result<Run, RecordError> {
        let Some(kept) = self.record.record(id)? else {
            return Ok(Run {
                lines: Vec::new(),
                older: None,
                newer: None,
            });
        };
        self.after_in_topic(id, kept.record.topic.as_deref(), count)
    }

    fn before_in_topic(
        &mut self,
        id: &str,
        topic: Option<&str>,
        count: usize,
    ) -> Result<Run, RecordError> {
        let stretch = self.record.before_in_topic(id, topic, count)?;
        Ok(Run {
            lines: self.lines(&stretch.records)?,
            older: stretch.more,
            newer: None,
        })
    }

    fn after_in_topic(
        &mut self,
        id: &str,
        topic: Option<&str>,
        count: usize,
    ) -> Result<Run, RecordError> {
        let stretch = self.record.after_in_topic(id, topic, count)?;
        Ok(Run {
            lines: self.lines(&stretch.records)?,
            older: None,
            newer: stretch.more,
        })
    }

    fn lines(&mut self, kept: &[Numbered]) -> Result<Vec<Said>, RecordError> {
        let mut found = Vec::with_capacity(kept.len());
        for kept in kept {
            found.extend(lines(&self.record, &mut self.places, kept)?);
        }
        Ok(found)
    }
}

fn lines(
    record: &sqlite::Past,
    places: &mut HashMap<(Option<String>, ThreadRef), Option<Address>>,
    kept: &Numbered,
) -> Result<Vec<Said>, RecordError> {
    let at = history::millis(&kept.record);
    let lines = match &kept.record.entry {
        Entry::Heard { message, .. } if message.address.channel.as_str() == DECISION => Vec::new(),
        Entry::Heard { message, .. } => vec![history::heard(message, at)],
        Entry::Acted { actions, .. } => {
            let mut undelivered = record.undelivered(kept)?;
            let mut told = Vec::new();
            for action in actions {
                let Action::Say {
                    thread,
                    content,
                    privately,
                } = action
                else {
                    continue;
                };
                let failed = undelivered
                    .iter()
                    .position(|(to, text, _)| to == thread && text == content.as_str())
                    .map(|n| undelivered.remove(n));
                let key = (kept.record.topic.clone(), *thread);
                if !places.contains_key(&key) {
                    places.insert(
                        key.clone(),
                        record.address(*thread, &kept.id, kept.record.topic.as_deref())?,
                    );
                }
                if let Some(Some(address)) = places.get(&key)
                    && failed.is_none_or(|(_, _, detail)| history::shown_unsent(address, &detail))
                {
                    told.extend(history::told(address, content, *privately, at));
                }
            }
            told
        }
        _ => Vec::new(),
    };
    Ok(lines
        .into_iter()
        .filter_map(greeting::shown)
        .enumerate()
        .map(|(nth, line)| Said {
            id: kept.id.clone(),
            nth,
            line,
            topic: kept.record.topic.clone(),
        })
        .collect())
}

/// The words of a line someone said, as the conversation shows them, or nothing for any other
/// line and for the words a routine runs on, which no window shows.
pub(crate) fn text_of(line: &ToWindow) -> Option<&str> {
    match line {
        ToWindow::Owner { text, .. } | ToWindow::Reply { text, .. } => Some(text),
        ToWindow::Traffic { channel, .. } if channel == DECISION => None,
        ToWindow::Traffic {
            channel, who, text, ..
        } if channel == ROUTINE => (who == "dotori")
            .then(|| routines::delivery(text).map_or(text.as_str(), |(_, rest)| rest)),
        ToWindow::Traffic {
            channel,
            place,
            who,
            text,
            ..
        } if channel == crate::topics::TOPIC => {
            (!(crate::topics::is_reply_place(place) && who != "dotori")).then_some(text.as_str())
        }
        ToWindow::Traffic { text, .. } => Some(text),
        ToWindow::From { line, .. } => text_of(line),
        _ => None,
    }
}

#[cfg(test)]
#[path = "past.test.rs"]
pub(crate) mod tests;
