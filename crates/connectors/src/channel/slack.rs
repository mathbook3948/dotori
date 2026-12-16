//! Slack over Socket Mode, so no public address is needed. The assistant hears the owner's direct
//! messages and mentions, and answers a mention in its thread. Nobody else is heard.

mod api;
mod envelope;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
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
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;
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
use crate::channel::link;
use crate::channel::link::Link;
use crate::channel::link::Pace;
use crate::channel::naming;
use crate::channel::naming::Kept;
use crate::channel::naming::Thread;
use crate::channel::room;
use crate::channel::room::Listed;
use crate::channel::room::Page;
use crate::channel::room::Rooms;
use crate::channel::room::Said;
use crate::channel::room::Speaker;
use crate::channel::slack::api::Api;
use crate::channel::slack::api::ApiError;
use crate::channel::slack::api::Conversation;
use crate::channel::slack::envelope::Clicked;
use crate::channel::slack::envelope::Kind;

/// The channel id of Slack.
pub const SLACK: &str = "slack";
/// Where the Web API lives.
pub const API_BASE: &str = "https://slack.com/api";
const STEADY: Duration = Duration::from_secs(30);
const CONNECT_WAIT: Duration = Duration::from_secs(30);
const QUIET: Duration = Duration::from_secs(75);
const NAME_WAIT: Duration = Duration::from_secs(2);
const NAMES_KEPT: usize = 4096;
const ROOM_WAIT: Duration = Duration::from_secs(5);
const ROOM_FRESH: Duration = Duration::from_secs(10 * 60);
const ROOMS_KEPT: usize = 256;
const NAMED: usize = 5;
const GROUP_NAMED: usize = 3;
/// The place in Slack that only the owner reads: the owner's direct messages with dotori.
pub const OWNER_DIRECT: &str = "@owner";
const WORKSPACE: &str = "the Slack workspace";
const UNLISTED: &str = "this Slack conversation, whose members could not be listed";
const OWNER_ROOM: &str = "direct messages with the owner";
const THREAD_MOST: usize = 1000;
const JOINED_PAGES: usize = 5;
const ROOMS_LISTED: usize = 300;
const NO_FILES_READ: &str = "Slack would not hand it over; the Slack app needs the files:read \
                             bot scope";
const NEEDS: &str = "the Slack app needs the channels:history, groups:history, im:history, \
                     mpim:history, channels:read, groups:read, im:read and mpim:read bot scopes, \
                     then installing again";

/// What the Slack channel needs. The app token opens Socket Mode and the bot token speaks.
/// The owner is the one Slack user id whose messages are heard.
#[derive(Clone, Debug)]
pub struct SlackConfig {
    pub app_token: Secret<String>,
    pub bot_token: Secret<String>,
    pub owner: String,
    pub api_base: String,
    pub pace: Pace,
}

impl SlackConfig {
    pub fn new(
        app_token: impl Into<Secret<String>>,
        bot_token: impl Into<Secret<String>>,
        owner: impl Into<String>,
    ) -> Self {
        Self {
            app_token: app_token.into(),
            bot_token: bot_token.into(),
            owner: owner.into(),
            api_base: String::from(API_BASE),
            pace: Pace::default(),
        }
    }
}

/// The Slack channel. It reconnects by itself, and tries again now and then while Slack turns it
/// away.
pub struct SlackChannel {
    id: ChannelId,
    owner: String,
    api: Api,
    names: Mutex<HashMap<String, String>>,
    rooms: Mutex<HashMap<String, (Instant, Audience)>>,
    titles: Mutex<Kept<String, naming::RoomName>>,
    direct: tokio::sync::Mutex<Option<String>>,
    me: tokio::sync::Mutex<Option<String>>,
    presses: Mutex<Option<mpsc::UnboundedSender<Press>>>,
    refusals: Refusals,
    pace: Pace,
    link: watch::Sender<Link>,
}

impl fmt::Debug for SlackChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlackChannel").finish_non_exhaustive()
    }
}

enum Ended {
    InboxClosed,
    Again,
}

