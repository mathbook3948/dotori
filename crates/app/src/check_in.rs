//! Every four hours dotori looks by itself whether something needs bringing up. The owner asked
//! for nothing then, so a look waits until the day has begun and every conversation has been quiet
//! for a while, runs once for all the times that went by, and the PC that runs the main session
//! makes it. [`dotori_core`] leaves nothing behind when nothing comes of it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicI64;
use std::sync::atomic::Ordering;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use dotori_connectors::channel::DECISION;
use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::conversation::Entry;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::lock::locked;
use dotori_core::message::Audience;
use dotori_core::message::CHECK_IN;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::record::Marked;
use dotori_core::record::Record;
use dotori_core::record::RecordError;
use dotori_core::record::RecordStore;

use crate::greeting::GREETING;
use crate::history::millis;
use crate::routines::Elsewhere;
use crate::routines::LAST_CALL_MS;
use crate::routines::LATE_MS;
use crate::routines::LOOK_EVERY;
use crate::routines::Routines;
use crate::topics::Topics;

const EVERY_MS: i64 = 4 * 60 * 60 * 1000;
const QUIET_MS: i64 = 30 * 60 * 1000;
const DAY_BEGINS: i8 = 8;
const DAY_ENDS: i8 = 22;

const NOTICE: &str = "\
This is an automatic check that runs every 4 hours. It comes from your own timer, not from the owner: they asked for nothing and are not waiting for a reply.

See whether anything needs looking after for the owner now. You last checked at {last}, so look first at what is new since then:
- something they asked for that is still open, or work you handed off that failed or stopped halfway
- something you said you would do, here or in another channel, and then neither started nor handed off
- a plan, deadline or appointment for today or tomorrow, or two that clash
Only the latest part of the conversation may stand above. Use search_memory for what came before.{channels} Read a connected service, such as a calendar or mail, only when something you found gives you a reason to.

If there is something, tell the owner on this thread with `say`, in one or two short sentences that say what it is and why it matters now. If it is work you can do for them, hand it off with `delegate` and tell them what came of it once it is back.
- Bring up only what they would be glad to hear now. When in doubt, leave it.
- Never repeat, in other words either, what you or a routine already told them, or what they already know or answered. A card that still waits is already in front of them.
- Do nothing that cannot be undone or that reaches someone else, such as sending, paying, booking or deleting. Ask the owner in words first, and do it only once they say yes.
- Send nothing while you look, and do not mention this check.

If there is nothing, as there usually is not, do nothing: call `end_turn` without a word.";

/// When the owner and dotori last talked, in any channel and on any PC. What a routine or a
/// check-in says by itself is not talk until the owner answers it.
#[derive(Debug, Default)]
pub(crate) struct Talk {
    topics: Mutex<HashMap<Option<String>, Talked>>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Talked {
    with_owner: bool,
    last: i64,
}

impl Talk {
    fn follow(&self, record: &Record) {
        let mut topics = locked(&self.topics);
        let talked = topics.entry(record.topic.clone()).or_default();
        if let Entry::Heard { message, .. } = &record.entry {
            talked.with_owner = match message.address.channel.as_str() {
                DECISION => true,
                GREETING => false,
                _ => matches!(message.sender.role, Role::Owner | Role::Dotori),
            };
        }
        if talked.with_owner {
            talked.last = talked.last.max(millis(record));
        }
    }

    fn last(&self) -> Option<i64> {
        locked(&self.topics)
            .values()
            .map(|talked| talked.last)
            .max()
            .filter(|at| *at > 0)
    }

    fn topics_since(&self, since: i64) -> Vec<String> {
        let mut ids: Vec<String> = locked(&self.topics)
            .iter()
            .filter(|(_, talked)| talked.last > since)
            .filter_map(|(topic, _)| topic.clone())
            .collect();
        ids.sort();
        ids
    }
}

/// The raw record as the main session reads and writes it, from which `talk` learns when the
/// owner and dotori talked.
pub(crate) struct Overheard {
    pub(crate) store: Arc<dyn RecordStore>,
    pub(crate) talk: Arc<Talk>,
}

impl RecordStore for Overheard {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        self.store.load()
    }

    fn load_marked(&self) -> BoxFuture<'_, Result<Vec<Marked>, RecordError>> {
        Box::pin(async move {
            let marked = self.store.load_marked().await?;
            for marked in &marked {
                self.talk.follow(&marked.record);
            }
            Ok(marked)
        })
    }

    fn append(&self, records: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        for record in &records {
            self.talk.follow(record);
        }
        self.store.append(records)
    }
}

