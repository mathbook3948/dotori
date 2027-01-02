//! Telegram through the Bot API with long polling, so no public address is needed. The assistant
//! hears the owner's private messages to the bot and the owner's mentions of it in groups, and
//! answers each in its chat. Nobody else is heard.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Attachment;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::ImageFormat;
use dotori_core::message::Place;
use dotori_link::room::RoomName;
use dotori_secret::Secret;
use reqwest::Client;
use reqwest::RequestBuilder;
use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use reqwest::multipart::Form;
use serde_json::Value;
use serde_json::json;
use tokio::sync::watch;
use tokio::time;

use super::ear::Ear;
use crate::backoff::Backoff;
use crate::channel::again::NotTaken;
use crate::channel::again::again;
use crate::channel::card;
use crate::channel::card::OnlyOwner;
use crate::channel::card::Posted;
use crate::channel::card::Press;
use crate::channel::card::Refusals;
use crate::channel::earlier::Earlier;
use crate::channel::earlier::HeardBefore;
use crate::channel::earlier::Nothing;
use crate::channel::earlier::said_late;
use crate::channel::files;
use crate::channel::files::Arrival;
use crate::channel::files::Arrivals;
use crate::channel::files::Offered;
use crate::channel::files::Outgoing;
use crate::channel::files::Unsent;
use crate::channel::link;
use crate::channel::link::Block;
use crate::channel::link::Link;
use crate::channel::link::Pace;
use crate::channel::naming::Kept;
use crate::channel::room::Rooms;
use crate::channel::written;
use messages::Bot;
use messages::Sent;
use messages::clicked;
use messages::pieces;
use messages::read;
use messages::target;

mod cards;
mod messages;

/// The channel id of Telegram.
pub const TELEGRAM: &str = "telegram";
/// Where the Bot API lives.
pub const API_BASE: &str = "https://api.telegram.org";
/// The place in Telegram that only the owner reads: the owner's private chat with the bot.
pub const OWNER_DIRECT: &str = "@owner";
const POLL_SECONDS: u64 = 50;
const POLL_MARGIN: Duration = Duration::from_secs(15);
const TIMEOUT: Duration = Duration::from_secs(30);
const STEADY: Duration = Duration::from_secs(30);
const PIECE: usize = 4000;
const RICH_PIECE: usize = 30_000;
const RICH_LINE: usize = 120;
const TITLE_FRESH: Duration = Duration::from_secs(10 * 60);
const CONFLICT_WAIT: Duration = Duration::from_secs(30);
const LATE_SECONDS: i64 = 60;
const BUTTONS: usize = 25;
// ast-grep-ignore
// Official Bot API limits; a local Bot API server drops the fetch limit and sends up to 2000 MB.
const FETCHED_MOST: u64 = 20 << 20;
const SENT_MOST: u64 = 50 << 20;
const PHOTO_MOST: u64 = 10 << 20;
const UPLOAD_WAIT: Duration = Duration::from_secs(10 * 60);
const UNCOUNTED: &str = "this Telegram group, whose members could not be counted";

/// What the Telegram channel needs. The owner is the one Telegram user id whose messages are
/// heard.
#[derive(Clone, Debug)]
pub struct TelegramConfig {
    pub token: Secret<String>,
    pub owner: i64,
    /// What someone else is told when they press a button of the owner's card.
    pub only_owner: OnlyOwner,
    pub api_base: String,
    pub pace: Pace,
    /// What was heard here before, on any PC.
    pub before: Arc<dyn HeardBefore>,
}

impl TelegramConfig {
    pub fn new(token: impl Into<Secret<String>>, owner: i64, only_owner: OnlyOwner) -> Self {
        Self {
            token: token.into(),
            owner,
            only_owner,
            api_base: String::from(API_BASE),
            pace: Pace::default(),
            before: Arc::new(Nothing),
        }
    }
}