impl SlackChannel {
    pub fn new(config: SlackConfig) -> Result<Self, ChannelError> {
        let api = Api::new(config.api_base, config.app_token, config.bot_token)
            .map_err(|detail| ChannelError { detail })?;
        Ok(Self {
            id: ChannelId::parse(SLACK).map_err(|error| ChannelError {
                detail: error.to_string(),
            })?,
            owner: config.owner,
            api,
            names: Mutex::new(HashMap::new()),
            rooms: Mutex::new(HashMap::new()),
            titles: Mutex::new(Kept::new(ROOM_FRESH)),
            direct: tokio::sync::Mutex::new(None),
            me: tokio::sync::Mutex::new(None),
            presses: Mutex::new(None),
            refusals: Refusals::default(),
            pace: config.pace,
            link: watch::Sender::new(Link::Starting),
        })
    }

    async fn listen(&self, inbox: Arc<dyn Inbox>) -> Result<(), ChannelError> {
        let mut lost = Backoff::new(self.pace.first, self.pace.most);
        let mut turned = Backoff::new(self.pace.blocked_first, self.pace.blocked_most);
        let mut bot: Option<String> = None;
        let arrivals = Arrivals::start(inbox);
        loop {
            let started = Instant::now();
            let ended = match &bot {
                Some(bot) => self.session(bot, &arrivals).await,
                None => match self.api.bot_user().await {
                    Ok(found) => {
                        bot = Some(found);
                        continue;
                    }
                    Err(error) => Err(error),
                },
            };
            if started.elapsed() >= STEADY {
                lost.reset();
            }
            if *self.link.borrow() == Link::Up {
                turned.reset();
            }
            match ended {
                Ok(Ended::InboxClosed) => return Ok(()),
                Err(ApiError::Blocked(block, detail)) => {
                    eprintln!("dotori: Slack: {detail}");
                    link::say(&self.link, Link::Blocked(block));
                    bot = None;
                    turned.wait(None).await;
                }
                Ok(Ended::Again) => {
                    link::say(&self.link, Link::Retrying);
                    lost.wait(None).await;
                }
                Err(ApiError::Passing(detail)) => {
                    if *self.link.borrow() != Link::Retrying {
                        eprintln!("dotori: Slack: {detail}");
                    }
                    link::say(&self.link, Link::Retrying);
                    lost.wait(None).await;
                }
            }
        }
    }

    async fn session(&self, bot: &str, arrivals: &Arrivals) -> Result<Ended, ApiError> {
        let url = self.api.socket_url().await?;
        let (mut socket, _) =
            time::timeout(CONNECT_WAIT, tokio_tungstenite::connect_async(url.as_str()))
                .await
                .map_err(|_| ApiError::Passing(String::from("socket did not open in time")))?
                .map_err(|error| ApiError::Passing(format!("socket unreachable: {error}")))?;
        loop {
            let frame = time::timeout(QUIET, socket.next())
                .await
                .map_err(|_| ApiError::Passing(String::from("socket went quiet")))?
                .ok_or_else(|| ApiError::Passing(String::from("socket closed")))?
                .map_err(|error| ApiError::Passing(format!("socket failed: {error}")))?;
            let Message::Text(text) = frame else {
                continue;
            };
            let frame = envelope::read(text.as_str(), bot, &self.owner);
            if let Some(ack) = frame.ack {
                let ack = serde_json::json!({ "envelope_id": ack }).to_string();
                socket
                    .send(Message::text(ack))
                    .await
                    .map_err(|error| ApiError::Passing(format!("socket failed: {error}")))?;
            }
            match frame.kind {
                Kind::Hello => link::say(&self.link, Link::Up),
                Kind::Nothing => {}
                Kind::Pressed(clicked) => self.pressed(clicked),
                Kind::Disconnect => return Ok(Ended::Again),
                Kind::Message(arrived) => {
                    let audience = if arrived.direct {
                        Audience::Owner
                    } else {
                        self.audience(&arrived.room, bot).await
                    };
                    let arrival = Arrival {
                        id: ExternalMessageId::new(arrived.id),
                        place: Place::new(arrived.place),
                        sender_name: self.name(&arrived.user).await,
                        sender_id: ExternalUserId::new(arrived.user),
                        audience,
                        text: arrived.text,
                        files: arrived
                            .files
                            .into_iter()
                            .map(|file| Offered {
                                name: file.name,
                                size: file.size,
                                from: Box::pin(std::future::ready(
                                    file.url.map(|url| self.api.fetch(&url)),
                                )),
                                page_means: Some(NO_FILES_READ),
                            })
                            .collect(),
                    };
                    if arrivals.push(arrival).is_err() {
                        return Ok(Ended::InboxClosed);
                    }
                }
            }
        }
    }