/// Has the main session look for something to bring up when it is time. It runs only with the
/// main session, so only one PC looks.
pub(crate) struct CheckInChannel {
    id: ChannelId,
    routines: Arc<Routines>,
    talk: Arc<Talk>,
    topics: Arc<Topics>,
    elsewhere: Arc<dyn Elsewhere>,
    lives_since: i64,
    gave_way: AtomicI64,
}

impl CheckInChannel {
    /// What was open before `lives_since`, when a backup was restored, is not looked at again.
    pub(crate) fn new(
        routines: Arc<Routines>,
        talk: Arc<Talk>,
        topics: Arc<Topics>,
        elsewhere: Arc<dyn Elsewhere>,
        lives_since: i64,
    ) -> Self {
        Self {
            id: ChannelId::parse(CHECK_IN).expect("a valid channel id"),
            routines,
            talk,
            topics,
            elsewhere,
            lives_since,
            gave_way: AtomicI64::new(0),
        }
    }

    fn due(&self, zone: &TimeZone, now: Timestamp) -> Result<Option<Due>, String> {
        let now_ms = now.as_millisecond();
        let Some(last) = self.routines.checked_in()? else {
            self.routines.set_checked_in(now_ms)?;
            return Ok(None);
        };
        let last = last.max(self.lives_since);
        let Some(talked) = self.talk.last() else {
            return Ok(None);
        };
        let slot = (last + EVERY_MS)
            .max(talked + QUIET_MS)
            .max(self.gave_way.load(Ordering::Relaxed) + QUIET_MS);
        let hour = now.to_zoned_datetime(zone.clone()).hour();
        if now_ms < slot || !(DAY_BEGINS..DAY_ENDS).contains(&hour) || !self.routines.checks_in()? {
            return Ok(None);
        }
        let maybe_made = self
            .elsewhere
            .may_have_run_before(slot)
            .is_some_and(|took| now_ms - slot.max(took) < LATE_MS - LAST_CALL_MS);
        Ok((!maybe_made).then_some(Due { slot, last }))
    }

    async fn look(&self, inbox: &Arc<dyn Inbox>, now: Timestamp) -> Result<(), ()> {
        let zone = self.routines.zone();
        let due = match self.due(&zone, now) {
            Ok(Some(due)) => due,
            Ok(None) => return Ok(()),
            Err(error) => {
                eprintln!("dotori: whether to check in cannot be read: {error}");
                return Ok(());
            }
        };
        let mut talked_in = self.talk.topics_since(due.last);
        talked_in.retain(|id| self.topics.has_active(id).unwrap_or(false));
        if inbox
            .check_in(notice(&due, &talked_in, &zone))
            .await
            .map_err(drop)?
        {
            if let Err(error) = self.routines.set_checked_in(now.as_millisecond()) {
                eprintln!("dotori: the last check-in was not kept: {error}");
            }
        } else {
            self.gave_way
                .store(Timestamp::now().as_millisecond(), Ordering::Relaxed);
        }
        Ok(())
    }
}

struct Due {
    slot: i64,
    last: i64,
}

fn notice(due: &Due, talked_in: &[String], zone: &TimeZone) -> Incoming {
    let last = Timestamp::from_millisecond(due.last)
        .unwrap_or_default()
        .to_zoned_datetime(zone.clone())
        .strftime("%Y-%m-%d %H:%M")
        .to_string();
    let channels = if talked_in.is_empty() {
        String::new()
    } else {
        format!(
            " You and the owner also talked in these other channels since then, so read the end of \
             each with read_topic: {}.",
            talked_in.join(", ")
        )
    };
    let text = NOTICE
        .replacen("{last}", &last, 1)
        .replacen("{channels}", &channels, 1);
    Incoming {
        id: ExternalMessageId::new(format!("{CHECK_IN}-{}", due.slot)),
        place: Place::new(CHECK_IN),
        sender_id: ExternalUserId::new(CHECK_IN),
        sender_name: String::from(CHECK_IN),
        content: Content::parse(text).expect("a notice has words"),
        audience: Audience::Owner,
        at: None,
        pc: None,
        topic: None,
    }
}

impl Channel for CheckInChannel {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            loop {
                tokio::time::sleep(LOOK_EVERY).await;
                if self.look(&inbox, Timestamp::now()).await.is_err() {
                    return Ok(());
                }
            }
        })
    }

    fn deliver(&self, _place: Place, _content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async { Ok(()) })
    }

    fn private_place(&self) -> Place {
        Place::new(CHECK_IN)
    }
}

#[cfg(test)]
#[path = "check_in.test.rs"]
mod tests;