/// The Telegram channel.
pub struct TelegramChannel {
    id: ChannelId,
    owner: i64,
    only_owner: OnlyOwner,
    token: Secret<String>,
    base: String,
    client: Client,
    owner_name: Mutex<Option<String>>,
    titles: Mutex<Kept<i64, String>>,
    presses: Ear<Press>,
    refusals: Refusals,
    pace: Pace,
    before: Arc<dyn HeardBefore>,
    link: watch::Sender<Link>,
}

impl fmt::Debug for TelegramChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TelegramChannel").finish_non_exhaustive()
    }
}

#[derive(Debug)]
enum Failed {
    Blocked(Block, String),
    Passing(String, Option<Duration>),
    /// No connection opened, so nothing was sent.
    Unreached(String),
    Conflict(String),
    Refused(String),
}

impl NotTaken for Failed {
    fn again(&self, next: Duration) -> Option<Duration> {
        match self {
            Self::Unreached(_) => Some(next),
            Self::Passing(_, after) => *after,
            _ => None,
        }
    }
}

impl TelegramChannel {
    pub fn new(config: TelegramConfig) -> Result<Self, ChannelError> {
        let client = dotori_http::client()
            .build()
            .map_err(|error| ChannelError {
                detail: error.to_string(),
            })?;
        Ok(Self {
            id: ChannelId::parse(TELEGRAM).map_err(|error| ChannelError {
                detail: error.to_string(),
            })?,
            owner: config.owner,
            only_owner: config.only_owner,
            token: config.token,
            base: config.api_base.trim_end_matches('/').to_owned(),
            client,
            owner_name: Mutex::new(None),
            titles: Mutex::new(Kept::new(TITLE_FRESH)),
            presses: Ear::default(),
            refusals: Refusals::default(),
            pace: config.pace,
            before: config.before,
            link: watch::Sender::new(Link::Starting),
        })
    }

    fn learn_title(&self, chat: &Value) {
        if let (Some(id), Some(title)) = (
            chat.get("id").and_then(Value::as_i64),
            chat.get("title").and_then(Value::as_str),
        ) {
            self.titles
                .lock()
                .expect("unpoisoned")
                .put(id, title.to_owned());
        }
    }

    async fn room_of(&self, place: &str) -> Option<RoomName> {
        let (chat, _) = target(place, self.owner)?;
        if chat == self.owner {
            return Some(RoomName::Direct);
        }
        let known = self.titles.lock().expect("unpoisoned").get(&chat);
        let title = match known {
            Some(title) => title,
            None => {
                let found = self
                    .call("getChat", json!({ "chat_id": chat }), TIMEOUT)
                    .await
                    .ok()?;
                self.learn_title(&found);
                self.titles.lock().expect("unpoisoned").get(&chat)?
            }
        };
        Some(RoomName::Shared {
            group: None,
            name: title,
            thread: None,
        })
    }

    fn offered(&self, sent: Sent) -> Offered {
        if sent.size.is_some_and(|size| size > FETCHED_MOST) {
            return Offered::ready(
                sent.name,
                sent.size,
                Err(format!(
                    "Telegram lets bots fetch files only up to {}",
                    files::megabytes(FETCHED_MOST)
                )),
            );
        }
        let client = self.client.clone();
        let base = self.base.clone();
        let token = self.token.clone();
        let id = sent.id;
        Offered {
            name: sent.name,
            size: sent.size,
            from: Box::pin(async move {
                let found = api(
                    &client,
                    &base,
                    &token,
                    "getFile",
                    json!({ "file_id": id }),
                    TIMEOUT,
                )
                .await
                .map_err(|failed| {
                    format!("Telegram did not say where it is: {}", detail(failed))
                })?;
                let path = found
                    .get("file_path")
                    .and_then(Value::as_str)
                    .ok_or_else(|| String::from("Telegram did not say where it is"))?;
                Ok(client.get(format!("{base}/file/bot{}/{path}", token.expose())))
            }),
            page_means: None,
        }
    }

    async fn call(&self, method: &str, body: Value, wait: Duration) -> Result<Value, Failed> {
        api(&self.client, &self.base, &self.token, method, body, wait).await
    }

