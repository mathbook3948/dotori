use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_core::record::RecordError;
use rusqlite::params;

use crate::channel::earlier::Earlier;
use crate::channel::earlier::at_ms;
use crate::channel::earlier::heard_since;

use super::SqliteStore;
use super::fail;
use super::years;

const PLACES: usize = 20;

impl SqliteStore {
    /// What was heard on `channel` before `now`, on any PC whose records are here. Whether
    /// another PC heard more is not in the record.
    pub async fn earlier(&self, channel: &str, now: SystemTime) -> Result<Earlier, RecordError> {
        let channel = channel.to_owned();
        let since = heard_since(now)
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or_default()
            });
        let since = format!("{:08x}-{:04x}", since >> 16, since & 0xffff);
        self.with(move |book, folder, _| {
            let mut earlier = Earlier::default();
            let mut erased: Option<String> = None;
            for year in years(folder)?.into_iter().rev() {
                let year = book.year(folder, year)?;
                let newest: Option<String> = year
                    .query_row("SELECT max(id) FROM forgotten", [], |row| row.get(0))
                    .map_err(fail)?;
                erased = erased.max(newest);
                let heard: Vec<String> = year
                    .prepare_cached(
                        "SELECT json_extract(line, '$.entry.message.id') FROM records \
                         WHERE id > ?1 AND kind = 'heard' AND channel = ?2",
                    )
                    .and_then(|mut query| {
                        query
                            .query_map(params![&since, &channel], |row| row.get(0))?
                            .collect()
                    })
                    .map_err(fail)?;
                earlier.heard.extend(heard);
                if earlier.places.len() >= PLACES {
                    continue;
                }
                let places: Vec<(String, String)> = year
                    .prepare_cached(
                        "SELECT place, json_extract(line, '$.entry.message.id'), max(id) \
                         FROM records WHERE kind = 'heard' AND channel = ?1 AND place IS NOT NULL \
                         GROUP BY place ORDER BY max(id) DESC",
                    )
                    .and_then(|mut query| {
                        query
                            .query_map([&channel], |row| Ok((row.get(0)?, row.get(1)?)))?
                            .take(PLACES)
                            .collect()
                    })
                    .map_err(fail)?;
                for (place, id) in places {
                    if earlier.places.len() < PLACES
                        && !earlier.places.iter().any(|(known, _)| *known == place)
                    {
                        earlier.places.push((place, id));
                    }
                }
            }
            earlier.erased = erased.as_deref().and_then(made_at);
            Ok(earlier)
        })
        .await
    }
}

fn made_at(id: &str) -> Option<SystemTime> {
    let digits: String = id.chars().filter(|c| *c != '-').take(12).collect();
    Some(at_ms(i64::from_str_radix(&digits, 16).ok()?))
}
