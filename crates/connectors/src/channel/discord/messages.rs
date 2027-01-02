//! Discord's message and interaction JSON: reading what the owner wrote or pressed, and the
//! message a card or a long answer becomes.

use std::collections::HashSet;

use dotori_core::markdown;
use dotori_core::markdown::Measure;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;

use crate::channel::card;
use crate::channel::card::Card;
use crate::channel::mention;
use crate::channel::room::Said;
use crate::channel::room::Speaker;
use crate::channel::written;

use super::OWNER_DIRECT;

pub(super) const PIECE: usize = 2000;
pub(super) const ROW: usize = 5;
pub(super) const ROWS: usize = 5;
pub(super) const DISCORD_EPOCH_MS: i64 = 1_420_070_400_000;

/// Who the bot is: its user id and, in each server, the role Discord made for it, which the
/// owner may mention in its place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bot {
    pub(crate) id: String,
    pub(crate) roles: HashSet<String>,
}

/// The id of `role` if Discord made it for the bot `bot`.
pub(crate) fn role_of(role: &Value, bot: &str) -> Option<String> {
    let for_bot = role.pointer("/tags/bot_id").and_then(Value::as_str) == Some(bot);
    role.get("id")
        .and_then(Value::as_str)
        .filter(|_| for_bot)
        .map(str::to_owned)
}

/// A button someone pressed on a message, with what Discord needs to answer the press.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Clicked {
    pub(crate) id: String,
    pub(crate) token: Secret<String>,
    pub(crate) user: String,
    pub(crate) name: String,
    pub(crate) channel: String,
    pub(crate) message: String,
    pub(crate) value: String,
}

/// One message the owner sent the bot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Arrived {
    pub(crate) id: String,
    pub(crate) place: String,
    pub(crate) server: Option<String>,
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) files: Vec<Sent>,
}

/// A file attached to a message, where Discord keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    pub(crate) name: String,
    pub(crate) size: Option<u64>,
    pub(crate) url: String,
}

/// The owner's message in a `MESSAGE_CREATE`, if it is one the assistant should hear: any text
/// in a direct message, and in a server only text that mentions the bot, or its role, or answers
/// it. Forwarded text, webhooks and other bots are not heard.
pub(crate) fn read(message: &Value, owner: &str, bot: &Bot) -> Option<Arrived> {
    let author = message.get("author")?;
    if author.get("id").and_then(Value::as_str)? != owner
        || author.get("bot").and_then(Value::as_bool) == Some(true)
        || message
            .get("webhook_id")
            .is_some_and(|hook| !hook.is_null())
        || message.get("message_snapshots").is_some()
        || !matches!(message.get("type").and_then(Value::as_u64), Some(0 | 19))
    {
        return None;
    }
    let text = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let files: Vec<Sent> = message
        .get("attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| {
            Some(Sent {
                name: file.get("filename").and_then(Value::as_str)?.to_owned(),
                size: file.get("size").and_then(Value::as_u64),
                url: file.get("url").and_then(Value::as_str)?.to_owned(),
            })
        })
        .collect();
    if text.trim().is_empty() && files.is_empty() {
        return None;
    }
    let channel = message.get("channel_id").and_then(Value::as_str)?;
    let id = message.get("id").and_then(Value::as_str)?;
    let name = [
        message.pointer("/member/nick"),
        author.get("global_name"),
        author.get("username"),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .find(|name| !name.is_empty())
    .unwrap_or(owner)
    .to_owned();
    let server = message
        .get("guild_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let Some(server) = server else {
        return Some(Arrived {
            id: format!("{channel}:{id}"),
            place: channel.to_owned(),
            server: None,
            name,
            text: text.to_owned(),
            files,
        });
    };
    if bot.id.is_empty() {
        return None;
    }
    let listed = |field: &str, wanted: &dyn Fn(&Value) -> bool| {
        message
            .get(field)
            .and_then(Value::as_array)
            .is_some_and(|listed| listed.iter().any(wanted))
    };
    let named = listed("mentions", &|user| {
        user.get("id").and_then(Value::as_str) == Some(bot.id.as_str())
    }) || listed("mention_roles", &|role| {
        role.as_str().is_some_and(|role| bot.roles.contains(role))
    });
    let (written, rest) = without_mention(text, bot);
    let mentioned = named || written;
    let answered = message
        .pointer("/referenced_message/author/id")
        .and_then(Value::as_str)
        == Some(bot.id.as_str());
    if !mentioned && !answered {
        return None;
    }
    Some(Arrived {
        id: format!("{channel}:{id}"),
        place: format!("{channel}/{id}"),
        server: Some(server),
        name,
        text: rest,
        files,
    })
}

