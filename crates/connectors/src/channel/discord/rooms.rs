//! The rooms the bot is in, who can see each, and reading a room's messages for the model.

use std::time::Duration;
use std::time::Instant;

use dotori_core::BoxFuture;
use dotori_core::channel::ChannelError;
use dotori_core::message::Audience;
use dotori_core::message::Place;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::channel::naming::RoomName;
use crate::channel::room;
use crate::channel::room::Listed;
use crate::channel::room::Page;
use crate::channel::room::Rooms;
use crate::channel::room::Said;

use super::DiscordChannel;
use super::Failed;
use super::OWNER_DIRECT;
use super::cards::refused;
use super::messages::spoken;
use super::messages::target;
use super::names::Named;

const SERVER_WAIT: Duration = Duration::from_secs(5);
const SERVER_FRESH: Duration = Duration::from_secs(10 * 60);
const SERVERS_KEPT: usize = 256;
const LOOKUPS: usize = 3;
const UNCOUNTED: &str = "this Discord server, whose members could not be counted";
const SERVERS_LISTED: usize = 20;
const ROOMS_LISTED: usize = 300;
const OWNER_ROOM: &str = "direct messages with the owner";
pub(super) const SOME_OF_SERVER: &str = "the part of this Discord server that can see this room";
const VIEW_CHANNEL: u64 = 1 << 10;
const ADMINISTRATOR: u64 = 1 << 3;

impl Rooms for DiscordChannel {
    fn rooms(&self) -> BoxFuture<'_, Result<Vec<Listed>, ChannelError>> {
        Box::pin(self.listed())
    }

    fn read(
        &self,
        place: Place,
        before: Option<String>,
        limit: usize,
    ) -> BoxFuture<'_, Result<Page, ChannelError>> {
        Box::pin(async move { self.page(&place, before, limit).await })
    }

    fn space(&self, place: Place) -> BoxFuture<'_, Result<Option<String>, ChannelError>> {
        Box::pin(async move { self.room_space(&place).await })
    }
}

/// Whether everyone in the server `server` can see `channel`: the server's everyone role may view
/// channels, or administer, and the channel's own rules for that role do not take it away.
pub(crate) fn everyone_sees(server: &str, roles: &Value, channel: &Value) -> bool {
    let bits = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .and_then(|bits| bits.parse::<u64>().ok())
            .unwrap_or(0)
    };
    let everyone = roles
        .as_array()
        .into_iter()
        .flatten()
        .find(|role| role.get("id").and_then(Value::as_str) == Some(server))
        .map(|role| bits(role.get("permissions")));
    let Some(everyone) = everyone else {
        return false;
    };
    let rule = channel
        .get("permission_overwrites")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|rule| rule.get("id").and_then(Value::as_str) == Some(server));
    let denied = rule.is_some_and(|rule| bits(rule.get("deny")) & VIEW_CHANNEL != 0);
    let allowed = rule.is_some_and(|rule| bits(rule.get("allow")) & VIEW_CHANNEL != 0);
    everyone & ADMINISTRATOR != 0 || (!denied && (allowed || everyone & VIEW_CHANNEL != 0))
}

pub(super) fn snowflake(text: &str) -> bool {
    !text.is_empty() && text.len() <= 20 && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn direct_with(channel: &Value, owner: &str) -> bool {
    channel.get("type").and_then(Value::as_u64) == Some(1)
        && channel
            .get("recipients")
            .and_then(Value::as_array)
            .is_some_and(|people| {
                people
                    .iter()
                    .any(|person| person.get("id").and_then(Value::as_str) == Some(owner))
            })
}

/// The name people know a channel by.
pub(crate) fn room_name(channel: &Value) -> String {
    let name = channel
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match channel.get("type").and_then(Value::as_u64) {
        Some(1) => String::from(OWNER_ROOM),
        Some(10..=12) => format!("the thread \"{name}\""),
        _ => format!("#{name}"),
    }
}

/// The rooms of one server: its text and announcement channels, then its open threads.
pub(crate) fn server_rooms(server: &str, channels: &Value, threads: &Value) -> Vec<Listed> {
    let channels = channels.as_array().map(Vec::as_slice).unwrap_or_default();
    let named = |id: &str| {
        channels
            .iter()
            .find(|channel| channel.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|channel| channel.get("name"))
            .and_then(Value::as_str)
    };
    let text = channels.iter().filter_map(|channel| {
        if !matches!(channel.get("type").and_then(Value::as_u64), Some(0 | 5)) {
            return None;
        }
        Some(Listed {
            place: Place::new(channel.get("id")?.as_str()?),
            name: format!("#{} in {server}", channel.get("name")?.as_str()?),
        })
    });
    let open = threads
        .get("threads")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|thread| {
            let name = thread.get("name")?.as_str()?;
            let parent = thread
                .get("parent_id")
                .and_then(Value::as_str)
                .and_then(named)
                .map(|parent| format!(" under #{parent}"))
                .unwrap_or_default();
            Some(Listed {
                place: Place::new(thread.get("id")?.as_str()?),
                name: format!("the thread \"{name}\"{parent} in {server}"),
            })
        });
    text.chain(open).collect()
}

