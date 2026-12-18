//! The Bot API's update and message JSON: reading what the owner wrote or pressed, and the
//! message, keyboard and pieces a card or a long answer becomes.

use dotori_core::markdown;
use dotori_core::markdown::Measure;
use serde_json::Value;
use serde_json::json;

use crate::channel::card::Card;

use super::BUTTONS;
use super::OWNER_DIRECT;
use super::RICH_LINE;
use super::RICH_PIECE;

/// Who the bot is, as Telegram says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bot {
    pub(crate) id: i64,
    pub(crate) username: String,
}

/// A button someone pressed under one of the bot's messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Clicked {
    pub(crate) id: String,
    pub(crate) user: i64,
    pub(crate) name: String,
    pub(crate) chat: i64,
    pub(crate) message: i64,
    pub(crate) value: String,
}

/// One message the owner sent the bot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Arrived {
    pub(crate) id: String,
    pub(crate) chat: i64,
    pub(crate) place: String,
    pub(crate) private: bool,
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) files: Vec<Sent>,
}

/// A file sent with a message, by the id the bot fetches it with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) size: Option<u64>,
}

/// The owner's message in `update`, if it is one the assistant should hear: any text in the
/// private chat, and in a group only text that mentions the bot or answers it. Forwarded text,
/// text sent through a bot, and messages from before `since` (Unix seconds) are not heard.
pub(crate) fn read(update: &Value, owner: i64, bot: &Bot, since: i64) -> Option<Arrived> {
    let message = update.get("message")?;
    let from = message.get("from")?;
    if from.get("id").and_then(Value::as_i64)? != owner
        || from.get("is_bot").and_then(Value::as_bool) == Some(true)
        || message.get("forward_origin").is_some()
        || message.get("forward_from").is_some()
        || message.get("via_bot").is_some()
        || message.get("date").and_then(Value::as_i64).unwrap_or(0) < since
    {
        return None;
    }
    let text = message
        .get("text")
        .or_else(|| message.get("caption"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let files = sent(message);
    if text.trim().is_empty() && files.is_empty() {
        return None;
    }
    let chat = message.get("chat")?;
    let chat_id = chat.get("id").and_then(Value::as_i64)?;
    let message_id = message.get("message_id").and_then(Value::as_i64)?;
    let kind = chat.get("type").and_then(Value::as_str)?;
    let name = [
        from.get("first_name").and_then(Value::as_str),
        from.get("last_name").and_then(Value::as_str),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let name = if name.is_empty() {
        owner.to_string()
    } else {
        name
    };
    let id = format!("{chat_id}:{message_id}");
    match kind {
        "private" => Some(Arrived {
            id,
            chat: chat_id,
            place: chat_id.to_string(),
            private: true,
            name,
            text: text.to_owned(),
            files,
        }),
        "group" | "supergroup" => {
            let (mentioned, rest) = without_mention(text, &bot.username);
            let answered = bot.id != 0
                && message
                    .pointer("/reply_to_message/from/id")
                    .and_then(Value::as_i64)
                    == Some(bot.id);
            if !mentioned && !answered {
                return None;
            }
            Some(Arrived {
                id,
                chat: chat_id,
                place: format!("{chat_id}/{message_id}"),
                private: false,
                name,
                text: rest,
                files,
            })
        }
        _ => None,
    }
}

/// The files a message carries, each under the name the owner would see: a photo at its largest
/// size, and a voice note, video note or file without a name under one for its kind.
pub(crate) fn sent(message: &Value) -> Vec<Sent> {
    let mut files = Vec::new();
    let largest_photo = message
        .get("photo")
        .and_then(Value::as_array)
        .and_then(|sizes| sizes.last());
    let kinds = [
        ("document", message.get("document"), "file"),
        ("photo", largest_photo, "photo.jpg"),
        ("video", message.get("video"), "video.mp4"),
        ("animation", message.get("animation"), "animation.mp4"),
        ("audio", message.get("audio"), "audio.mp3"),
        ("voice", message.get("voice"), "voice.ogg"),
        ("video_note", message.get("video_note"), "video_note.mp4"),
    ];
    for (kind, file, unnamed) in kinds {
        let Some(file) = file else {
            continue;
        };
        if kind == "document" && message.get("animation").is_some() {
            continue;
        }
        let Some(id) = file.get("file_id").and_then(Value::as_str) else {
            continue;
        };
        files.push(Sent {
            id: id.to_owned(),
            name: file
                .get("file_name")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(unnamed)
                .to_owned(),
            size: file.get("file_size").and_then(Value::as_u64),
        });
    }
    files
}

/// The button press a `callback_query` holds, if it is a whole one.
pub(crate) fn clicked(query: &Value) -> Option<Clicked> {
    let from = query.get("from")?;
    let user = from.get("id").and_then(Value::as_i64)?;
    let name = [
        from.get("first_name").and_then(Value::as_str),
        from.get("last_name").and_then(Value::as_str),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    Some(Clicked {
        id: query.get("id").and_then(Value::as_str)?.to_owned(),
        user,
        name: if name.is_empty() {
            user.to_string()
        } else {
            name
        },
        chat: query.pointer("/message/chat/id").and_then(Value::as_i64)?,
        message: query
            .pointer("/message/message_id")
            .and_then(Value::as_i64)?,
        value: query.get("data").and_then(Value::as_str)?.to_owned(),
    })
}

/// The buttons of `card` under its message: side by side when there are two at most, else one
/// to a row.
pub(crate) fn keyboard(card: &Card) -> Value {
    let buttons: Vec<Value> = card
        .labels(BUTTONS)
        .into_iter()
        .map(|(n, _, label)| json!({ "text": label, "callback_data": card.value(n) }))
        .collect();
    let rows: Vec<Vec<Value>> = if buttons.len() <= 2 {
        vec![buttons]
    } else {
        buttons.into_iter().map(|button| vec![button]).collect()
    };
    json!({ "inline_keyboard": rows })
}

fn without_mention(text: &str, bot: &str) -> (bool, String) {
    if bot.is_empty() {
        return (false, text.to_owned());
    }
    let wanted = format!("@{}", bot.to_ascii_lowercase());
    let lower = text.to_ascii_lowercase();
    let mut kept = String::new();
    let mut found = false;
    let mut at = 0;
    while let Some(offset) = lower[at..].find(&wanted) {
        let start = at + offset;
        let end = start + wanted.len();
        let whole = !lower[end..]
            .chars()
            .next()
            .is_some_and(|next| next.is_ascii_alphanumeric() || next == '_');
        kept.push_str(&text[at..start]);
        if whole {
            found = true;
            kept.push(' ');
        } else {
            kept.push_str(&text[start..end]);
        }
        at = end;
    }
    kept.push_str(&text[at..]);
    (found, kept.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The chat a place means, and the message to answer there, if any.
pub(crate) fn target(place: &str, owner: i64) -> Option<(i64, Option<i64>)> {
    if place == OWNER_DIRECT {
        return Some((owner, None));
    }
    match place.split_once('/') {
        Some((chat, message)) => Some((chat.parse().ok()?, Some(message.parse().ok()?))),
        None => Some((place.parse().ok()?, None)),
    }
}

/// Splits `text` into rich messages Telegram takes, between blocks where it can. Each line counts
/// as if it were long, so a message of many short lines stays under Telegram's count of blocks
/// as well. Blank text gives no message.
pub(crate) fn pieces(text: &str) -> Vec<String> {
    let measure = Measure {
        char: char::len_utf16,
        line: RICH_LINE,
    };
    markdown::pieces(text, RICH_PIECE, measure)
}
