//! Discord through the Gateway, so no public address is needed. The assistant hears the owner's
//! direct messages to the bot and the owner's mentions of it in servers, and answers each where it
//! was said. Nobody else is heard.

use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt;
use std::mem;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Place;
use dotori_secret::Secret;
use futures_util::SinkExt;
use futures_util::StreamExt;
use reqwest::Client;
use reqwest::Method;
use reqwest::RequestBuilder;
use reqwest::StatusCode;
use reqwest::header::AUTHORIZATION;
use reqwest::header::CONTENT_TYPE;
use reqwest::header::RETRY_AFTER;
use reqwest::multipart::Form;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::tungstenite::Message;

use crate::backoff::Backoff;
use crate::channel::card;
use crate::channel::card::Card;
use crate::channel::card::Cards;
use crate::channel::card::Posted;
use crate::channel::card::Press;
use crate::channel::card::Refusals;
use crate::channel::files;
use crate::channel::files::Arrival;
use crate::channel::files::Arrivals;
use crate::channel::files::Offered;
use crate::channel::files::Outgoing;
use crate::channel::files::Unsent;
use crate::channel::naming::RoomName;

mod names;

use crate::channel::link;
use crate::channel::link::Block;
use crate::channel::link::Link;
use crate::channel::link::Pace;
use crate::channel::room;
use crate::channel::room::Listed;
use crate::channel::room::Page;
use crate::channel::room::Rooms;
use crate::channel::room::Said;
use crate::channel::room::Speaker;
use names::Named;
use names::Names;

/// The channel id of Discord.
pub const DISCORD: &str = "discord";
/// Where the HTTP API lives.
pub const API_BASE: &str = "https://discord.com/api/v10";
/// The place in Discord that only the owner reads: the owner's direct messages with the bot.
pub const OWNER_DIRECT: &str = "@owner";
const INTENTS: u64 = (1 << 0) | (1 << 9) | (1 << 12) | (1 << 15);
const CONTENT_INTENT: u64 = 1 << 18;
const CONTENT_INTENT_LIMITED: u64 = 1 << 19;
const CHANGEABLE_INTENTS: u64 = (1 << 13) | (1 << 15) | CONTENT_INTENT_LIMITED;
const TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_WAIT: Duration = Duration::from_secs(30);
const MAX_WAIT: Duration = Duration::from_secs(60);
const STEADY: Duration = Duration::from_secs(30);
const PIECE: usize = 2000;
const SERVER_WAIT: Duration = Duration::from_secs(5);
const SERVER_FRESH: Duration = Duration::from_secs(10 * 60);
const SERVERS_KEPT: usize = 256;
const SEND_TRIES: usize = 4;
const SENT_MOST: u64 = 100 << 20;
const BASE_MOST: u64 = 10 << 20;
const UPLOAD_WAIT: Duration = Duration::from_secs(10 * 60);
const ROW: usize = 5;
const ROWS: usize = 5;
const LOOKUPS: usize = 3;
const UNCOUNTED: &str = "this Discord server, whose members could not be counted";
const DISCORD_EPOCH_MS: i64 = 1_420_070_400_000;
const SERVERS_LISTED: usize = 20;
const ROOMS_LISTED: usize = 300;
const OWNER_ROOM: &str = "direct messages with the owner";
const SOME_OF_SERVER: &str = "the part of this Discord server that can see this room";
const VIEW_CHANNEL: u64 = 1 << 10;
const ADMINISTRATOR: u64 = 1 << 3;

/// What the Discord channel needs. The owner is the one Discord user id whose messages are
/// heard.
#[derive(Clone, Debug)]
pub struct DiscordConfig {
    pub token: Secret<String>,
    pub owner: String,
    pub api_base: String,
    pub pace: Pace,
}

impl DiscordConfig {
    pub fn new(token: impl Into<Secret<String>>, owner: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            owner: owner.into(),
            api_base: String::from(API_BASE),
            pace: Pace::default(),
        }
    }
}

/// The Discord channel.
pub struct DiscordChannel {
    id: ChannelId,
    owner: String,
    token: Secret<String>,
    base: String,
    client: Client,
    direct: Mutex<Option<String>>,
    servers: Mutex<HashMap<String, (Instant, Audience)>>,
    owner_name: Mutex<Option<String>>,
    me: Mutex<Option<String>>,
    names: Mutex<Names>,
    presses: Mutex<Option<mpsc::UnboundedSender<Press>>>,
    refusals: Refusals,
    pace: Pace,
    link: watch::Sender<Link>,
}