/// The button press in an `INTERACTION_CREATE`, if it is a press of a message's button.
pub(crate) fn clicked(interaction: &Value) -> Option<Clicked> {
    if interaction.get("type").and_then(Value::as_u64) != Some(3) {
        return None;
    }
    let text = |pointer: &str| {
        interaction
            .pointer(pointer)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    let user = interaction
        .pointer("/member/user")
        .or_else(|| interaction.get("user"))?;
    let of_user = |key: &str| {
        user.get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
    };
    let name = text("/member/nick")
        .or_else(|| of_user("global_name"))
        .or_else(|| of_user("username"))
        .or_else(|| of_user("id"))?;
    Some(Clicked {
        id: text("/id")?.to_owned(),
        token: Secret::new(text("/token")?.to_owned()),
        user: of_user("id")?.to_owned(),
        name: name.to_owned(),
        channel: text("/message/channel_id")
            .or_else(|| text("/channel_id"))?
            .to_owned(),
        message: text("/message/id")?.to_owned(),
        value: text("/data/custom_id")?.to_owned(),
    })
}

/// A card's message: its text, then its buttons in rows unless it is settled with `said`.
pub(crate) fn card_message(card: Option<&Card>, said: Option<&str>) -> Value {
    let content = match card {
        Some(card) => card.text(said, PIECE),
        None => card::cut(said.unwrap_or_default(), PIECE),
    };
    let buttons: Vec<Value> = match card {
        Some(card) if said.is_none() => card
            .labels(ROW * ROWS)
            .into_iter()
            .map(|(n, button, label)| {
                json!({
                    "type": 2,
                    "style": if button.primary { 1 } else { 2 },
                    "label": label,
                    "custom_id": card.value(n),
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    let rows: Vec<Value> = buttons
        .chunks(ROW)
        .map(|row| json!({ "type": 1, "components": row }))
        .collect();
    json!({
        "content": content,
        "components": rows,
        "allowed_mentions": { "parse": [] },
    })
}

fn without_mention(text: &str, bot: &Bot) -> (bool, String) {
    let tokens = [format!("<@{}>", bot.id), format!("<@!{}>", bot.id)]
        .into_iter()
        .chain(bot.roles.iter().map(|role| format!("<@&{role}>")));
    let mut mentions: Vec<_> = tokens
        .flat_map(|token| {
            text.match_indices(&token)
                .map(|(at, found)| at..at + found.len())
                .collect::<Vec<_>>()
        })
        .collect();
    mentions.sort_by_key(|mention| mention.start);
    (!mentions.is_empty(), mention::without(text, &mentions))
}

/// The channel a place means, and the message to answer there, if any. `None` for the channel
/// means the owner's direct messages.
pub(crate) fn target(place: &str) -> Option<(Option<String>, Option<String>)> {
    if place == OWNER_DIRECT {
        return Some((None, None));
    }
    let snowflake = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    match place.split_once('/') {
        Some((channel, message)) if snowflake(channel) && snowflake(message) => {
            Some((Some(channel.to_owned()), Some(message.to_owned())))
        }
        None if snowflake(place) => Some((Some(place.to_owned()), None)),
        _ => None,
    }
}

/// Splits `text` into messages Discord takes, written in Discord's Markdown, between blocks
/// where it can. Blank text gives no message.
pub(crate) fn pieces(text: &str) -> Vec<String> {
    markdown::pieces(&written::discord(text), PIECE, Measure::CHARS)
}

fn person_name(user: &Value) -> Option<&str> {
    ["global_name", "username"]
        .into_iter()
        .filter_map(|key| user.get(key).and_then(Value::as_str))
        .find(|name| !name.is_empty())
}

/// A message as dotori reads it back from a room, if it is something someone said: who said it,
/// and its text with mentions as names. The bot's own messages are dotori's.
pub(crate) fn spoken(message: &Value, owner: &str, me: &str) -> Option<Said> {
    if !matches!(message.get("type").and_then(Value::as_u64), Some(0 | 19)) {
        return None;
    }
    let id = message.get("id").and_then(Value::as_str)?;
    let author = message.get("author")?;
    let author_id = author.get("id").and_then(Value::as_str).unwrap_or_default();
    let hooked = message
        .get("webhook_id")
        .is_some_and(|hook| !hook.is_null());
    let speaker = if hooked || author.get("bot").and_then(Value::as_bool) == Some(true) {
        if author_id == me {
            Speaker::Assistant
        } else {
            Speaker::Bot
        }
    } else if author_id == owner {
        Speaker::Owner
    } else if author_id == me {
        Speaker::Assistant
    } else {
        Speaker::Person
    };
    let mut text = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if text.is_empty()
        && let Some(forwarded) = message
            .pointer("/message_snapshots/0/message/content")
            .and_then(Value::as_str)
            .filter(|forwarded| !forwarded.is_empty())
    {
        text = format!("(forwarded) {forwarded}");
    }
    for user in message
        .get("mentions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let (Some(user_id), Some(name)) =
            (user.get("id").and_then(Value::as_str), person_name(user))
        else {
            continue;
        };
        let named = format!("@{name}");
        text = text
            .replace(&format!("<@{user_id}>"), &named)
            .replace(&format!("<@!{user_id}>"), &named);
    }
    let files: Vec<String> = message
        .get("attachments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|file| file.get("filename").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    if text.trim().is_empty() && files.is_empty() {
        return None;
    }
    let at_ms = id
        .parse::<u64>()
        .ok()
        .and_then(|id| i64::try_from(id >> 22).ok())
        .map(|since| since + DISCORD_EPOCH_MS);
    Some(Said {
        id: id.to_owned(),
        at_ms,
        who: person_name(author).unwrap_or(author_id).to_owned(),
        speaker,
        text,
        files,
        answers: message
            .pointer("/referenced_message/author")
            .and_then(person_name)
            .map(str::to_owned),
    })
}