    async fn send(&self, method: &str, body: Value) -> Result<Value, Failed> {
        again(|| self.call(method, body.clone(), TIMEOUT)).await
    }
}

async fn api(
    client: &Client,
    base: &str,
    token: &Secret<String>,
    method: &str,
    body: Value,
    wait: Duration,
) -> Result<Value, Failed> {
    let request = client
        .post(format!("{base}/bot{}/{method}", token.expose()))
        .timeout(wait)
        .header(CONTENT_TYPE, "application/json")
        .body(body.to_string());
    answer(method, request).await
}

async fn answer(method: &str, request: RequestBuilder) -> Result<Value, Failed> {
    {
        let response = request.send().await.map_err(|error| {
            let unreached = error.is_connect();
            let detail = format!("{method} unreachable: {}", error.without_url());
            if unreached {
                Failed::Unreached(detail)
            } else {
                Failed::Passing(detail, None)
            }
        })?;
        let status = response.status();
        let text = response.text().await.map_err(|error| {
            Failed::Passing(
                format!("{method} answered oddly: {}", error.without_url()),
                None,
            )
        })?;
        let reply: Value = serde_json::from_str(&text)
            .map_err(|error| Failed::Passing(format!("{method} answered oddly: {error}"), None))?;
        if reply.get("ok").and_then(Value::as_bool) == Some(true) {
            return Ok(reply.get("result").cloned().unwrap_or(Value::Null));
        }
        let detail = format!(
            "{method} failed: {}",
            reply
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("no reason given")
        );
        let after = reply
            .pointer("/parameters/retry_after")
            .and_then(Value::as_u64)
            .map(Duration::from_secs);
        if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND) {
            return Err(Failed::Blocked(Block::Token, detail));
        }
        if status == StatusCode::CONFLICT {
            return Err(Failed::Conflict(detail));
        }
        if status == StatusCode::BAD_REQUEST {
            return Err(Failed::Refused(detail));
        }
        Err(Failed::Passing(detail, after))
    }
}