impl fmt::Debug for DiscordChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscordChannel").finish_non_exhaustive()
    }
}

#[derive(Debug)]
enum Failed {
    Blocked(Block, String),
    Passing(String, Option<Duration>),
    /// Discord said the bot may not see it, or that it is not there.
    Refused(String),
    /// Discord took what was sent as larger than it allows.
    TooLarge(String),
}

enum Ended {
    Again,
    InboxClosed,
}

#[derive(Clone, Debug, Default)]
struct Session {
    id: String,
    url: String,
    seq: Option<u64>,
}

/// Who the bot is: its user id and, in each server, the role Discord made for it, which the
/// owner may mention in its place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Bot {
    pub(crate) id: String,
    pub(crate) roles: HashSet<String>,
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

impl DiscordChannel {
    pub fn new(config: DiscordConfig) -> Result<Self, ChannelError> {
        let client = Client::builder().build().map_err(|error| ChannelError {
            detail: error.to_string(),
        })?;
        Ok(Self {
            id: ChannelId::parse(DISCORD).map_err(|error| ChannelError {
                detail: error.to_string(),
            })?,
            owner: config.owner,
            token: config.token,
            base: config.api_base.trim_end_matches('/').to_owned(),
            client,
            direct: Mutex::new(None),
            servers: Mutex::new(HashMap::new()),
            owner_name: Mutex::new(None),
            me: Mutex::new(None),
            names: Mutex::new(Names::new()),
            presses: Mutex::new(None),
            refusals: Refusals::default(),
            pace: config.pace,
            link: watch::Sender::new(Link::Starting),
        })
    }

    /// Whether Message Content Intent is on for the bot, as its application's flags say. Asking
    /// takes no gateway connection, so it can be asked often.
    pub async fn content_intent(&self) -> Result<bool, ChannelError> {
        let flags = self.flags(None).await.map_err(failed)?;
        Ok(flags & (CONTENT_INTENT | CONTENT_INTENT_LIMITED) != 0)
    }

    async fn turn_on_content_intent(&self) -> bool {
        let Ok(flags) = self.flags(None).await else {
            return false;
        };
        if flags & (CONTENT_INTENT | CONTENT_INTENT_LIMITED) != 0 {
            return true;
        }
        let wanted = (flags & CHANGEABLE_INTENTS) | CONTENT_INTENT_LIMITED;
        self.flags(Some(wanted))
            .await
            .is_ok_and(|now| now & CONTENT_INTENT_LIMITED != 0)
    }

    async fn flags(&self, set: Option<u64>) -> Result<u64, Failed> {
        let application = match set {
            None => self.call(Method::GET, "/applications/@me", None).await?,
            Some(flags) => {
                self.call(
                    Method::PATCH,
                    "/applications/@me",
                    Some(json!({ "flags": flags })),
                )
                .await?
            }
        };
        Ok(application
            .get("flags")
            .and_then(Value::as_u64)
            .unwrap_or_default())
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value, Failed> {
        self.call_as(method, path, path, body).await
    }

    async fn call_as(
        &self,
        method: Method,
        path: &str,
        label: &str,
        body: Option<Value>,
    ) -> Result<Value, Failed> {
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .timeout(TIMEOUT)
            .header(AUTHORIZATION, format!("Bot {}", self.token.expose()));
        if let Some(body) = body {
            request = request
                .header(CONTENT_TYPE, "application/json")
                .body(body.to_string());
        }
        Self::answer(label, request).await
    }

    async fn answer(label: &str, request: RequestBuilder) -> Result<Value, Failed> {
        let response = request.send().await.map_err(|error| {
            Failed::Passing(
                format!("{label} unreachable: {}", error.without_url()),
                None,
            )
        })?;
        let status = response.status();
        let waited = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|after| after.to_str().ok())
            .and_then(|after| after.trim().parse::<f64>().ok())
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map(Duration::from_secs_f64);
        let text = response.text().await.map_err(|error| {
            Failed::Passing(
                format!("{label} answered oddly: {}", error.without_url()),
                None,
            )
        })?;
        let reply: Value = if text.trim().is_empty() {
            Value::Null
        } else {
            match serde_json::from_str(&text) {
                Ok(reply) => reply,
                Err(_) if !status.is_success() => Value::Null,
                Err(error) => {
                    return Err(Failed::Passing(
                        format!("{label} answered oddly: {error}"),
                        None,
                    ));
                }
            }
        };
        if status.is_success() {
            return Ok(reply);
        }
        let detail = format!(
            "{label} failed ({status}): {}",
            reply
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("no reason given")
        );
        if status == StatusCode::UNAUTHORIZED {
            return Err(Failed::Blocked(Block::Token, detail));
        }
        if status == StatusCode::FORBIDDEN || status == StatusCode::NOT_FOUND {
            return Err(Failed::Refused(detail));
        }
        if status == StatusCode::PAYLOAD_TOO_LARGE {
            return Err(Failed::TooLarge(detail));
        }
        let after = reply
            .get("retry_after")
            .and_then(Value::as_f64)
            .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
            .map(Duration::from_secs_f64)
            .or(waited);
        Err(Failed::Passing(detail, after))
    }