impl DiscordChannel {
    pub(super) async fn audience(&self, server: &str) -> Audience {
        let cached = self
            .servers
            .lock()
            .expect("unpoisoned")
            .get(server)
            .filter(|(at, _)| at.elapsed() < SERVER_FRESH)
            .map(|(_, audience)| audience.clone());
        if let Some(audience) = cached {
            return audience;
        }
        let path = format!("/guilds/{server}?with_counts=true");
        let counted = time::timeout(SERVER_WAIT, self.call(Method::GET, &path, None))
            .await
            .ok()
            .and_then(Result::ok)
            .and_then(|found| {
                self.names.lock().expect("unpoisoned").server(&found);
                found
                    .get("approximate_member_count")
                    .and_then(Value::as_u64)
            });
        let Some(count) = counted else {
            return Audience::Anyone(String::from(UNCOUNTED));
        };
        let audience = Audience::Anyone(format!(
            "this Discord server, which has about {count} members"
        ));
        let mut servers = self.servers.lock().expect("unpoisoned");
        if servers.len() >= SERVERS_KEPT {
            servers.clear();
        }
        servers.insert(server.to_owned(), (Instant::now(), audience.clone()));
        audience
    }

    pub(super) async fn room_of(&self, place: &str) -> Option<RoomName> {
        let (Some(channel), _) = target(place)? else {
            return Some(RoomName::Direct);
        };
        for _ in 0..=LOOKUPS {
            let named = self.names.lock().expect("unpoisoned").named(&channel);
            match named {
                Named::Room(room) => return Some(room),
                Named::Channel(id) => {
                    let found = self
                        .call(Method::GET, &format!("/channels/{id}"), None)
                        .await
                        .ok()?;
                    self.names.lock().expect("unpoisoned").channel(&found);
                }
                Named::Server(id) => {
                    let found = self
                        .call(Method::GET, &format!("/guilds/{id}"), None)
                        .await
                        .ok()?;
                    self.names.lock().expect("unpoisoned").server(&found);
                }
            }
        }
        None
    }

    pub(super) async fn direct_channel(&self) -> Result<String, Failed> {
        if let Some(known) = self.direct.lock().expect("unpoisoned").clone() {
            return Ok(known);
        }
        let opened = self
            .call(
                Method::POST,
                "/users/@me/channels",
                Some(json!({ "recipient_id": self.owner })),
            )
            .await?;
        let id = opened
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| Failed::Passing(String::from("no direct message channel"), None))?
            .to_owned();
        *self.direct.lock().expect("unpoisoned") = Some(id.clone());
        Ok(id)
    }
}

