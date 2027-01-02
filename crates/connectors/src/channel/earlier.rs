//! What the owner said on a chat service while dotori was away. A service that keeps its messages
//! is asked for the ones sent since the last one heard, only in rooms where the owner was heard
//! before, and each message the record does not have is heard once.

use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt;
use std::sync::Mutex;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_core::BoxFuture;
use dotori_core::id::ChannelId;
use tokio::time;

use crate::backoff::Backoff;
use crate::channel::link::Pace;

const REACHES_BACK: Duration = Duration::from_secs(3 * 24 * 60 * 60);
const SETTLES_IN: Duration = Duration::from_secs(5 * 60);
const TOLD_LATE: Duration = Duration::from_secs(60);
const TRIES: usize = 5;

/// What the record holds of a channel, which every PC of the owner shares.
#[derive(Clone, Debug, Default)]
pub struct Earlier {
    /// The places heard from last, newest first, each with the id of its newest message.
    pub places: Vec<(String, String)>,
    /// The ids of the messages heard lately.
    pub heard: HashSet<String>,
    /// When the newest message the owner had erased came in. Nothing from before it is asked
    /// for, since it cannot be told from what was erased.
    pub erased: Option<SystemTime>,
    /// The time in which another PC may have heard messages without this PC knowing.
    pub apart: Option<Apart>,
}

/// A time in which another PC may have run the main session unheard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Apart {
    /// Since when, or `None` when that is not known.
    pub from: Option<SystemTime>,
    /// Until when, or `None` while it still may.
    pub to: Option<SystemTime>,
}

/// Tells a channel what was heard on it, on any PC.
pub trait HeardBefore: fmt::Debug + Send + Sync {
    fn earlier<'a>(&'a self, channel: &'a ChannelId) -> BoxFuture<'a, Result<Earlier, String>>;
}

/// A record in which no channel was ever heard, so nothing is asked for.
#[derive(Debug)]
pub struct Nothing;

impl HeardBefore for Nothing {
    fn earlier<'a>(&'a self, _channel: &'a ChannelId) -> BoxFuture<'a, Result<Earlier, String>> {
        Box::pin(async { Ok(Earlier::default()) })
    }
}

/// How far back the ids in [`Earlier::heard`] have to go.
pub fn heard_since(now: SystemTime) -> SystemTime {
    now.checked_sub(REACHES_BACK * 2).unwrap_or(UNIX_EPOCH)
}

/// When a message sent at `at` was said, if it is heard late enough for that to matter.
pub(crate) fn said_late(at: SystemTime) -> Option<SystemTime> {
    SystemTime::now()
        .duration_since(at)
        .is_ok_and(|late| late > TOLD_LATE)
        .then_some(at)
}

/// The time `ms` milliseconds after 1970.
pub(crate) fn at_ms(ms: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(u64::try_from(ms).unwrap_or_default())
}

/// A message of the owner's that a room still has.
pub(crate) struct Found<A> {
    pub(crate) id: String,
    pub(crate) at: SystemTime,
    /// Whether the assistant spoke in the same place after it.
    pub(crate) answered: bool,
    pub(crate) message: A,
}

/// A chat service that can be asked for what was said before.
pub(crate) trait Keeps: Sync {
    type Message: Send;

    /// The rooms to read for what was said in `place`.
    fn rooms(&self, place: &str) -> Vec<String>;

    /// When the message `id` was sent.
    fn sent_at(&self, id: &str) -> Option<SystemTime>;

    /// What the owner said to the assistant in `room` after `since`. A room that will never be
    /// read, such as one the bot left, has nothing.
    fn read<'a>(
        &'a self,
        room: &'a str,
        since: SystemTime,
    ) -> BoxFuture<'a, Result<Vec<Found<Self::Message>>, String>>;

    fn hear<'a>(&'a self, message: Self::Message, at: SystemTime) -> BoxFuture<'a, ()>;
}

/// From when each room is to be read, kept until everything since then was heard. Messages heard
/// live meanwhile would otherwise hide the ones before them.
#[derive(Debug, Default)]
pub(crate) struct Marks(Mutex<HashMap<String, SystemTime>>);

