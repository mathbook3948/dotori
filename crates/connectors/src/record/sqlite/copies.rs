//! Copying records between PCs: which records each PC holds, the records made after a mark,
//! and taking in copies from the others.

use std::collections::BTreeMap;

use dotori_core::record::RecordError;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use crate::record::form::Line;

use super::SqliteStore;
use super::fail;
use super::insert_and_note_arrival;
use super::year_of;
use super::years;

/// A record as it travels between PCs: its number, the PC that made it, and its full form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copied {
    pub id: String,
    pub device: String,
    pub line: String,
}

impl SqliteStore {
    /// The highest record number each PC made, among the records here.
    pub async fn marks(&self) -> Result<BTreeMap<String, String>, RecordError> {
        self.with(|book, folder, _| {
            let mut marks = BTreeMap::<String, String>::new();
            for year in years(folder)? {
                let connection = book.year(folder, year)?;
                let mut query = connection
                    .prepare(
                        "SELECT device, max(id) FROM \
                         (SELECT device, id FROM records \
                          UNION ALL SELECT device, id FROM forgotten WHERE held = 1) \
                         GROUP BY device",
                    )
                    .map_err(fail)?;
                let rows = query
                    .query_map([], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(fail)?;
                for row in rows {
                    let (device, highest) = row.map_err(fail)?;
                    let mark = marks.entry(device).or_default();
                    if highest > *mark {
                        *mark = highest;
                    }
                }
            }
            Ok(marks)
        })
        .await
    }

    /// The records `device` made with numbers above `after`, in order, at most `count` of them
    /// and about `bytes` long.
    pub async fn after(
        &self,
        device: &str,
        after: &str,
        count: usize,
        bytes: usize,
    ) -> Result<Vec<Copied>, RecordError> {
        let device = device.to_owned();
        let after = after.to_owned();
        self.with(move |book, folder, _| {
            let mut found = Vec::new();
            for year in years(folder)? {
                let connection = book.year(folder, year)?;
                let mut query = connection
                    .prepare(
                        "SELECT id, line FROM records WHERE device = ?1 AND id > ?2 \
                         ORDER BY id LIMIT ?3",
                    )
                    .map_err(fail)?;
                let rows = query
                    .query_map(params![device, after, count as i64], |row| {
                        Ok(Copied {
                            id: row.get(0)?,
                            device: device.clone(),
                            line: row.get(1)?,
                        })
                    })
                    .map_err(fail)?;
                for row in rows {
                    found.push(row.map_err(fail)?);
                }
            }
            found.sort_by(|a, b| a.id.cmp(&b.id));
            let mut size = 0;
            let kept = found
                .iter()
                .take(count)
                .take_while(|copied| {
                    let fits = size == 0 || size + copied.line.len() <= bytes;
                    size += copied.line.len();
                    fits
                })
                .count();
            found.truncate(kept);
            Ok(found)
        })
        .await
    }

    /// Stores records another PC made, keeping their numbers. Records already here are passed
    /// over. Says how many were new.
    pub async fn copy_in(&self, copies: Vec<Copied>) -> Result<usize, RecordError> {
        self.with(move |book, folder, _| {
            let mut parsed = Vec::with_capacity(copies.len());
            for copied in &copies {
                let number = Uuid::parse_str(&copied.id)
                    .map_err(|error| fail(format!("record {}: {error}", copied.id)))?;
                if number.hyphenated().to_string() != copied.id {
                    return Err(fail(format!(
                        "record {} is not written as usual",
                        copied.id
                    )));
                }
                let line: Line = serde_json::from_str(&copied.line)
                    .map_err(|error| fail(format!("record {}: {error}", copied.id)))?;
                let at_ms = line.at_ms();
                let record = line
                    .into_record()
                    .map_err(|detail| fail(format!("record {}: {detail}", copied.id)))?;
                parsed.push((copied, at_ms, record));
            }
            let mut added = 0;
            let mut by_year = BTreeMap::<i64, Vec<_>>::new();
            let held = years(folder)?;
            let mut refused = Vec::new();
            'rows: for (copied, at_ms, record) in parsed {
                for year in &held {
                    let stone: Option<(String, bool)> = book
                        .year(folder, *year)?
                        .query_row(
                            "SELECT device, held FROM forgotten WHERE id = ?1",
                            [&copied.id],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()
                        .map_err(fail)?;
                    if let Some((device, held)) = stone
                        && device == copied.device
                    {
                        if !held {
                            refused.push((*year, copied.id.clone()));
                        }
                        continue 'rows;
                    }
                }
                by_year
                    .entry(year_of(record.at))
                    .or_default()
                    .push((copied, at_ms, record));
            }
            for (year, rows) in by_year {
                let connection = book.year(folder, year)?;
                let batch = connection.transaction().map_err(fail)?;
                for (copied, at_ms, record) in rows {
                    if insert_and_note_arrival(
                        &batch,
                        &copied.id,
                        &copied.device,
                        at_ms,
                        &record.entry,
                        &copied.line,
                    )? {
                        added += 1;
                    }
                }
                batch.commit().map_err(fail)?;
            }
            for (year, id) in refused {
                book.year(folder, year)?
                    .execute("UPDATE forgotten SET held = 1 WHERE id = ?1", [&id])
                    .map_err(fail)?;
            }
            Ok(added)
        })
        .await
    }
}
