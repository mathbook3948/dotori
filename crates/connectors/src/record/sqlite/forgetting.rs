//! Forgetting records the owner asked to forget, here and from the other PCs, and describing
//! them first so the owner can recognize them.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use dotori_core::conversation::Entry;
use dotori_core::conversation::MessageRef;
use dotori_core::record::RecordError;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use super::Book;
use super::SqliteStore;
use super::cards::lines_about;
use super::fail;
use super::held;
use super::parse;
use super::year_of;
use super::years;

const SETTLE_TRIES: usize = 20;
const SETTLE_WAIT: std::time::Duration = std::time::Duration::from_millis(100);

/// A record the owner asked to forget, by its number and the PC that made it. Only these numbers
/// stay, so a copy that arrives later is refused and the other PCs can forget it too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forgotten {
    pub id: String,
    pub device: String,
}

/// What `forget` removed. `entries` are the ones that could be read back, for whoever still
/// holds them in memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forgot {
    pub list: Vec<Forgotten>,
    pub entries: Vec<Entry>,
}

/// What `forget_told` found: the summaries it forgot, and the messages that got one of the facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub list: Vec<Forgotten>,
    pub messages: Vec<MessageRef>,
}

/// What `take_forgotten` did. `taken` says how many records were new here, and `summaries` are
/// the summaries it forgot on its own, for the other PCs to forget too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    pub taken: usize,
    pub summaries: Vec<Forgotten>,
}

/// A record as the owner would recognize it, to show before it is forgotten.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Described {
    pub id: String,
    pub at_ms: i64,
    pub kind: String,
    pub sender: Option<String>,
    pub text: Option<String>,
}

fn tombstoned(book: &mut Book, folder: &Path, id: &str) -> Result<Option<i64>, RecordError> {
    for year in years(folder)? {
        let here: bool = book
            .year(folder, year)?
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM forgotten WHERE id = ?1)",
                [id],
                |row| row.get(0),
            )
            .map_err(fail)?;
        if here {
            return Ok(Some(year));
        }
    }
    Ok(None)
}