impl DiscordChannel {
    async fn me(&self) -> Result<String, Failed> {
        if let Some(known) = self.me.lock().expect("unpoisoned").clone() {
            return Ok(known);
        }
        let me = self.call(Method::GET, "/users/@me", None).await?;
        let id = me
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                Failed::Passing(String::from("Discord did not say who the bot is"), None)
            })?
            .to_owned();
        *self.me.lock().expect("unpoisoned") = Some(id.clone());
        Ok(id)
    }

    async fn page(
        &self,
        place: &Place,
        before: Option<String>,
        limit: usize,
    ) -> Result<Page, ChannelError> {
        let (channel, _) = target(place.as_str()).ok_or_else(|| ChannelError {
            detail: format!("{} is not a Discord room", place.as_str()),
        })?;
        if let Some(before) = &before
            && !snowflake(before)
        {
            return Err(ChannelError {
                detail: format!("{before} is not a Discord message id"),
            });
        }
        let channel = match channel {
            Some(channel) => channel,
            None => self.direct_channel().await.map_err(refused)?,
        };
        let info = self
            .call(Method::GET, &format!("/channels/{channel}"), None)
            .await
            .map_err(refused)?;
        let public_in = match info.get("guild_id").and_then(Value::as_str) {
            Some(server) => self.public_in(server, &info).await,
            None => None,
        };
        let audience = match info.get("guild_id").and_then(Value::as_str) {
            Some(_) if public_in.is_none() => Audience::Anyone(String::from(SOME_OF_SERVER)),
            Some(server) => self.audience(server).await,
            None if direct_with(&info, &self.owner) => Audience::Owner,
            None => {
                return Err(ChannelError {
                    detail: String::from(
                        "dotori reads only its own direct messages with the owner",
                    ),
                });
            }
        };
        let me = self.me().await.map_err(refused)?;
        let limit = limit.clamp(1, room::MOST);
        let mut path = format!("/channels/{channel}/messages?limit={limit}");
        if let Some(before) = &before {
            path.push_str(&format!("&before={before}"));
        }
        let messages = self.call(Method::GET, &path, None).await.map_err(refused)?;
        let messages = messages.as_array().map(Vec::as_slice).unwrap_or_default();
        let mut said: Vec<Said> = messages
            .iter()
            .filter_map(|message| spoken(message, &self.owner, &me))
            .collect();
        said.reverse();
        let around = info
            .get("parent_id")
            .and_then(Value::as_str)
            .filter(|_| matches!(info.get("type").and_then(Value::as_u64), Some(10..=12)))
            .map(|parent| Listed {
                place: Place::new(parent),
                name: String::from("the channel the thread is in"),
            });
        Ok(Page {
            room: room_name(&info),
            audience,
            said,
            older: messages.len() >= limit,
            around,
            public_in,
        })
    }

    async fn public_in(&self, server: &str, channel: &Value) -> Option<String> {
        let kind = channel.get("type").and_then(Value::as_u64);
        let parent;
        let gated = match kind {
            Some(12) => return None,
            Some(10 | 11) => {
                let id = channel.get("parent_id").and_then(Value::as_str)?;
                parent = self
                    .call(Method::GET, &format!("/channels/{id}"), None)
                    .await
                    .ok()?;
                &parent
            }
            _ => channel,
        };
        let roles = self
            .call(Method::GET, &format!("/guilds/{server}/roles"), None)
            .await
            .ok()?;
        everyone_sees(server, &roles, gated).then(|| server.to_owned())
    }

    async fn room_space(&self, place: &Place) -> Result<Option<String>, ChannelError> {
        let (channel, _) = target(place.as_str()).ok_or_else(|| ChannelError {
            detail: format!("{} is not a Discord room", place.as_str()),
        })?;
        let Some(channel) = channel else {
            return Ok(None);
        };
        let info = self
            .call(Method::GET, &format!("/channels/{channel}"), None)
            .await
            .map_err(refused)?;
        Ok(info
            .get("guild_id")
            .and_then(Value::as_str)
            .map(str::to_owned))
    }

    async fn listed(&self) -> Result<Vec<Listed>, ChannelError> {
        let mut rooms = vec![Listed {
            place: Place::new(OWNER_DIRECT),
            name: String::from(OWNER_ROOM),
        }];
        let servers = self
            .call(Method::GET, "/users/@me/guilds", None)
            .await
            .map_err(refused)?;
        for server in servers
            .as_array()
            .into_iter()
            .flatten()
            .take(SERVERS_LISTED)
        {
            let Some(id) = server.get("id").and_then(Value::as_str) else {
                continue;
            };
            let server_name = server.get("name").and_then(Value::as_str).unwrap_or(id);
            let channels = self
                .call(Method::GET, &format!("/guilds/{id}/channels"), None)
                .await
                .map_err(refused)?;
            let threads = self
                .call(Method::GET, &format!("/guilds/{id}/threads/active"), None)
                .await
                .unwrap_or(Value::Null);
            rooms.extend(server_rooms(server_name, &channels, &threads));
            if rooms.len() >= ROOMS_LISTED {
                break;
            }
        }
        rooms.truncate(ROOMS_LISTED);
        Ok(rooms)
    }
}
