//! The lines of the cards that asked the owner to allow a call, and the lines about a record that
//! go when it is forgotten.

use std::collections::BTreeMap;
use std::path::Path;

use dotori_core::conversation::Action;
use dotori_core::conversation::CardStep;
use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::record::Marked;
use dotori_core::record::RecordError;
use rusqlite::params;

use super::Book;
use super::SqliteStore;
use super::fail;
use super::parse;
use super::years;
use crate::channel::DECISION;
use crate::channel::told_about;

impl SqliteStore {
    /// Every step of every card and every message about what came of one, oldest first.
    pub async fn cards(&self) -> Result<Vec<Marked>, RecordError> {
        self.with(|book, folder, own| {
            let mut found = BTreeMap::new();
            for year in years(folder)? {
                let connection = book.year(folder, year)?;
                let mut query = connection
                    .prepare(
                        "SELECT id, device, line FROM records WHERE kind = 'card' \
                         OR (kind = 'heard' AND channel = ?1)",
                    )
                    .map_err(fail)?;
                let rows = query
                    .query_map([DECISION], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                        ))
                    })
                    .map_err(fail)?;
                for row in rows {
                    let (id, device, line) = row.map_err(fail)?;
                    if let Ok(record) = parse(&line) {
                        found.insert(
                            id,
                            Marked {
                                record,
                                here: device == own,
                                device: Some(device),
                            },
                        );
                    }
                }
            }
            Ok(found.into_values().collect())
        })
        .await
    }
}

/// The card lines that hold what `entries` hold, or that are about the records `ids`, and the
/// lines of what memory the messages in `entries` got, so that what is forgotten leaves them too.
pub(super) fn lines_about(
    book: &mut Book,
    folder: &Path,
    entries: &[Entry],
    ids: &[String],
) -> Result<Vec<(i64, String, String)>, RecordError> {
    let mut calls = Vec::new();
    let mut cards = Vec::new();
    let mut heard = Vec::new();
    for entry in entries {
        if let Entry::Heard { message, .. } = entry {
            heard.push(MessageRef::of(message));
        }
        match entry {
            Entry::Acted { actions, .. } => {
                calls.extend(actions.iter().filter_map(|action| match action {
                    Action::UseTool(call) => Some(call.id.clone()),
                    _ => None,
                }));
            }
            Entry::ToolReturned { call, .. } => calls.push(call.clone()),
            Entry::Heard { message, .. } if message.address.channel.as_str() == DECISION => {
                cards.extend(told_about(&message.id).map(|(card, _)| card));
            }
            _ => {}
        }
    }
    let mut steps = Vec::new();
    let mut recalled = Vec::new();
    for year in years(folder)? {
        let connection = book.year(folder, year)?;
        let mut query = connection
            .prepare("SELECT id, device, line FROM records WHERE kind IN ('card', 'recalled')")
            .map_err(fail)?;
        let rows = query
            .query_map(params![], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(fail)?;
        for row in rows {
            let (id, device, line) = row.map_err(fail)?;
            let step = match parse(&line).map(|record| record.entry) {
                Ok(Entry::Card(step)) => step,
                Ok(Entry::Recalled { message, .. }) => {
                    if heard.contains(&message) {
                        recalled.push((year, id, device));
                    }
                    continue;
                }
                _ => continue,
            };
            let about = ids.iter().any(|id| line.contains(id.as_str()))
                || matches!(&step, CardStep::Asked(asked) if calls.contains(&asked.call.id));
            if about {
                cards.push(step.card());
            }
            steps.push((year, id, device, step.card()));
        }
    }
    Ok(steps
        .into_iter()
        .filter(|(.., card)| cards.contains(card))
        .map(|(year, id, device, _)| (year, id, device))
        .chain(recalled)
        .collect())
}
