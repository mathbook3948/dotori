//! The conversations the bot is in, their names and the space each belongs to, and reading a
//! conversation's messages for the model.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use dotori_core::BoxFuture;
use dotori_core::channel::ChannelError;
use dotori_core::message::Audience;
use dotori_core::message::Place;
use serde_json::Value;

use crate::channel::room;
use crate::channel::room::Listed;
use crate::channel::room::Page;
use crate::channel::room::Rooms;
use crate::channel::room::Said;
use crate::channel::room::Speaker;
use crate::channel::slack::api::ApiError;

use super::JOINED_PAGES;
use super::NEEDS;
use super::OWNER_DIRECT;
use super::OWNER_ROOM;
use super::ROOMS_LISTED;
use super::SlackChannel;
use super::THREAD_MOST;
use super::envelope;

impl Rooms for SlackChannel {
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

/// The workspace a conversation is wholly inside, or `None` when people from another workspace
/// or organization can be in it.
pub(crate) fn home(room: &Value) -> Option<String> {
    let shared = [
        "is_shared",
        "is_ext_shared",
        "is_org_shared",
        "is_pending_ext_shared",
    ]
    .iter()
    .any(|flag| room.get(*flag).and_then(Value::as_bool) != Some(false));
    if shared {
        return None;
    }
    room.get("context_team_id")
        .and_then(Value::as_str)
        .filter(|team| !team.is_empty())
        .map(str::to_owned)
}

fn stamp(text: &str) -> bool {
    text.len() <= 32
        && text.split_once('.').is_some_and(|(whole, part)| {
            !whole.is_empty()
                && !part.is_empty()
                && whole
                    .bytes()
                    .chain(part.bytes())
                    .all(|byte| byte.is_ascii_digit())
        })
}

fn unread(error: ApiError) -> ChannelError {
    let detail = error.detail();
    ChannelError {
        detail: if detail.contains("missing_scope") {
            format!("{detail}; {NEEDS}")
        } else if detail.contains("not_in_channel") || detail.contains("channel_not_found") {
            format!("{detail}; dotori must be added to that Slack channel first")
        } else {
            detail
        },
    }
}

/// The name people know a conversation by.
pub(crate) fn room_name(room: &Value) -> String {
    let flag = |name: &str| room.get(name).and_then(Value::as_bool).unwrap_or(false);
    let name = room.get("name").and_then(Value::as_str).unwrap_or_default();
    if flag("is_im") {
        String::from(OWNER_ROOM)
    } else if flag("is_mpim") {
        format!("the group conversation {name}")
    } else {
        format!("#{name}")
    }
}

/// The user ids a message needs names for: who said it and who it mentions.
pub(crate) fn named(message: &Value) -> Vec<String> {
    let mut users: Vec<String> = message
        .get("user")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .into_iter()
        .collect();
    let text = message
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut rest = text;
    while let Some(open) = rest.find("<@") {
        rest = &rest[open + 2..];
        let end = rest.find(['>', '|']).unwrap_or(rest.len());
        if end > 0 {
            users.push(rest[..end].to_owned());
        }
        rest = &rest[end..];
    }
    users
}

/// A message as dotori reads it back from a conversation, if it is something someone said: who
/// said it and its text as people read it. `names` gives the names of the users it needs.
pub(crate) fn spoken(
    message: &Value,
    owner: &str,
    me: &str,
    names: &HashMap<String, String>,
) -> Option<Said> {
    let subtype = message.get("subtype").and_then(Value::as_str);
    if !matches!(
        subtype,
        None | Some("file_share" | "thread_broadcast" | "bot_message" | "me_message")
    ) {
        return None;
    }
    let ts = message.get("ts").and_then(Value::as_str)?;
    let user = message.get("user").and_then(Value::as_str);
    let bot =
        message.get("bot_id").is_some_and(|bot| !bot.is_null()) || subtype == Some("bot_message");
    let speaker = match user {
        Some(user) if user == me => Speaker::Assistant,
        _ if bot => Speaker::Bot,
        Some(user) if user == owner => Speaker::Owner,
        _ => Speaker::Person,
    };
    let who = user
        .and_then(|user| names.get(user).cloned())
        .or_else(|| {
            [
                message.pointer("/bot_profile/name"),
                message.get("username"),
            ]
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find(|name| !name.is_empty())
            .map(str::to_owned)
        })
        .or_else(|| user.map(str::to_owned))
        .unwrap_or_else(|| String::from("someone"));
    let mut text = message
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    for (id, name) in names {
        text = text.replace(&format!("<@{id}>"), &format!("<@{id}|{name}>"));
    }
    let text = envelope::plain(&text, "");
    let files: Vec<String> = message
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| file.get("name").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    if text.trim().is_empty() && files.is_empty() {
        return None;
    }
    Some(Said {
        id: ts.to_owned(),
        at_ms: at_ms(ts),
        who,
        speaker,
        text,
        files,
        answers: None,
    })
}

pub(super) fn at_ms(ts: &str) -> Option<i64> {
    let (seconds, part) = ts.split_once('.').unwrap_or((ts, "0"));
    let seconds: i64 = seconds.parse().ok()?;
    let millis: i64 = format!("{part:0<3}")[..3].parse().ok()?;
    seconds.checked_mul(1000)?.checked_add(millis)
}

impl SlackChannel {
    async fn me(&self) -> Result<String, ChannelError> {
        let mut me = self.me.lock().await;
        if let Some(known) = me.as_ref() {
            return Ok(known.clone());
        }
        let known = self.api.bot_user().await.map_err(unread)?;
        *me = Some(known.clone());
        Ok(known)
    }

