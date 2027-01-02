use std::ops::ControlFlow;
use std::path::Path;

use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::record::Record;
use dotori_core::record::RecordError;
use rusqlite::Connection;
use rusqlite::OpenFlags;
use rusqlite::OptionalExtension;
use rusqlite::params;

use super::fail;
use super::parse;
use super::years;

const LAST: &str = "g";
const AT_ONCE: i64 = 5_000;
const FAILED_WITHIN_MS: u64 = 10 * 60 * 1000;

/// A record that holds something said, with its number.
#[derive(Clone, Debug)]
pub struct Numbered {
    pub id: String,
    pub record: Record,
}

/// A run of records that say something, oldest first.
#[derive(Clone, Debug, Default)]
pub struct Stretch {
    pub records: Vec<Numbered>,
    /// The record to read on from, when there may be more past the end that was read toward.
    pub more: Option<String>,
}

/// The raw record, opened only to read, such as by a window while the daemon writes. It reads
/// what the owner, dotori and other people said, and passes over tool results, so its cost is not
/// that of the whole record.
#[derive(Debug)]
pub struct Past {
    years: Vec<Connection>,
}

impl Past {
    /// Opens every year of the record in `folder`. A folder that is not there yet holds nothing.
    pub fn open(folder: &Path) -> Result<Self, RecordError> {
        let years = years(folder)?
            .into_iter()
            .map(|year| {
                Connection::open_with_flags(
                    folder.join(format!("{year:04}.sqlite3")),
                    OpenFlags::SQLITE_OPEN_READ_ONLY,
                )
                .map_err(fail)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { years })
    }

    /// Hands `each` the number and the text of every record that says something, from the newest
    /// before `before`, or from the newest of all, until `each` breaks. It reads a few thousand at
    /// a time, so a long search never holds back the daemon's checkpoints.
    pub fn texts(
        &self,
        before: Option<&str>,
        mut each: impl FnMut(&str, &str) -> ControlFlow<()>,
    ) -> Result<(), RecordError> {
        let mut before = before.unwrap_or(LAST).to_owned();
        for year in self.years.iter().rev() {
            loop {
                let mut query = year
                    .prepare_cached(
                        "SELECT id, text FROM records \
                         WHERE id < ?1 AND text IS NOT NULL AND kind IN ('heard', 'acted') \
                         ORDER BY id DESC LIMIT ?2",
                    )
                    .map_err(fail)?;
                let mut rows = query.query(params![before, AT_ONCE]).map_err(fail)?;
                let mut read = 0;
                let mut last = String::new();
                while let Some(row) = rows.next().map_err(fail)? {
                    let id = row.get_ref(0).map_err(fail)?.as_str().map_err(fail)?;
                    let text = row.get_ref(1).map_err(fail)?.as_str().map_err(fail)?;
                    if each(id, text).is_break() {
                        return Ok(());
                    }
                    read += 1;
                    id.clone_into(&mut last);
                }
                if read < AT_ONCE {
                    break;
                }
                before = last;
            }
        }
        Ok(())
    }

    /// Hands `each` every message sent to dotori whose text holds `part`, in any case of ASCII
    /// letters, from the newest, until `each` breaks. `part` is given in lowercase.
    pub fn heard_holding(
        &self,
        part: &str,
        mut each: impl FnMut(&Message) -> ControlFlow<()>,
    ) -> Result<(), RecordError> {
        for year in self.years.iter().rev() {
            let mut query = year
                .prepare_cached(
                    "SELECT line FROM records \
                     WHERE kind = 'heard' AND role = 'owner' AND instr(lower(text), ?1) > 0 \
                     ORDER BY id DESC",
                )
                .map_err(fail)?;
            let mut rows = query.query([part]).map_err(fail)?;
            while let Some(row) = rows.next().map_err(fail)? {
                let line = row.get_ref(0).map_err(fail)?.as_str().map_err(fail)?;
                if let Ok(Record {
                    entry: Entry::Heard { message, .. },
                    ..
                }) = parse(line)
                    && each(&message).is_break()
                {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// The record `id`, if it is still kept and this dotori can read it.
    pub fn record(&self, id: &str) -> Result<Option<Numbered>, RecordError> {
        for year in self.years.iter().rev() {
            let line: Option<String> = year
                .prepare_cached("SELECT line FROM records WHERE id = ?1")
                .and_then(|mut query| query.query_row([id], |row| row.get(0)).optional())
                .map_err(fail)?;
            if let Some(line) = line {
                return Ok(parse(&line).ok().map(|record| Numbered {
                    id: id.to_owned(),
                    record,
                }));
            }
        }
        Ok(None)
    }

    /// The PC that wrote down the record `id`, as its records name it.
    pub fn device(&self, id: &str) -> Result<Option<String>, RecordError> {
        for year in self.years.iter().rev() {
            let device = year
                .prepare_cached("SELECT device FROM records WHERE id = ?1")
                .and_then(|mut query| query.query_row([id], |row| row.get(0)).optional())
                .map_err(fail)?;
            if device.is_some() {
                return Ok(device);
            }
        }
        Ok(None)
    }

    /// The last `count` records before `id` that say something, oldest first.
    pub fn before(&self, id: &str, count: usize) -> Result<Stretch, RecordError> {
        let mut found = Vec::new();
        for year in self.years.iter().rev() {
            found.extend(said(
                year,
                "SELECT id, line FROM records \
                 WHERE id < ?1 AND text IS NOT NULL AND kind IN ('heard', 'acted') \
                 ORDER BY id DESC LIMIT ?2",
                id,
                count - found.len(),
            )?);
            if found.len() == count {
                break;
            }
        }
        let more = last_of(&found, count);
        found.reverse();
        Ok(Stretch {
            records: read(found),
            more,
        })
    }

    /// The last `count` records in `topic` before `id` that say something, oldest first.
    pub fn before_in_topic(
        &self,
        id: &str,
        topic: Option<&str>,
        count: usize,
    ) -> Result<Stretch, RecordError> {
        let mut found = Vec::new();
        for year in self.years.iter().rev() {
            found.extend(said_in_topic(
                year,
                "SELECT id, line FROM records \
                 WHERE id < ?1 AND topic IS ?2 AND text IS NOT NULL AND kind IN ('heard', 'acted') \
                 ORDER BY id DESC LIMIT ?3",
                id,
                topic,
                count - found.len(),
            )?);
            if found.len() == count {
                break;
            }
        }
        let more = last_of(&found, count);
        found.reverse();
        Ok(Stretch {
            records: read(found),
            more,
        })
    }

    /// The first `count` records after `id` that say something, oldest first.
    pub fn after(&self, id: &str, count: usize) -> Result<Stretch, RecordError> {
        let mut found = Vec::new();
        for year in &self.years {
            found.extend(said(
                year,
                "SELECT id, line FROM records \
                 WHERE id > ?1 AND text IS NOT NULL AND kind IN ('heard', 'acted') \
                 ORDER BY id LIMIT ?2",
                id,
                count - found.len(),
            )?);
            if found.len() == count {
                break;
            }
        }
        Ok(Stretch {
            more: last_of(&found, count),
            records: read(found),
        })
    }

    /// The first `count` records in `topic` after `id` that say something, oldest first.
    pub fn after_in_topic(
        &self,
        id: &str,
        topic: Option<&str>,
        count: usize,
    ) -> Result<Stretch, RecordError> {
        let mut found = Vec::new();
        for year in &self.years {
            found.extend(said_in_topic(
                year,
                "SELECT id, line FROM records \
                 WHERE id > ?1 AND topic IS ?2 AND text IS NOT NULL AND kind IN ('heard', 'acted') \
                 ORDER BY id LIMIT ?3",
                id,
                topic,
                count - found.len(),
            )?);
            if found.len() == count {
                break;
            }
        }
        Ok(Stretch {
            more: last_of(&found, count),
            records: read(found),
        })
    }

    /// The last `count` records of `topic` (`None` for the default conversation) before `before`
    /// (or the newest of all) that say something or return a sub-session result, oldest first.
    pub fn topic_recent(
        &self,
        topic: Option<&str>,
        before: Option<&str>,
        count: usize,
    ) -> Result<Stretch, RecordError> {
        let before = before.unwrap_or(LAST);
        let mut found = Vec::new();
        for year in self.years.iter().rev() {
            let need = count - found.len();
            if need == 0 {
                break;
            }
            let rows: Vec<(String, String)> = year
                .prepare_cached(
                    "SELECT id, line FROM records \
                     WHERE id < ?1 AND topic IS ?2 AND text IS NOT NULL \
                     AND kind IN ('heard', 'acted', 'sub_task_returned') \
                     ORDER BY id DESC LIMIT ?3",
                )
                .and_then(|mut query| {
                    query
                        .query_map(
                            params![before, topic, i64::try_from(need).unwrap_or(i64::MAX)],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )?
                        .collect()
                })
                .map_err(fail)?;
            found.extend(rows);
            if found.len() == count {
                break;
            }
        }
        let more = last_of(&found, count);
        found.reverse();
        Ok(Stretch {
            records: read(found),
            more,
        })
    }

    /// Where `thread` was, as the last message heard in it up to the record `id` in `topic` says.
    pub fn address(
        &self,
        thread: ThreadRef,
        id: &str,
        topic: Option<&str>,
    ) -> Result<Option<Address>, RecordError> {
        for year in self.years.iter().rev() {
            let line: Option<String> = year
                .prepare_cached(
                    "SELECT line FROM records WHERE id <= ?1 AND kind = 'heard' \
                     AND topic IS ?3 AND json_extract(line, '$.entry.thread') = ?2 \
                     ORDER BY id DESC LIMIT 1",
                )
                .and_then(|mut query| {
                    query
                        .query_row(params![id, thread.get(), topic], |row| row.get(0))
                        .optional()
                })
                .map_err(fail)?;
            if let Some(Entry::Heard { message, .. }) = line
                .and_then(|line| parse(&line).ok())
                .map(|record| record.entry)
            {
                return Ok(Some(message.address));
            }
        }
        Ok(None)
    }

    /// Whether the file at `path` went with something the owner or dotori said from the PC whose
    /// records name it `device` and that the owner calls `name`. Two PCs can have one name, so a
    /// file told apart by it alone must also still have the size and the time it was sent with,
    /// which `now` gives as it is on this PC.
    pub fn sent_from(
        &self,
        device: &str,
        name: &str,
        path: &str,
        now: (u64, u64),
    ) -> Result<bool, RecordError> {
        let written = serde_json::to_string(path).map_err(fail)?;
        for year in self.years.iter().rev() {
            let mut query = year
                .prepare_cached(
                    "SELECT line, device FROM records \
                     WHERE kind IN ('heard', 'acted') AND instr(line, ?1) > 0",
                )
                .map_err(fail)?;
            let mut rows = query.query([&written]).map_err(fail)?;
            while let Some(row) = rows.next().map_err(fail)? {
                let line = row.get_ref(0).map_err(fail)?.as_str().map_err(fail)?;
                let here = row.get_ref(1).map_err(fail)?.as_str().map_err(fail)? == device;
                let Ok(record) = parse(line) else {
                    continue;
                };
                let sent = sent_files(&record.entry)
                    .into_iter()
                    .flat_map(Content::attachments)
                    .any(|file| {
                        file.path == path
                            && file.pc.as_deref().map_or(here, |pc| {
                                pc == name && (file.size, file.modified_ms) == now
                            })
                    });
                if sent {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// What dotori said in `said` that never reached its channel, as the thread, the words
    /// and why.
    pub fn undelivered(
        &self,
        said: &Numbered,
    ) -> Result<Vec<(ThreadRef, String, String)>, RecordError> {
        let until = said
            .record
            .at
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |at| u64::try_from(at.as_millis()).unwrap_or(0))
            + FAILED_WITHIN_MS;
        let until = format!("{:08x}-{:04x}", until >> 16, until & 0xffff);
        let mut found = Vec::new();
        for year in &self.years {
            let lines: Vec<String> = year
                .prepare_cached(
                    "SELECT line FROM records \
                     WHERE id > ?1 AND id < ?2 AND kind = 'delivery_failed' AND topic IS ?3",
                )
                .and_then(|mut query| {
                    query
                        .query_map(
                            params![&said.id, &until, said.record.topic.as_deref()],
                            |row| row.get(0),
                        )?
                        .collect()
                })
                .map_err(fail)?;
            for line in lines {
                if let Ok(Record {
                    entry:
                        Entry::DeliveryFailed {
                            thread,
                            text,
                            detail,
                        },
                    ..
                }) = parse(&line)
                {
                    found.push((thread, text, detail));
                }
            }
        }
        Ok(found)
    }
}

fn sent_files(entry: &Entry) -> Vec<&Content> {
    match entry {
        Entry::Heard { message, .. } => vec![&message.content],
        Entry::Acted { actions, .. } => actions
            .iter()
            .filter_map(|action| match action {
                Action::Say { content, .. } => Some(content),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn said(
    year: &Connection,
    query: &str,
    id: &str,
    count: usize,
) -> Result<Vec<(String, String)>, RecordError> {
    year.prepare_cached(query)
        .and_then(|mut query| {
            query
                .query_map(
                    params![id, i64::try_from(count).unwrap_or(i64::MAX)],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?
                .collect()
        })
        .map_err(fail)
}

fn said_in_topic(
    year: &Connection,
    query: &str,
    id: &str,
    topic: Option<&str>,
    count: usize,
) -> Result<Vec<(String, String)>, RecordError> {
    year.prepare_cached(query)
        .and_then(|mut query| {
            query
                .query_map(
                    params![id, topic, i64::try_from(count).unwrap_or(i64::MAX)],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?
                .collect()
        })
        .map_err(fail)
}

fn last_of(found: &[(String, String)], count: usize) -> Option<String> {
    found
        .last()
        .filter(|_| found.len() == count)
        .map(|(id, _)| id.clone())
}

fn read(lines: Vec<(String, String)>) -> Vec<Numbered> {
    lines
        .into_iter()
        .filter_map(|(id, line)| {
            Some(Numbered {
                id,
                record: parse(&line).ok()?,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "past.test.rs"]
mod tests;