fn carrying(
    book: &mut Book,
    folder: &Path,
    ids: &[String],
) -> Result<Vec<(i64, String, String)>, RecordError> {
    let mut heard = Vec::new();
    for year in years(folder)? {
        let connection = book.year(folder, year)?;
        for id in ids {
            let message: Option<(String, String)> = connection
                .query_row(
                    "SELECT line ->> '$.entry.message.channel', line ->> '$.entry.message.id' \
                     FROM records WHERE id = ?1 AND kind = 'heard'",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(fail)?;
            heard.extend(message.map(|message| (id, message)));
        }
    }
    let mut found = Vec::new();
    for year in years(folder)? {
        let connection = book.year(folder, year)?;
        for id in ids {
            let message = heard.iter().find(|(known, _)| *known == id);
            let (channel, message) = message
                .map(|(_, (channel, message))| (channel, message))
                .unzip();
            let mut query = connection
                .prepare(
                    "SELECT id, device FROM records WHERE id != ?1 \
                     AND ((kind IN ('tool_returned', 'sub_task_returned') AND instr(line, ?1) > 0) \
                     OR (kind = 'heard' AND channel = 'topic' AND EXISTS (SELECT 1 \
                     FROM json_each(line, '$.entry.message.owner_said') AS said \
                     WHERE said.value ->> '$.channel' = ?2 AND said.value ->> '$.message' = ?3)))",
                )
                .map_err(fail)?;
            let rows = query
                .query_map(params![id, channel, message], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(fail)?;
            for row in rows {
                let (carrier, device) = row.map_err(fail)?;
                if !ids.contains(&carrier) && !found.iter().any(|(_, known, _)| *known == carrier) {
                    found.push((year, carrier, device));
                }
            }
        }
    }
    Ok(found)
}

fn summaries_after(
    book: &mut Book,
    folder: &Path,
    id: &str,
    topic: Option<Option<&str>>,
) -> Result<Vec<(i64, String, String)>, RecordError> {
    let mut found = Vec::new();
    for later in years(folder)? {
        let connection = book.year(folder, later)?;
        let rows: Vec<(String, String)> = match topic {
            Some(topic) => {
                let mut query = connection
                    .prepare(
                        "SELECT id, device FROM records \
                         WHERE kind = 'summarized' AND id > ?1 AND topic IS ?2",
                    )
                    .map_err(fail)?;
                query
                    .query_map(params![id, topic], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(fail)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(fail)?
            }
            None => {
                let mut query = connection
                    .prepare("SELECT id, device FROM records WHERE kind = 'summarized' AND id > ?1")
                    .map_err(fail)?;
                query
                    .query_map([id], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(fail)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(fail)?
            }
        };
        for (summary, device) in rows {
            found.push((later, summary, device));
        }
    }
    Ok(found)
}

fn forget_in(
    connection: &mut Connection,
    forgotten: &Forgotten,
    held: bool,
) -> Result<bool, RecordError> {
    let batch = connection.transaction().map_err(fail)?;
    let new = batch
        .execute(
            "INSERT OR IGNORE INTO forgotten (id, device, held) VALUES (?1, ?2, ?3)",
            params![forgotten.id, forgotten.device, held],
        )
        .map_err(fail)?;
    if held {
        batch
            .execute(
                "UPDATE forgotten SET held = 1 WHERE id = ?1",
                [&forgotten.id],
            )
            .map_err(fail)?;
    }
    batch
        .execute("DELETE FROM records WHERE id = ?1", [&forgotten.id])
        .map_err(fail)?;
    batch
        .execute("DELETE FROM arrived WHERE id = ?1", [&forgotten.id])
        .map_err(fail)?;
    batch.commit().map_err(fail)?;
    Ok(new > 0)
}

fn settle(book: &mut Book, folder: &Path) -> Result<(), RecordError> {
    for year in years(folder)? {
        let connection = book.year(folder, year)?;
        let mut settled = false;
        for _ in 0..SETTLE_TRIES {
            let busy: i64 = connection
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))
                .map_err(fail)?;
            if busy == 0 {
                settled = true;
                break;
            }
            std::thread::sleep(SETTLE_WAIT);
        }
        if !settled {
            eprintln!(
                "dotori: the {year} record is busy, so what was forgotten leaves its log only later"
            );
        }
    }
    Ok(())
}

impl SqliteStore {
    /// Forgets the records numbered `ids` at the owner's request, together with `carriers`, the
    /// records the owner was shown that carry their numbers, such as the search result that found
    /// them. Each is removed from the raw record and its number kept as forgotten. Fails,
    /// forgetting nothing, if any of `ids` is not here; a carrier already gone is passed over.
    /// Every summary made after the earliest of them goes too, since it may hold what they said,
    /// and so does every step of a card that asked about them and the line of what memory each got.
    pub async fn forget(
        &self,
        ids: Vec<String>,
        carriers: Vec<String>,
    ) -> Result<Forgot, RecordError> {
        self.with(move |book, folder, _| {
            let mut found = Vec::new();
            for id in &ids {
                let (year, device) =
                    held(book, folder, id)?.ok_or_else(|| fail(format!("no record {id}")))?;
                found.push((
                    year,
                    Forgotten {
                        id: id.clone(),
                        device,
                    },
                ));
            }
            for id in carriers {
                if found.iter().any(|(_, known)| known.id == id) {
                    continue;
                }
                if let Some((year, device)) = held(book, folder, &id)? {
                    found.push((year, Forgotten { id, device }));
                }
            }
            let mut earliest_by_topic: std::collections::BTreeMap<Option<String>, String> =
                std::collections::BTreeMap::new();
            for (year, forgotten) in &found {
                let topic: Option<String> = book
                    .year(folder, *year)?
                    .query_row(
                        "SELECT topic FROM records WHERE id = ?1",
                        [&forgotten.id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(fail)?
                    .flatten();
                earliest_by_topic
                    .entry(topic)
                    .and_modify(|known| {
                        if forgotten.id < *known {
                            *known = forgotten.id.clone();
                        }
                    })
                    .or_insert_with(|| forgotten.id.clone());
            }
            for (topic, id) in earliest_by_topic {
                for (year, summary, device) in
                    summaries_after(book, folder, &id, Some(topic.as_deref()))?
                {
                    if !found.iter().any(|(_, known)| known.id == summary) {
                        found.push((
                            year,
                            Forgotten {
                                id: summary,
                                device,
                            },
                        ));
                    }
                }
            }
            let mut entries = Vec::new();
            for (year, forgotten) in &found {
                let connection = book.year(folder, *year)?;
                let line: String = connection
                    .query_row(
                        "SELECT line FROM records WHERE id = ?1",
                        [&forgotten.id],
                        |row| row.get(0),
                    )
                    .map_err(fail)?;
                if let Ok(record) = parse(&line) {
                    entries.push(record.entry);
                }
                forget_in(connection, forgotten, true)?;
            }
            let gone: Vec<String> = found.iter().map(|(_, known)| known.id.clone()).collect();
            for (year, id, device) in lines_about(book, folder, &entries, &gone)? {
                if gone.contains(&id) {
                    continue;
                }
                let step = Forgotten { id, device };
                forget_in(book.year(folder, year)?, &step, true)?;
                found.push((year, step));
            }
            settle(book, folder)?;
            Ok(Forgot {
                list: found.into_iter().map(|(_, forgotten)| forgotten).collect(),
                entries,
            })
        })
        .await
    }

    /// Forgets the summaries that may tell one of the erased memory `facts`: the ones made after
    /// the first message of their topic that got it. The messages themselves stay.
    pub async fn forget_told(&self, facts: Vec<String>) -> Result<Told, RecordError> {
        self.with(move |book, folder, _| {
            let mut messages = Vec::new();
            let mut earliest = BTreeMap::<Option<String>, String>::new();
            for year in years(folder)? {
                let rows: Vec<(String, String)> = book
                    .year(folder, year)?
                    .prepare("SELECT id, line FROM records WHERE kind = 'recalled'")
                    .and_then(|mut query| {
                        query
                            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                            .collect()
                    })
                    .map_err(fail)?;
                for (id, line) in rows {
                    if !facts.iter().any(|fact| line.contains(fact.as_str())) {
                        continue;
                    }
                    let Ok(record) = parse(&line) else {
                        continue;
                    };
                    let Entry::Recalled {
                        message,
                        facts: got,
                    } = record.entry
                    else {
                        continue;
                    };
                    if !got.iter().any(|got| facts.contains(got)) {
                        continue;
                    }
                    messages.push(message);
                    earliest
                        .entry(record.topic)
                        .and_modify(|known| {
                            if id < *known {
                                known.clone_from(&id);
                            }
                        })
                        .or_insert(id);
                }
            }
            let mut list = Vec::new();
            for (topic, id) in earliest {
                for (year, id, device) in
                    summaries_after(book, folder, &id, Some(topic.as_deref()))?
                {
                    let summary = Forgotten { id, device };
                    forget_in(book.year(folder, year)?, &summary, true)?;
                    list.push(summary);
                }
            }
            if !list.is_empty() {
                settle(book, folder)?;
            }
            Ok(Told { list, messages })
        })
        .await
    }

    /// Takes in what another PC forgot. A record here is removed, unless the PC named as its maker
    /// is not the one that made it; one not here yet is refused when it arrives. A summary here
    /// made after the earliest newly forgotten record goes too, since the PC that sent the list
    /// may not have had it yet.
    pub async fn take_forgotten(&self, list: Vec<Forgotten>) -> Result<Taken, RecordError> {
        self.with(move |book, folder, _| {
            let mut taken = 0;
            let mut ids = Vec::new();
            let mut earliest_any: Option<String> = None;
            let mut earliest_by_topic: std::collections::BTreeMap<Option<String>, String> =
                std::collections::BTreeMap::new();
            for forgotten in &list {
                let Ok(number) = Uuid::parse_str(&forgotten.id) else {
                    continue;
                };
                if number.hyphenated().to_string() != forgotten.id {
                    continue;
                }
                let (year, here) = match held(book, folder, &forgotten.id)? {
                    Some((_, device)) if device != forgotten.device => continue,
                    Some((year, _)) => (year, true),
                    None => {
                        if tombstoned(book, folder, &forgotten.id)?.is_some() {
                            continue;
                        }
                        let Some((seconds, _)) =
                            number.get_timestamp().map(|stamp| stamp.to_unix())
                        else {
                            continue;
                        };
                        (
                            year_of(UNIX_EPOCH + std::time::Duration::from_secs(seconds)),
                            false,
                        )
                    }
                };
                let topic = if here {
                    Some(
                        book.year(folder, year)?
                            .query_row(
                                "SELECT topic FROM records WHERE id = ?1",
                                [&forgotten.id],
                                |row| row.get::<_, Option<String>>(0),
                            )
                            .optional()
                            .map_err(fail)?
                            .flatten(),
                    )
                } else {
                    None
                };
                let new = forget_in(book.year(folder, year)?, forgotten, here)?;
                if new || here {
                    taken += 1;
                }
                if new {
                    match topic {
                        Some(topic) => {
                            earliest_by_topic
                                .entry(topic)
                                .and_modify(|known| {
                                    if forgotten.id < *known {
                                        *known = forgotten.id.clone();
                                    }
                                })
                                .or_insert_with(|| forgotten.id.clone());
                        }
                        None => {
                            if earliest_any
                                .as_ref()
                                .is_none_or(|known| forgotten.id < *known)
                            {
                                earliest_any = Some(forgotten.id.clone());
                            }
                        }
                    }
                }
                ids.push(forgotten.id.clone());
            }
            for (year, id, device) in carrying(book, folder, &ids)? {
                if forget_in(book.year(folder, year)?, &Forgotten { id, device }, true)? {
                    taken += 1;
                }
            }
            let mut summaries = Vec::new();
            let mut candidates = Vec::new();
            if let Some(id) = earliest_any {
                candidates.extend(summaries_after(book, folder, &id, None)?);
            } else {
                for (topic, id) in earliest_by_topic {
                    candidates.extend(summaries_after(book, folder, &id, Some(topic.as_deref()))?);
                }
            }
            for (year, id, device) in candidates {
                if ids.contains(&id) {
                    continue;
                }
                let summary = Forgotten { id, device };
                if forget_in(book.year(folder, year)?, &summary, true)? {
                    taken += 1;
                    summaries.push(summary);
                }
            }
            if taken > 0 {
                settle(book, folder)?;
            }
            Ok(Taken { taken, summaries })
        })
        .await
    }

    /// What the records that carry one of `ids` hold, such as the search result that found them.
    /// These go when `ids` are forgotten.
    pub async fn carrying(&self, ids: Vec<String>) -> Result<Vec<Described>, RecordError> {
        self.with(move |book, folder, _| {
            let mut found = Vec::new();
            for (year, id, _) in carrying(book, folder, &ids)? {
                found.push(
                    book.year(folder, year)?
                        .query_row(
                            "SELECT at_ms, kind, sender_name, text FROM records WHERE id = ?1",
                            [&id],
                            |row| {
                                Ok(Described {
                                    id: id.clone(),
                                    at_ms: row.get(0)?,
                                    kind: row.get(1)?,
                                    sender: row.get(2)?,
                                    text: row.get(3)?,
                                })
                            },
                        )
                        .map_err(fail)?,
                );
            }
            Ok(found)
        })
        .await
    }

    /// What each record numbered `ids` holds, as the owner would recognize it: when it was made,
    /// who spoke and what was said, in the order asked. Fails on a number not here.
    pub async fn described(&self, ids: Vec<String>) -> Result<Vec<Described>, RecordError> {
        self.with(move |book, folder, _| {
            let mut found = Vec::with_capacity(ids.len());
            'ids: for id in &ids {
                for year in years(folder)? {
                    let row = book
                        .year(folder, year)?
                        .query_row(
                            "SELECT at_ms, kind, sender_name, text FROM records WHERE id = ?1",
                            [id],
                            |row| {
                                Ok(Described {
                                    id: id.clone(),
                                    at_ms: row.get(0)?,
                                    kind: row.get(1)?,
                                    sender: row.get(2)?,
                                    text: row.get(3)?,
                                })
                            },
                        )
                        .optional()
                        .map_err(fail)?;
                    if let Some(row) = row {
                        found.push(row);
                        continue 'ids;
                    }
                }
                return Err(fail(format!("no record {id}")));
            }
            Ok(found)
        })
        .await
    }

    /// Every record forgotten here.
    pub async fn forgotten(&self) -> Result<Vec<Forgotten>, RecordError> {
        self.with(|book, folder, _| {
            let mut all = Vec::new();
            for year in years(folder)? {
                let connection = book.year(folder, year)?;
                let mut query = connection
                    .prepare("SELECT id, device FROM forgotten ORDER BY n")
                    .map_err(fail)?;
                let rows = query
                    .query_map([], |row| {
                        Ok(Forgotten {
                            id: row.get(0)?,
                            device: row.get(1)?,
                        })
                    })
                    .map_err(fail)?;
                for row in rows {
                    all.push(row.map_err(fail)?);
                }
            }
            Ok(all)
        })
        .await
    }
}