impl TelegramChannel {
    async fn send_file(
        &self,
        chat: i64,
        answering: Option<i64>,
        attachment: &Attachment,
    ) -> Result<(), Unsent> {
        let file = Outgoing::of(attachment).await?;
        file.over(SENT_MOST, "Telegram")?;
        let photo = matches!(
            attachment.image,
            Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Webp)
        ) && file.size <= PHOTO_MOST;
        if photo {
            match again(|| self.upload("sendPhoto", "photo", chat, answering, &file)).await {
                Ok(_) => return Ok(()),
                Err(Failed::Refused(_)) => {}
                Err(failed) => return Err(file.unsent(detail(failed))),
            }
        }
        again(|| self.upload("sendDocument", "document", chat, answering, &file))
            .await
            .map(drop)
            .map_err(|failed| file.unsent(detail(failed)))
    }

    async fn upload(
        &self,
        method: &str,
        field: &str,
        chat: i64,
        answering: Option<i64>,
        file: &Outgoing,
    ) -> Result<Value, Failed> {
        let part = file
            .part()
            .await
            .map_err(|unsent| Failed::Passing(unsent.reason, None))?;
        let mut form = Form::new().text("chat_id", chat.to_string());
        if let Some(message) = answering {
            form = form.text(
                "reply_parameters",
                json!({ "message_id": message, "allow_sending_without_reply": true }).to_string(),
            );
        }
        let request = self
            .client
            .post(format!("{}/bot{}/{method}", self.base, self.token.expose()))
            .timeout(UPLOAD_WAIT)
            .multipart(form.part(field.to_owned(), part));
        answer(method, request).await
    }

    async fn waiting(&self) -> (i64, HashSet<String>) {
        let seconds = |at: SystemTime| {
            at.duration_since(UNIX_EPOCH).map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            })
        };
        let earlier = self
            .before
            .earlier(&self.id)
            .await
            .unwrap_or_else(|problem| {
                eprintln!("dotori: Telegram: the record could not be read: {problem}");
                Earlier::default()
            });
        let since = if earlier.places.is_empty() {
            seconds(SystemTime::now()).saturating_sub(LATE_SECONDS)
        } else {
            earlier.erased.map_or(0, |erased| seconds(erased) + 1)
        };
        (since, earlier.heard)
    }

    async fn listen(&self, inbox: Arc<dyn Inbox>) -> Result<(), ChannelError> {
        let (since, heard) = self.waiting().await;
        let mut lost = Backoff::new(self.pace.first, self.pace.most);
        let mut turned = Backoff::new(self.pace.blocked_first, self.pace.blocked_most);
        let mut bot: Option<Bot> = None;
        let mut offset: i64 = 0;
        let arrivals = Arrivals::start(inbox);
        loop {
            let started = Instant::now();
            let polled = match &bot {
                None => self.call("getMe", json!({}), TIMEOUT).await.map(|me| {
                    bot = Some(Bot {
                        id: me.get("id").and_then(Value::as_i64).unwrap_or_default(),
                        username: me
                            .get("username")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    });
                    None
                }),
                Some(_) => {
                    let asked = json!({
                        "offset": offset,
                        "timeout": POLL_SECONDS,
                        "allowed_updates": ["message", "callback_query"],
                    });
                    self.call(
                        "getUpdates",
                        asked,
                        Duration::from_secs(POLL_SECONDS) + POLL_MARGIN,
                    )
                    .await
                    .map(Some)
                }
            };
            if started.elapsed() >= STEADY {
                lost.reset();
            }
            let updates = match polled {
                Ok(None) => continue,
                Ok(Some(updates)) => updates,
                Err(Failed::Blocked(block, detail)) => {
                    eprintln!("dotori: Telegram: {detail}");
                    link::say(&self.link, Link::Blocked(block));
                    bot = None;
                    turned.wait(None).await;
                    continue;
                }
                Err(Failed::Conflict(detail)) => {
                    if *self.link.borrow() != Link::Blocked(Block::Elsewhere) {
                        eprintln!(
                            "dotori: Telegram is read elsewhere too, as by another dotori or a webhook: {detail}"
                        );
                    }
                    link::say(&self.link, Link::Blocked(Block::Elsewhere));
                    time::sleep(CONFLICT_WAIT).await;
                    continue;
                }
                Err(failed) => {
                    let after = match failed {
                        Failed::Passing(_, after) => after,
                        _ => None,
                    };
                    let detail = detail(failed);
                    if *self.link.borrow() != Link::Retrying {
                        eprintln!("dotori: Telegram: {detail}");
                    }
                    link::say(&self.link, Link::Retrying);
                    lost.wait(after).await;
                    continue;
                }
            };
            link::say(&self.link, Link::Up);
            lost.reset();
            turned.reset();
            let Some(bot) = &bot else {
                continue;
            };
            for update in updates.as_array().into_iter().flatten() {
                if let Some(id) = update.get("update_id").and_then(Value::as_i64) {
                    offset = offset.max(id + 1);
                }
                if let Some(query) = update.get("callback_query") {
                    self.pressed(query).await;
                    continue;
                }
                if let Some(chat) = update.pointer("/message/chat") {
                    self.learn_title(chat);
                }
                let Some(arrived) =
                    read(update, self.owner, bot, since).filter(|new| !heard.contains(&new.id))
                else {
                    continue;
                };
                *self.owner_name.lock().expect("unpoisoned") = Some(arrived.name.clone());
                let audience = if arrived.private {
                    Audience::Owner
                } else {
                    self.audience(arrived.chat).await
                };
                let arrival = Arrival {
                    id: ExternalMessageId::new(arrived.id),
                    place: Place::new(arrived.place),
                    sender_id: ExternalUserId::new(self.owner.to_string()),
                    sender_name: arrived.name,
                    audience,
                    text: arrived.text,
                    files: arrived
                        .files
                        .into_iter()
                        .map(|sent| self.offered(sent))
                        .collect(),
                    at: said_late(arrived.at),
                };
                if arrivals.push(arrival).is_err() {
                    return Ok(());
                }
            }
        }
    }

    async fn pressed(&self, query: &Value) {
        let Some(id) = query.get("id").and_then(Value::as_str) else {
            return;
        };
        let user = query.pointer("/from/id").and_then(Value::as_i64);
        let owner = user == Some(self.owner);
        let message = format!(
            "{}/{}",
            query.pointer("/message/chat/id").unwrap_or(&Value::Null),
            query.pointer("/message/message_id").unwrap_or(&Value::Null)
        );
        let mut answer = json!({ "callback_query_id": id });
        if !owner
            && let Some(user) = user
            && self.refusals.first(&message, &user.to_string())
        {
            let name = self
                .owner_name
                .lock()
                .expect("unpoisoned")
                .clone()
                .unwrap_or_else(|| self.owner.to_string());
            answer["text"] = json!((self.only_owner)(&name));
        }
        if let Err(
            Failed::Blocked(_, detail)
            | Failed::Passing(detail, _)
            | Failed::Unreached(detail)
            | Failed::Conflict(detail)
            | Failed::Refused(detail),
        ) = self.call("answerCallbackQuery", answer, TIMEOUT).await
        {
            eprintln!("dotori: Telegram: {detail}");
        }
        if !owner {
            return;
        }
        let Some(clicked) = clicked(query) else {
            return;
        };
        *self.owner_name.lock().expect("unpoisoned") = Some(clicked.name.clone());
        let Some((tag, button)) = card::pressed(&clicked.value) else {
            return;
        };
        self.presses.tell(Press {
            tag,
            button,
            posted: Posted {
                room: clicked.chat.to_string(),
                message: clicked.message.to_string(),
            },
        });
    }

    async fn audience(&self, chat: i64) -> Audience {
        match self
            .call("getChatMemberCount", json!({ "chat_id": chat }), TIMEOUT)
            .await
            .ok()
            .and_then(|count| count.as_u64())
        {
            Some(count) => {
                let total = usize::try_from(count.saturating_sub(1)).unwrap_or(usize::MAX);
                if total <= 1 {
                    Audience::Owner
                } else {
                    Audience::People {
                        some: Vec::new(),
                        total,
                    }
                }
            }
            None => Audience::Anyone(String::from(UNCOUNTED)),
        }
    }
}