    async fn listen(&self, inbox: Arc<dyn Inbox>) -> Result<(), ChannelError> {
        let mut lost = Backoff::new(self.pace.first, self.pace.most);
        let mut turned = Backoff::new(self.pace.blocked_first, self.pace.blocked_most);
        let mut session: Option<Session> = None;
        let mut bot = Bot::default();
        let mut intent_seen_on = false;
        let arrivals = Arrivals::start(inbox);
        loop {
            let started = Instant::now();
            let ended = self.session(&mut session, &mut bot, &arrivals).await;
            if *self.link.borrow() == Link::Up {
                if started.elapsed() >= STEADY {
                    lost.reset();
                }
                turned.reset();
                intent_seen_on = false;
            }
            match ended {
                Ok(Ended::InboxClosed) => return Ok(()),
                Err(Failed::Blocked(Block::ContentIntent, _))
                    if !intent_seen_on && self.turn_on_content_intent().await =>
                {
                    intent_seen_on = true;
                    session = None;
                    lost.wait(None).await;
                }
                Err(Failed::Blocked(block, detail)) => {
                    eprintln!("dotori: Discord: {detail}");
                    link::say(&self.link, Link::Blocked(block));
                    session = None;
                    if block == Block::ContentIntent && !intent_seen_on {
                        self.until_content_intent().await;
                        intent_seen_on = true;
                    } else {
                        turned.wait(None).await;
                    }
                }
                Ok(Ended::Again) => {
                    link::say(&self.link, Link::Retrying);
                    lost.wait(None).await;
                }
                Err(Failed::Passing(detail, after)) => self.retry(&mut lost, &detail, after).await,
                Err(Failed::Refused(detail) | Failed::TooLarge(detail)) => {
                    self.retry(&mut lost, &detail, None).await;
                }
            }
        }
    }

    async fn retry(&self, lost: &mut Backoff, detail: &str, after: Option<Duration>) {
        if *self.link.borrow() != Link::Retrying {
            eprintln!("dotori: Discord: {detail}");
        }
        link::say(&self.link, Link::Retrying);
        lost.wait(after).await;
    }

    async fn until_content_intent(&self) {
        loop {
            time::sleep(self.pace.look).await;
            match self.flags(None).await {
                Ok(flags) if flags & (CONTENT_INTENT | CONTENT_INTENT_LIMITED) != 0 => return,
                Err(Failed::Blocked(Block::Token, _)) => return,
                _ => {}
            }
        }
    }

