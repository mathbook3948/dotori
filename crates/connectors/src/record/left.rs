//! A turn the main session left unfinished, as it goes to the PC that runs the main session next.

use std::time::SystemTime;

use dotori_core::carried::every_file_mut;
use dotori_core::conversation::Entry;
use dotori_core::id::ChannelId;
use dotori_core::message::Address;
use dotori_core::message::Place;
use dotori_core::record::Record;
use dotori_core::runtime::Left;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

use crate::record::form::Line;

#[derive(Serialize, Deserialize)]
struct LeftForm {
    threads: Vec<ThreadForm>,
    lines: Vec<Line>,
}

#[derive(Serialize, Deserialize)]
struct ThreadForm {
    channel: String,
    place: String,
}

/// Names `pc` as where the files of `entry` are that name none.
pub fn on_pc(entry: &mut Entry, pc: &str) {
    for file in every_file_mut(entry) {
        file.pc.get_or_insert_with(|| pc.to_owned());
    }
}

/// `left` as JSON. `pc` is what the owner calls this PC, where the files of its messages are.
pub fn to_value(left: &Left, pc: &str) -> Value {
    let now = SystemTime::now();
    let lines = left
        .entries
        .iter()
        .map(|entry| {
            let at = match entry {
                Entry::Heard { message, .. } => message.at.unwrap_or(now),
                _ => now,
            };
            let mut entry = entry.clone();
            on_pc(&mut entry, pc);
            Line::of(&Record {
                at,
                topic: left.topic.clone(),
                entry,
            })
        })
        .collect();
    let threads = left
        .threads
        .iter()
        .map(|thread| ThreadForm {
            channel: thread.channel.as_str().to_owned(),
            place: thread.place.as_str().to_owned(),
        })
        .collect();
    serde_json::to_value(LeftForm { threads, lines }).unwrap_or_default()
}

/// The turn `value` holds, or why it does not read.
pub fn from_value(value: Value) -> Result<Left, String> {
    let form: LeftForm = serde_json::from_value(value).map_err(|error| error.to_string())?;
    let threads = form
        .threads
        .into_iter()
        .map(|thread| {
            Ok(Address {
                channel: ChannelId::parse(&thread.channel).map_err(|error| error.to_string())?,
                place: Place::new(thread.place),
            })
        })
        .collect::<Result<_, String>>()?;
    let records = form
        .lines
        .into_iter()
        .map(Line::into_record)
        .collect::<Result<Vec<Record>, String>>()?;
    Ok(Left {
        topic: records.first().and_then(|record| record.topic.clone()),
        threads,
        entries: records.into_iter().map(|record| record.entry).collect(),
    })
}

#[cfg(test)]
#[path = "left.test.rs"]
mod tests;