    fn pressed(&self, clicked: Clicked) {
        if clicked.user != self.owner {
            if !self.refusals.first(&clicked.ts, &clicked.user) {
                return;
            }
            let api = self.api.once();
            let owner = self.owner.clone();
            let known = self.names.lock().expect("unpoisoned").get(&owner).cloned();
            tokio::spawn(async move {
                let name = match known {
                    Some(name) => name,
                    None => api.user_name(&owner).await.unwrap_or(owner),
                };
                let told = card::only_owner(&name);
                if let Err(error) = api
                    .whisper(
                        &clicked.channel,
                        &clicked.user,
                        clicked.thread.as_deref(),
                        &told,
                    )
                    .await
                {
                    eprintln!("dotori: Slack: {}", error.detail());
                }
            });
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
                    message: clicked.ts,
                },
            });
        }
    }

    async fn audience(&self, room: &str, bot: &str) -> Audience {
        let cached = self
            .rooms
            .lock()
            .expect("unpoisoned")
            .get(room)
            .filter(|(at, _)| at.elapsed() < ROOM_FRESH)
            .map(|(_, audience)| audience.clone());
        if let Some(audience) = cached {
            return audience;
        }
        let audience = match time::timeout(ROOM_WAIT, self.look_up(room, bot)).await {
            Ok(Some(audience)) => audience,
            Ok(None) | Err(_) => return Audience::Anyone(String::from(UNLISTED)),
        };
        let mut rooms = self.rooms.lock().expect("unpoisoned");
        if rooms.len() >= ROOMS_KEPT {
            rooms.clear();
        }
        rooms.insert(room.to_owned(), (Instant::now(), audience.clone()));
        audience
    }

    async fn look_up(&self, room: &str, bot: &str) -> Option<Audience> {
        let info = self.api.room(room).await.ok()?;
        if info.public {
            return Some(Audience::Anyone(String::from(WORKSPACE)));
        }
        let members = self.api.members(room).await.ok()?;
        let with_bot = usize::from(members.iter().any(|member| member == bot));
        let total = info
            .members
            .unwrap_or(members.len())
            .max(members.len())
            .saturating_sub(with_bot);
        if total <= 1 {
            return Some(Audience::Owner);
        }
        let named = members
            .iter()
            .filter(|member| *member != bot && **member != self.owner)
            .take(NAMED)
            .map(|member| self.name(member));
        let some = futures_util::future::join_all(named).await;
        Some(Audience::People { some, total })
    }

    async fn room_of(&self, place: &str) -> Option<naming::RoomName> {
        if place == OWNER_DIRECT {
            return Some(naming::RoomName::Direct);
        }
        let (channel, thread) = envelope::target(place);
        let in_thread = |room: naming::RoomName| match room {
            naming::RoomName::Shared { group, name, .. } if thread.is_some() => {
                naming::RoomName::Shared {
                    group,
                    name,
                    thread: Some(Thread::Untitled),
                }
            }
            room => room,
        };
        let channel = channel.to_owned();
        if let Some(known) = self.titles.lock().expect("unpoisoned").get(&channel) {
            return Some(in_thread(known));
        }
        let named = match self.api.room(&channel).await.ok()?.kind {
            Conversation::Direct => naming::RoomName::Direct,
            Conversation::Channel(None) => return None,
            Conversation::Channel(Some(name)) => naming::RoomName::Shared {
                group: None,
                name: format!("#{name}"),
                thread: None,
            },
            Conversation::Group => {
                let members = self.api.members(&channel).await.ok()?;
                let others = members
                    .iter()
                    .filter(|member| **member != self.owner)
                    .take(GROUP_NAMED)
                    .map(|member| self.name(member));
                naming::RoomName::Shared {
                    group: None,
                    name: futures_util::future::join_all(others).await.join(", "),
                    thread: None,
                }
            }
        };
        self.titles
            .lock()
            .expect("unpoisoned")
            .put(channel, named.clone());
        Some(in_thread(named))
    }

    async fn owner_direct(&self) -> Result<String, ChannelError> {
        let mut direct = self.direct.lock().await;
        if let Some(channel) = direct.as_ref() {
            return Ok(channel.clone());
        }
        let channel = self
            .api
            .direct(&self.owner)
            .await
            .map_err(|error| ChannelError {
                detail: error.detail(),
            })?;
        *direct = Some(channel.clone());
        Ok(channel)
    }

    async fn destination<'a>(
        &self,
        place: &'a Place,
    ) -> Result<(String, Option<&'a str>), ChannelError> {
        if place.as_str() == OWNER_DIRECT {
            return Ok((self.owner_direct().await?, None));
        }
        let (channel, thread) = envelope::target(place.as_str());
        Ok((channel.to_owned(), thread))
    }

    async fn name(&self, user: &str) -> String {
        if let Some(name) = self.names.lock().expect("unpoisoned").get(user) {
            return name.clone();
        }
        let name = match time::timeout(NAME_WAIT, self.api.user_name(user)).await {
            Ok(Ok(name)) => name,
            _ => user.to_owned(),
        };
        let mut names = self.names.lock().expect("unpoisoned");
        if names.len() >= NAMES_KEPT {
            names.clear();
        }
        names.insert(user.to_owned(), name.clone());
        name
    }
}