    async fn session(
        &self,
        session: &mut Option<Session>,
        bot: &mut Bot,
        arrivals: &Arrivals,
    ) -> Result<Ended, Failed> {
        let url = match session {
            Some(resumed) => resumed.url.clone(),
            None => {
                let gateway = self.call(Method::GET, "/gateway/bot", None).await?;
                let limit = gateway.get("session_start_limit");
                if limit
                    .and_then(|limit| limit.get("remaining"))
                    .and_then(Value::as_u64)
                    == Some(0)
                {
                    let reset = limit
                        .and_then(|limit| limit.get("reset_after"))
                        .and_then(Value::as_u64)
                        .map(Duration::from_millis);
                    return Err(Failed::Passing(
                        String::from("no new gateway sessions are left for today"),
                        reset,
                    ));
                }
                gateway
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Failed::Passing(String::from("no gateway address"), None))?
                    .to_owned()
            }
        };
        let address = format!("{}/?v=10&encoding=json", url.trim_end_matches('/'));
        let (mut socket, _) =
            time::timeout(CONNECT_WAIT, tokio_tungstenite::connect_async(address))
                .await
                .map_err(|_| Failed::Passing(String::from("gateway did not open in time"), None))?
                .map_err(|error| Failed::Passing(format!("gateway unreachable: {error}"), None))?;
        let gone = |error: tokio_tungstenite::tungstenite::Error| {
            Failed::Passing(format!("gateway failed: {error}"), None)
        };
        let hello = loop {
            let frame = time::timeout(CONNECT_WAIT, socket.next())
                .await
                .map_err(|_| Failed::Passing(String::from("gateway said no hello"), None))?
                .ok_or_else(|| Failed::Passing(String::from("gateway closed"), None))?
                .map_err(gone)?;
            if let Message::Text(text) = frame {
                let hello: Value = serde_json::from_str(text.as_str()).unwrap_or(Value::Null);
                if hello.get("op").and_then(Value::as_u64) == Some(10) {
                    break hello;
                }
            }
        };
        let every = hello
            .pointer("/d/heartbeat_interval")
            .and_then(Value::as_u64)
            .filter(|every| *every > 0)
            .map_or(Duration::from_secs(40), Duration::from_millis);
        let opening = match session {
            Some(resumed) => json!({ "op": 6, "d": {
                "token": self.token.expose(),
                "session_id": resumed.id,
                "seq": resumed.seq,
            } }),
            None => json!({ "op": 2, "d": {
                "token": self.token.expose(),
                "intents": INTENTS,
                "properties": { "os": std::env::consts::OS, "browser": "dotori", "device": "dotori" },
            } }),
        };
        socket
            .send(Message::text(opening.to_string()))
            .await
            .map_err(gone)?;
        let mut beat = time::interval_at(time::Instant::now() + every / 2, every);
        beat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut answered = true;
        loop {
            let frame = tokio::select! {
                biased;
                frame = socket.next() => frame,
                _ = beat.tick() => {
                    if !answered {
                        return Ok(Ended::Again);
                    }
                    answered = false;
                    let seq = session.as_ref().and_then(|now| now.seq);
                    socket
                        .send(Message::text(json!({ "op": 1, "d": seq }).to_string()))
                        .await
                        .map_err(gone)?;
                    continue;
                }
            };
            let frame = match frame {
                Some(Ok(frame)) => frame,
                Some(Err(error)) => return Err(gone(error)),
                None => return Ok(Ended::Again),
            };
            let text = match frame {
                Message::Text(text) => text,
                Message::Close(close) => {
                    let code = close.map_or(0, |close| u16::from(close.code));
                    return closed(code, session);
                }
                _ => continue,
            };
            let event: Value = serde_json::from_str(text.as_str()).unwrap_or(Value::Null);
            if let Some(seq) = event.get("s").and_then(Value::as_u64)
                && let Some(now) = session.as_mut()
            {
                now.seq = Some(seq);
            }
            match event.get("op").and_then(Value::as_u64) {
                Some(11) => answered = true,
                Some(1) => {
                    let seq = session.as_ref().and_then(|now| now.seq);
                    socket
                        .send(Message::text(json!({ "op": 1, "d": seq }).to_string()))
                        .await
                        .map_err(gone)?;
                }
                Some(7) => return Ok(Ended::Again),
                Some(9) => {
                    if event.get("d").and_then(Value::as_bool) != Some(true) {
                        *session = None;
                    }
                    return Ok(Ended::Again);
                }
                Some(0) => {}
                _ => continue,
            }
            let data = event.get("d").unwrap_or(&Value::Null);
            if let Some(kind) = event.get("t").and_then(Value::as_str) {
                self.names.lock().expect("unpoisoned").heard(kind, data);
            }
            match event.get("t").and_then(Value::as_str) {
                Some("RESUMED") => link::say(&self.link, Link::Up),
                Some("READY") => {
                    link::say(&self.link, Link::Up);
                    bot.id = data
                        .pointer("/user/id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    if !bot.id.is_empty() {
                        *self.me.lock().expect("unpoisoned") = Some(bot.id.clone());
                    }
                    *session = Some(Session {
                        id: data
                            .get("session_id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                        url: data
                            .get("resume_gateway_url")
                            .and_then(Value::as_str)
                            .unwrap_or(&url)
                            .to_owned(),
                        seq: event.get("s").and_then(Value::as_u64),
                    });
                }
                Some("GUILD_CREATE" | "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE") => {
                    let roles = data
                        .get("roles")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .chain(data.get("role"));
                    for role in roles {
                        if role.pointer("/tags/bot_id").and_then(Value::as_str) == Some(&bot.id)
                            && let Some(id) = role.get("id").and_then(Value::as_str)
                        {
                            bot.roles.insert(id.to_owned());
                        }
                    }
                }
                Some("MESSAGE_CREATE") => {
                    let Some(arrived) = read(data, &self.owner, bot) else {
                        continue;
                    };
                    *self.owner_name.lock().expect("unpoisoned") = Some(arrived.name.clone());
                    let audience = match &arrived.server {
                        Some(server) => self.audience(server).await,
                        None => {
                            self.names
                                .lock()
                                .expect("unpoisoned")
                                .direct(&arrived.place);
                            Audience::Owner
                        }
                    };
                    let arrival = Arrival {
                        id: ExternalMessageId::new(arrived.id),
                        place: Place::new(arrived.place),
                        sender_id: ExternalUserId::new(self.owner.clone()),
                        sender_name: arrived.name,
                        audience,
                        text: arrived.text,
                        files: arrived
                            .files
                            .into_iter()
                            .map(|file| {
                                let from = Ok(self.client.get(file.url));
                                Offered::ready(file.name, file.size, from)
                            })
                            .collect(),
                    };
                    if arrivals.push(arrival).await.is_err() {
                        return Ok(Ended::InboxClosed);
                    }
                }
                Some("INTERACTION_CREATE") => {
                    if let Some(clicked) = clicked(data) {
                        self.pressed(clicked).await;
                    }
                }
                _ => {}
            }
        }
    }

