//! Reading again what the owner said on Discord while no gateway session was open. A session that
//! is resumed brings its own events again, and a new one brings none from before it.

use std::time::SystemTime;

use dotori_core::BoxFuture;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;

use crate::channel::earlier::Found;
use crate::channel::earlier::Keeps;
use crate::channel::earlier::at_ms;
use crate::channel::files::Arrivals;

use super::DiscordChannel;
use super::Failed;
use super::detail;
use super::messages::Arrived;
use super::messages::Bot;
use super::messages::DISCORD_EPOCH_MS;
use super::messages::read;
use super::messages::role_of;
use super::target;

const READ: usize = 100;

/// Discord as the bot `bot` can read it back.
pub(super) struct Kept<'a> {
    pub(super) discord: &'a DiscordChannel,
    pub(super) bot: String,
    pub(super) arrivals: &'a Arrivals,
}

impl Kept<'_> {
    async fn read_room(&self, room: &str) -> Result<Vec<Found<Arrived>>, Failed> {
        let get = async |path: String| self.discord.call(Method::GET, &path, None).await;
        let about = get(format!("/channels/{room}")).await?;
        let server = about.get("guild_id").and_then(Value::as_str);
        let mut said = match get(format!("/channels/{room}/messages?limit={READ}")).await? {
            Value::Array(newest_first) => newest_first,
            _ => Vec::new(),
        };
        let mut bot = Bot {
            id: self.bot.clone(),
            ..Bot::default()
        };
        if let Some(server) = server {
            let roles = get(format!("/guilds/{server}/roles")).await?;
            bot.roles.extend(
                roles
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|role| role_of(role, &bot.id)),
            );
            for message in &mut said {
                message["guild_id"] = json!(server);
            }
        }
        let by_bot = |message: &Value| {
            message.pointer("/author/id").and_then(Value::as_str) == Some(&self.bot)
        };
        let answers = |message: &Value, to: &Value| {
            by_bot(message)
                && (server.is_none()
                    || message.pointer("/message_reference/message_id") == Some(to))
        };
        Ok(said
            .iter()
            .enumerate()
            .filter_map(|(n, message)| {
                let id = message.get("id")?;
                let arrived = read(message, &self.discord.owner, &bot)?;
                Some(Found {
                    id: arrived.id.clone(),
                    at: sent_at(id.as_str()?)?,
                    answered: said[..n].iter().any(|later| answers(later, id)),
                    message: arrived,
                })
            })
            .collect())
    }
}

impl Keeps for Kept<'_> {
    type Message = Arrived;

    fn rooms(&self, place: &str) -> Vec<String> {
        target(place)
            .and_then(|(channel, _)| channel)
            .into_iter()
            .collect()
    }

    fn sent_at(&self, id: &str) -> Option<SystemTime> {
        sent_at(id.rsplit_once(':')?.1)
    }

    fn read<'a>(
        &'a self,
        room: &'a str,
        _since: SystemTime,
    ) -> BoxFuture<'a, Result<Vec<Found<Arrived>>, String>> {
        Box::pin(async move {
            match self.read_room(room).await {
                Err(Failed::Refused(_)) => Ok(Vec::new()),
                read => read.map_err(detail),
            }
        })
    }

    fn hear<'a>(&'a self, message: Arrived, at: SystemTime) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let _ = self.discord.hear(message, Some(at), self.arrivals).await;
        })
    }
}

fn sent_at(snowflake: &str) -> Option<SystemTime> {
    let id: u64 = snowflake.parse().ok()?;
    Some(at_ms(i64::try_from(id >> 22).ok()? + DISCORD_EPOCH_MS))
}