impl Channel for SlackChannel {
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
            let (channel, thread) = self.destination(&place).await?;
            let channel = channel.as_str();
            for piece in envelope::pieces(content.as_str()) {
                self.api
                    .say(
                        channel,
                        thread,
                        &envelope::escaped(&piece),
                        envelope::said(&piece),
                    )
                    .await
                    .map_err(|error| ChannelError {
                        detail: error.detail(),
                    })?;
            }
            let mut unsent = Vec::new();
            let mut ready = Vec::new();
            for attachment in content.attachments() {
                match Outgoing::of(attachment).await.and_then(|file| {
                    file.over(files::MOST, "Slack")?;
                    Ok(file)
                }) {
                    Ok(file) => ready.push(file),
                    Err(not) => unsent.push(not),
                }
            }
            if !ready.is_empty() {
                unsent.extend(self.api.share(channel, thread, &ready).await);
            }
            files::delivered(unsent)
        })
    }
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

fn at_ms(ts: &str) -> Option<i64> {
    let (seconds, part) = ts.split_once('.').unwrap_or((ts, "0"));
    let seconds: i64 = seconds.parse().ok()?;
    let millis: i64 = format!("{part:0<3}")[..3].parse().ok()?;
    seconds.checked_mul(1000)?.checked_add(millis)
}

impl Cards for SlackChannel {
    fn post(&self, place: Place, card: Card) -> BoxFuture<'_, Result<Posted, ChannelError>> {
        Box::pin(async move {
            let (channel, thread) = self.destination(&place).await?;
            let channel = channel.as_str();
            let (room, message) = self
                .api
                .say_blocks(
                    channel,
                    thread,
                    &envelope::escaped(&card.title),
                    envelope::blocks(Some(&card), None),
                )
                .await
                .map_err(|error| ChannelError {
                    detail: error.detail(),
                })?;
            Ok(Posted { room, message })
        })
    }

    fn settle(
        &self,
        posted: Posted,
        card: Option<Card>,
        said: String,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            let words = match &card {
                Some(card) if said.is_empty() => &card.title,
                _ => &said,
            };
            self.api
                .update(
                    &posted.room,
                    &posted.message,
                    &envelope::escaped(words),
                    envelope::blocks(card.as_ref(), Some(&said)),
                )
                .await
                .map_err(|error| ChannelError {
                    detail: error.detail(),
                })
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

    fn room(&self, place: Place) -> BoxFuture<'_, Option<naming::RoomName>> {
        Box::pin(async move { self.room_of(place.as_str()).await })
    }

    fn link(&self) -> watch::Receiver<Link> {
        self.link.subscribe()
    }
}

#[cfg(test)]
#[path = "slack.test.rs"]
mod tests;