    async fn pressed(&self, clicked: Clicked) {
        let owner = clicked.user == self.owner;
        let answer = if owner {
            *self.owner_name.lock().expect("unpoisoned") = Some(clicked.name.clone());
            json!({ "type": 6 })
        } else if !self.refusals.first(&clicked.message, &clicked.user) {
            json!({ "type": 6 })
        } else {
            let name = self
                .owner_name
                .lock()
                .expect("unpoisoned")
                .clone()
                .unwrap_or_else(|| self.owner.clone());
            json!({ "type": 4, "data": {
                "content": card::only_owner(&name),
                "flags": 1 << 6,
                "allowed_mentions": { "parse": [] },
            } })
        };
        let path = format!(
            "/interactions/{}/{}/callback",
            clicked.id,
            clicked.token.expose()
        );
        if let Err(
            Failed::Blocked(_, detail) | Failed::Passing(detail, _) | Failed::Refused(detail),
        ) = self
            .call_as(
                Method::POST,
                &path,
                "the interaction callback",
                Some(answer),
            )
            .await
        {
            eprintln!("dotori: Discord: {detail}");
        }
        if !owner {
            return;
        }
        let Some((tag, button)) = card::pressed(&clicked.value) else {
            return;
        };
        if let Some(presses) = self.presses.lock().expect("unpoisoned").as_ref() {
            let _ = presses.send(Press {
                tag,
                button,
                posted: Posted {
                    room: clicked.channel,
                    message: clicked.message,
                },
            });
        }
    }