impl Marks {
    fn of(&self, earlier: &Earlier, service: &impl Keeps) -> Vec<(String, SystemTime)> {
        let mut rooms: Vec<(String, SystemTime)> = Vec::new();
        for (place, id) in &earlier.places {
            let Some(at) = service.sent_at(id) else {
                continue;
            };
            for room in service.rooms(place) {
                match rooms.iter_mut().find(|(known, _)| *known == room) {
                    Some((_, last)) => *last = at.max(*last),
                    None => rooms.push((room, at)),
                }
            }
        }
        let floor = SystemTime::now()
            .checked_sub(REACHES_BACK)
            .unwrap_or(UNIX_EPOCH)
            .max(earlier.erased.unwrap_or(UNIX_EPOCH));
        let mut marks = self.0.lock().expect("unpoisoned");
        for (room, last) in &mut rooms {
            let mark = *marks.entry(room.clone()).or_insert(*last);
            *last = mark.max(floor);
        }
        rooms
    }

    fn done(&self) {
        self.0.lock().expect("unpoisoned").clear();
    }
}

enum Turn {
    Hear,
    Pass,
    Wait,
}

fn turn<A>(earlier: &Earlier, found: &Found<A>) -> Turn {
    if earlier.heard.contains(&found.id) {
        return Turn::Pass;
    }
    let apart = earlier.apart.is_some_and(|apart| {
        apart.from.is_none_or(|from| from < found.at + TOLD_LATE)
            && apart.to.is_none_or(|to| found.at < to)
    });
    if !apart {
        return Turn::Hear;
    }
    if found.answered {
        return Turn::Pass;
    }
    match SystemTime::now().duration_since(found.at) {
        Ok(age) if age >= SETTLES_IN => Turn::Hear,
        _ => Turn::Wait,
    }
}

/// Hears what the owner said on `channel` while dotori was away, in the order it was said. What
/// another PC may be answering waits until that PC had its time, and is passed over once an
/// answer stands below it.
pub(crate) async fn catch_up(
    record: &dyn HeardBefore,
    channel: &ChannelId,
    marks: &Marks,
    pace: Pace,
    service: &impl Keeps,
) {
    let mut lost = Backoff::new(pace.first, pace.most);
    let mut failures = 0;
    let mut handed: HashSet<String> = HashSet::new();
    loop {
        let (found, problem) = read_all(record, channel, marks, service).await;
        let mut waits = false;
        for (turn, found) in found {
            match turn {
                Turn::Hear if handed.insert(found.id) => {
                    service.hear(found.message, found.at).await;
                }
                Turn::Hear | Turn::Pass => {}
                Turn::Wait => waits = true,
            }
        }
        if let Some(problem) = problem {
            failures += 1;
            if failures >= TRIES {
                eprintln!(
                    "dotori: {}: what came while dotori was away was not read: {problem}",
                    channel.as_str()
                );
                return;
            }
            lost.wait(None).await;
        } else if waits {
            time::sleep(pace.look).await;
        } else {
            marks.done();
            return;
        }
    }
}

async fn read_all<S: Keeps>(
    record: &dyn HeardBefore,
    channel: &ChannelId,
    marks: &Marks,
    service: &S,
) -> (Vec<(Turn, Found<S::Message>)>, Option<String>) {
    let rooms = match record.earlier(channel).await {
        Ok(earlier) => marks.of(&earlier, service),
        Err(problem) => return (Vec::new(), Some(problem)),
    };
    if rooms.is_empty() {
        return (Vec::new(), None);
    }
    let mut problem = None;
    let mut all = Vec::new();
    for (room, since) in rooms {
        match service.read(&room, since).await {
            Ok(found) => all.extend(found.into_iter().filter(|found| found.at > since)),
            Err(error) => problem = Some(error),
        }
    }
    all.sort_by_key(|found| found.at);
    let earlier = match record.earlier(channel).await {
        Ok(earlier) => earlier,
        Err(problem) => return (Vec::new(), Some(problem)),
    };
    let found = all
        .into_iter()
        .map(|found| (turn(&earlier, &found), found))
        .collect();
    (found, problem)
}

/// A record that holds the same each time it is asked.
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct Told(pub(crate) Earlier);

#[cfg(test)]
impl HeardBefore for Told {
    fn earlier<'a>(&'a self, _channel: &'a ChannelId) -> BoxFuture<'a, Result<Earlier, String>> {
        Box::pin(async { Ok(self.0.clone()) })
    }
}

#[cfg(test)]
pub(crate) fn ago(minutes: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(minutes * 60)
}
