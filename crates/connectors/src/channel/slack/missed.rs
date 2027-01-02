//! Reading again what the owner said on Slack while no socket was open. Slack sends an event
//! again for a few minutes only, and keeps the message itself.

use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_core::BoxFuture;
use serde_json::Value;

use crate::channel::earlier::Found;
use crate::channel::earlier::Keeps;
use crate::channel::earlier::at_ms;
use crate::channel::files::Arrivals;
use crate::channel::link::Block;

use super::SlackChannel;
use super::api::ApiError;
use super::envelope;
use super::envelope::Arrived;
use super::rooms;

const READ: usize = 100;

/// Slack as the bot `bot` can read it back.
pub(super) struct Kept<'a> {
    pub(super) slack: &'a SlackChannel,
    pub(super) bot: &'a str,
    pub(super) arrivals: &'a Arrivals,
}

impl Kept<'_> {
    async fn read_room(
        &self,
        room: &str,
        since: SystemTime,
    ) -> Result<Vec<Found<Arrived>>, ApiError> {
        let (channel, thread) = envelope::target(room);
        let oldest = stamp(since);
        let api = &self.slack.api;
        let said = match thread {
            Some(thread) => {
                api.replies(channel, thread, None, Some(&oldest), READ)
                    .await?
                    .0
            }
            None => {
                let mut newest_first = api.history(channel, None, Some(&oldest), READ).await?.0;
                newest_first.reverse();
                newest_first
            }
        };
        let by_bot =
            |message: &Value| message.get("user").and_then(Value::as_str) == Some(self.bot);
        let last_answer = said.iter().rposition(by_bot);
        let apart = thread.is_none() && !envelope::is_direct(channel);
        Ok(said
            .into_iter()
            .enumerate()
            .filter_map(|(n, message)| {
                let in_thread = message
                    .get("reply_users")
                    .and_then(Value::as_array)
                    .is_some_and(|users| users.iter().any(|user| user == self.bot));
                let at = sent_at(message.get("ts")?.as_str()?)?;
                let arrived = envelope::kept(message, channel, self.bot, &self.slack.owner)?;
                Some(Found {
                    id: arrived.id.clone(),
                    at,
                    answered: in_thread || (!apart && last_answer.is_some_and(|last| last > n)),
                    message: arrived,
                })
            })
            .collect())
    }
}

impl Keeps for Kept<'_> {
    type Message = Arrived;

    fn rooms(&self, place: &str) -> Vec<String> {
        let (channel, thread) = envelope::target(place);
        let mut rooms = vec![channel.to_owned()];
        rooms.extend(thread.map(|_| place.to_owned()));
        rooms
    }

    fn sent_at(&self, id: &str) -> Option<SystemTime> {
        sent_at(id.rsplit_once('/')?.1)
    }

    fn read<'a>(
        &'a self,
        room: &'a str,
        since: SystemTime,
    ) -> BoxFuture<'a, Result<Vec<Found<Arrived>>, String>> {
        Box::pin(async move {
            match self.read_room(room, since).await {
                Err(ApiError::Blocked(Block::Permission, _)) => Ok(Vec::new()),
                read => read.map_err(ApiError::detail),
            }
        })
    }

    fn hear<'a>(&'a self, message: Arrived, at: SystemTime) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let _ = self
                .slack
                .hear(message, self.bot, Some(at), self.arrivals)
                .await;
        })
    }
}

fn sent_at(ts: &str) -> Option<SystemTime> {
    rooms::at_ms(ts).map(at_ms)
}

fn stamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}.{:03}000", since.as_secs(), since.subsec_millis())
}