    async fn audience(&self, server: &str) -> Audience {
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

    async fn room_of(&self, place: &str) -> Option<RoomName> {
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

    async fn direct_channel(&self) -> Result<String, Failed> {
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

    async fn send(&self, channel: &str, body: Value) -> Result<Value, Failed> {
        self.patiently(Method::POST, &format!("/channels/{channel}/messages"), body)
            .await
    }

    async fn send_files(
        &self,
        channel: &str,
        answering: Option<&str>,
        ready: &[Outgoing],
    ) -> Vec<Unsent> {
        match self.upload(channel, answering, ready).await {
            Ok(()) => return Vec::new(),
            Err(Upload::TooLarge) if ready.len() > 1 => {}
            Err(Upload::TooLarge) => return vec![ready[0].unsent(too_large())],
            Err(Upload::Failed(detail)) => {
                return ready
                    .iter()
                    .map(|file| file.unsent(detail.clone()))
                    .collect();
            }
        }
        let mut unsent = Vec::new();
        for (n, file) in ready.iter().enumerate() {
            let answering = answering.filter(|_| n == 0);
            match self
                .upload(channel, answering, std::slice::from_ref(file))
                .await
            {
                Ok(()) => {}
                Err(Upload::TooLarge) => unsent.push(file.unsent(too_large())),
                Err(Upload::Failed(detail)) => unsent.push(file.unsent(detail)),
            }
        }
        unsent
    }

    async fn upload(
        &self,
        channel: &str,
        answering: Option<&str>,
        files: &[Outgoing],
    ) -> Result<(), Upload> {
        let path = format!("/channels/{channel}/messages");
        let mut tries = 1;
        loop {
            let mut payload = json!({
                "allowed_mentions": { "parse": [] },
                "attachments": files
                    .iter()
                    .enumerate()
                    .map(|(n, file)| json!({ "id": n, "filename": file.name }))
                    .collect::<Vec<_>>(),
            });
            if let Some(message) = answering {
                payload["message_reference"] =
                    json!({ "message_id": message, "fail_if_not_exists": false });
            }
            let mut form = Form::new().text("payload_json", payload.to_string());
            for (n, file) in files.iter().enumerate() {
                let part = file
                    .part()
                    .await
                    .map_err(|unsent| Upload::Failed(unsent.reason))?;
                form = form.part(format!("files[{n}]"), part);
            }
            let request = self
                .client
                .post(format!("{}{path}", self.base))
                .timeout(UPLOAD_WAIT)
                .header(AUTHORIZATION, format!("Bot {}", self.token.expose()))
                .multipart(form);
            match Self::answer(&path, request).await {
                Ok(_) => return Ok(()),
                Err(Failed::Passing(_, Some(after))) if after <= MAX_WAIT && tries < SEND_TRIES => {
                    tries += 1;
                    time::sleep(after).await;
                }
                Err(Failed::TooLarge(_)) => return Err(Upload::TooLarge),
                Err(failed) => return Err(Upload::Failed(detail(failed))),
            }
        }
    }

    async fn patiently(&self, method: Method, path: &str, body: Value) -> Result<Value, Failed> {
        let mut tries = 1;
        loop {
            match self.call(method.clone(), path, Some(body.clone())).await {
                Err(Failed::Passing(_, Some(after))) if after <= MAX_WAIT && tries < SEND_TRIES => {
                    tries += 1;
                    time::sleep(after).await;
                }
                done => return done,
            }
        }
    }
}

fn closed(code: u16, session: &mut Option<Session>) -> Result<Ended, Failed> {
    match code {
        4004 => Err(Failed::Blocked(
            Block::Token,
            String::from("Discord did not accept the bot token"),
        )),
        4014 => Err(Failed::Blocked(
            Block::ContentIntent,
            String::from(
                "turn on Message Content Intent for the bot in the Discord Developer Portal",
            ),
        )),
        4010..=4013 => Err(Failed::Blocked(
            Block::Refused,
            format!("Discord refused the connection ({code})"),
        )),
        4007 | 4009 => {
            *session = None;
            Ok(Ended::Again)
        }
        _ => Ok(Ended::Again),
    }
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
    let mut found = false;
    let mut kept = text.to_owned();
    let tokens = [format!("<@{}>", bot.id), format!("<@!{}>", bot.id)]
        .into_iter()
        .chain(bot.roles.iter().map(|role| format!("<@&{role}>")));
    for token in tokens {
        if kept.contains(&token) {
            found = true;
            kept = kept.replace(&token, " ");
        }
    }
    (found, kept.split_whitespace().collect::<Vec<_>>().join(" "))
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

/// Splits `text` into messages Discord takes, at line breaks where it can. Blank text gives no
/// message.
pub(crate) fn pieces(text: &str) -> Vec<String> {
    let count = |text: &str| text.chars().count();
    let mut pieces = Vec::new();
    let mut current = String::new();
    for line in text.split_inclusive('\n') {
        if count(&current) + count(line) > PIECE && !current.is_empty() {
            pieces.push(mem::take(&mut current));
        }
        let mut rest = line;
        while count(rest) > PIECE {
            let cut = rest
                .char_indices()
                .nth(PIECE)
                .map_or(rest.len(), |(at, _)| at);
            pieces.push(rest[..cut].to_owned());
            rest = &rest[cut..];
        }
        current.push_str(rest);
    }
    pieces.push(current);
    pieces.retain(|piece| !piece.trim().is_empty());
    pieces
}

impl Channel for DiscordChannel {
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
            let (channel, answering) = target(place.as_str()).ok_or_else(|| ChannelError {
                detail: format!("{} is not a Discord channel", place.as_str()),
            })?;
            let channel = match channel {
                Some(channel) => channel,
                None => self.direct_channel().await.map_err(failed)?,
            };
            let pieces = pieces(content.as_str());
            for (n, piece) in pieces.iter().enumerate() {
                let mut body = json!({
                    "content": piece,
                    "allowed_mentions": { "parse": [] },
                    "flags": 1 << 2,
                });
                if n == 0
                    && let Some(message) = &answering
                {
                    body["message_reference"] =
                        json!({ "message_id": message, "fail_if_not_exists": false });
                }
                self.send(&channel, body).await.map_err(failed)?;
            }
            let answering = answering.filter(|_| pieces.is_empty());
            let mut unsent = Vec::new();
            let mut ready = Vec::new();
            for attachment in content.attachments() {
                match Outgoing::of(attachment).await.and_then(|file| {
                    file.over(SENT_MOST, "Discord")?;
                    Ok(file)
                }) {
                    Ok(file) => ready.push(file),
                    Err(not) => unsent.push(not),
                }
            }
            if !ready.is_empty() {
                unsent.extend(
                    self.send_files(&channel, answering.as_deref(), &ready)
                        .await,
                );
            }
            files::delivered(unsent)
        })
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

fn snowflake(text: &str) -> bool {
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

fn refused(failed: Failed) -> ChannelError {
    match failed {
        Failed::Refused(detail) => ChannelError {
            detail: format!(
                "{detail}; the bot needs View Channels and Read Message History in that room, \
                 or the room is gone"
            ),
        },
        failed => self::failed(failed),
    }
}

impl Cards for DiscordChannel {
    fn post(&self, place: Place, card: Card) -> BoxFuture<'_, Result<Posted, ChannelError>> {
        Box::pin(async move {
            let (channel, answering) = target(place.as_str()).ok_or_else(|| ChannelError {
                detail: format!("{} is not a Discord channel", place.as_str()),
            })?;
            let channel = match channel {
                Some(channel) => channel,
                None => self.direct_channel().await.map_err(failed)?,
            };
            let mut body = card_message(Some(&card), None);
            body["flags"] = json!(1 << 2);
            if let Some(message) = &answering {
                body["message_reference"] =
                    json!({ "message_id": message, "fail_if_not_exists": false });
            }
            let sent = self.send(&channel, body).await.map_err(failed)?;
            let message = sent
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| ChannelError {
                    detail: String::from("Discord gave the card no message id"),
                })?
                .to_owned();
            Ok(Posted {
                room: channel,
                message,
            })
        })
    }

    fn settle(
        &self,
        posted: Posted,
        card: Option<Card>,
        said: String,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            let path = format!("/channels/{}/messages/{}", posted.room, posted.message);
            self.patiently(
                Method::PATCH,
                &path,
                card_message(card.as_ref(), Some(&said)),
            )
            .await
            .map(drop)
            .map_err(failed)
        })
    }