impl Channel for TelegramChannel {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(self.listen(inbox))
    }

    fn private_place(&self) -> Place {
        Place::new(OWNER_DIRECT)
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            let (chat, answering) =
                target(place.as_str(), self.owner).ok_or_else(|| ChannelError {
                    detail: format!("{} is not a Telegram chat", place.as_str()),
                })?;
            for (n, piece) in pieces(content.as_str()).into_iter().enumerate() {
                let mut body = json!({
                    "chat_id": chat,
                    "rich_message": { "markdown": written::telegram(&piece) },
                });
                if n == 0
                    && let Some(message) = answering
                {
                    body["reply_parameters"] =
                        json!({ "message_id": message, "allow_sending_without_reply": true });
                }
                self.send("sendRichMessage", body).await.map_err(failed)?;
            }
            let mut unsent = Vec::new();
            for attachment in content.attachments() {
                if let Err(not) = self.send_file(chat, answering, attachment).await {
                    unsent.push(not);
                }
            }
            files::delivered(unsent)
        })
    }
}

impl Rooms for TelegramChannel {}

fn failed(failed: Failed) -> ChannelError {
    ChannelError {
        detail: detail(failed),
    }
}

fn detail(failed: Failed) -> String {
    match failed {
        Failed::Blocked(_, detail)
        | Failed::Passing(detail, _)
        | Failed::Unreached(detail)
        | Failed::Conflict(detail)
        | Failed::Refused(detail) => detail,
    }
}

#[cfg(test)]
#[path = "telegram.test.rs"]
mod tests;