    async fn page(
        &self,
        place: &Place,
        before: Option<String>,
        limit: usize,
    ) -> Result<Page, ChannelError> {
        if let Some(before) = &before
            && !stamp(before)
        {
            return Err(ChannelError {
                detail: format!("{before} is not a Slack message timestamp"),
            });
        }
        let (channel, thread) = self.destination(place).await?;
        let info = self.api.info(&channel).await.map_err(unread)?;
        let flag = |name: &str| info.get(name).and_then(Value::as_bool).unwrap_or(false);
        if flag("is_im") && info.get("user").and_then(Value::as_str) != Some(&self.owner) {
            return Err(ChannelError {
                detail: String::from("dotori reads only its own direct messages with the owner"),
            });
        }
        let me = self.me().await?;
        let limit = limit.clamp(1, room::MOST);
        let (messages, older) = match thread {
            Some(thread) => {
                let mut messages = self
                    .api
                    .replies(&channel, thread, before.as_deref(), THREAD_MOST)
                    .await
                    .map_err(unread)?;
                let dropped = messages.len().saturating_sub(limit);
                messages.drain(..dropped);
                (messages, dropped > 0)
            }
            None => {
                let (mut messages, older) = self
                    .api
                    .history(&channel, before.as_deref(), limit)
                    .await
                    .map_err(unread)?;
                messages.reverse();
                (messages, older)
            }
        };
        let mut names = HashMap::new();
        for user in messages.iter().flat_map(named) {
            if let Entry::Vacant(slot) = names.entry(user) {
                let name = self.name(slot.key()).await;
                slot.insert(name);
            }
        }
        let said = messages
            .iter()
            .filter_map(|message| spoken(message, &self.owner, &me, &names))
            .collect();
        let room = room_name(&info);
        let audience = if flag("is_im") {
            Audience::Owner
        } else {
            self.audience(&channel, &me).await
        };
        Ok(Page {
            room: match thread {
                Some(_) => format!("a thread in {room}"),
                None => room,
            },
            audience,
            said,
            older,
            around: thread.map(|_| Listed {
                place: Place::new(channel.clone()),
                name: room_name(&info),
            }),
            public_in: (flag("is_channel") && !flag("is_private"))
                .then(|| home(&info))
                .flatten(),
        })
    }

    async fn room_space(&self, place: &Place) -> Result<Option<String>, ChannelError> {
        let (channel, _) = self.destination(place).await?;
        let info = self.api.info(&channel).await.map_err(unread)?;
        Ok(home(&info))
    }

    async fn listed(&self) -> Result<Vec<Listed>, ChannelError> {
        let mut rooms = Vec::new();
        let mut cursor = None;
        for _ in 0..JOINED_PAGES {
            let joined = self.api.joined(cursor.as_deref()).await.map_err(unread)?;
            for found in &joined.rooms {
                let Some(id) = found.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if found.get("is_im").and_then(Value::as_bool) == Some(true) {
                    if found.get("user").and_then(Value::as_str) == Some(&self.owner) {
                        rooms.push(Listed {
                            place: Place::new(OWNER_DIRECT),
                            name: String::from(OWNER_ROOM),
                        });
                    }
                    continue;
                }
                rooms.push(Listed {
                    place: Place::new(id),
                    name: room_name(found),
                });
            }
            cursor = joined.next;
            if cursor.is_none() || rooms.len() >= ROOMS_LISTED {
                break;
            }
        }
        rooms.truncate(ROOMS_LISTED);
        Ok(rooms)
    }
}