    fn presses(&self) -> mpsc::UnboundedReceiver<Press> {
        let (presses, heard) = mpsc::unbounded_channel();
        *self.presses.lock().expect("unpoisoned") = Some(presses);
        heard
    }

    fn direct_place(&self) -> Option<Place> {
        Some(Place::new(OWNER_DIRECT))
    }

    fn room(&self, place: Place) -> BoxFuture<'_, Option<RoomName>> {
        Box::pin(async move { self.room_of(place.as_str()).await })
    }

    fn link(&self) -> watch::Receiver<Link> {
        self.link.subscribe()
    }
}

fn failed(failed: Failed) -> ChannelError {
    ChannelError {
        detail: detail(failed),
    }
}

fn detail(failed: Failed) -> String {
    match failed {
        Failed::Blocked(_, detail)
        | Failed::Passing(detail, _)
        | Failed::Refused(detail)
        | Failed::TooLarge(detail) => detail,
    }
}

enum Upload {
    /// Discord took the files as larger than the room allows.
    TooLarge,
    Failed(String),
}

fn too_large() -> String {
    format!(
        "Discord takes files from bots up to {}, or more in a boosted server",
        files::megabytes(BASE_MOST)
    )
}

#[cfg(test)]
#[path = "discord.test.rs"]
mod tests;
