//! Slack over Socket Mode, so no public address is needed. The assistant hears the owner's direct
//! messages and mentions, and answers a mention in its thread. Nobody else is heard.

mod api;
mod cards;
mod envelope;
mod missed;
mod rooms;

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use dotori_core::BoxFuture;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Place;
use dotori_link::room::Thread;
use dotori_secret::Secret;
use futures_util::SinkExt;
use futures_util::StreamExt;
use futures_util::future::OptionFuture;
use tokio::sync::watch;
use tokio::time;
use tokio_tungstenite::tungstenite::Message;

use super::ear::Ear;
use crate::backoff::Backoff;
use crate::channel::card;
use crate::channel::card::OnlyOwner;
use crate::channel::card::Posted;
use crate::channel::card::Press;
use crate::channel::card::Refusals;
use crate::channel::earlier;
use crate::channel::earlier::HeardBefore;
use crate::channel::earlier::Marks;
use crate::channel::earlier::Nothing;
use crate::channel::earlier::said_late;
use crate::channel::files;
use crate::channel::files::Arrival;
use crate::channel::files::Arrivals;
use crate::channel::files::Offered;
use crate::channel::files::Outgoing;
use crate::channel::link;
use crate::channel::link::Link;
use crate::channel::link::Pace;
use crate::channel::naming::Kept;
use crate::channel::slack::api::Api;
use crate::channel::slack::api::ApiError;
use crate::channel::slack::api::Conversation;
use crate::channel::slack::envelope::Arrived;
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
    /// What someone else is told when they press a button of the owner's card.
    pub only_owner: OnlyOwner,
    pub api_base: String,
    pub pace: Pace,
    /// What was heard here before, on any PC.
    pub before: Arc<dyn HeardBefore>,
}

impl SlackConfig {
    pub fn new(
        app_token: impl Into<Secret<String>>,
        bot_token: impl Into<Secret<String>>,
        owner: impl Into<String>,
        only_owner: OnlyOwner,
    ) -> Self {
        Self {
            app_token: app_token.into(),
            bot_token: bot_token.into(),
            owner: owner.into(),
            only_owner,
            api_base: String::from(API_BASE),
            pace: Pace::default(),
            before: Arc::new(Nothing),
        }
    }
}

/// The Slack channel. It reconnects by itself, and tries again now and then while Slack turns it
/// away.
pub struct SlackChannel {
    id: ChannelId,
    owner: String,
    only_owner: OnlyOwner,
    api: Api,
    names: Mutex<HashMap<String, String>>,
    rooms: Mutex<HashMap<String, (Instant, Audience)>>,
    titles: Mutex<Kept<String, dotori_link::room::RoomName>>,
    direct: tokio::sync::Mutex<Option<String>>,
    me: tokio::sync::Mutex<Option<String>>,
    presses: Ear<Press>,
    refusals: Refusals,
    pace: Pace,
    before: Arc<dyn HeardBefore>,
    marks: Marks,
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
            only_owner: config.only_owner,
            api,
            names: Mutex::new(HashMap::new()),
            rooms: Mutex::new(HashMap::new()),
            titles: Mutex::new(Kept::new(ROOM_FRESH)),
            direct: tokio::sync::Mutex::new(None),
            me: tokio::sync::Mutex::new(None),
            presses: Ear::default(),
            refusals: Refusals::default(),
            pace: config.pace,
            before: config.before,
            marks: Marks::default(),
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
        let kept = missed::Kept {
            slack: self,
            bot,
            arrivals,
        };
        let mut catching_up = OptionFuture::default();
        loop {
            let frame = tokio::select! {
                frame = time::timeout(QUIET, socket.next()) => frame,
                Some(()) = &mut catching_up => {
                    catching_up = OptionFuture::default();
                    continue;
                }
            };
            let frame = frame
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
                Kind::Hello => {
                    link::say(&self.link, Link::Up);
                    catching_up = OptionFuture::from(Some(Box::pin(earlier::catch_up(
                        self.before.as_ref(),
                        &self.id,
                        &self.marks,
                        self.pace,
                        &kept,
                    ))));
                }
                Kind::Nothing => {}
                Kind::Pressed(clicked) => self.pressed(clicked),
                Kind::Disconnect => return Ok(Ended::Again),
                Kind::Message(arrived) => {
                    if self.hear(arrived, bot, None, arrivals).await.is_err() {
                        return Ok(Ended::InboxClosed);
                    }
                }
            }
        }
    }

    async fn hear(
        &self,
        arrived: Arrived,
        bot: &str,
        at: Option<SystemTime>,
        arrivals: &Arrivals,
    ) -> Result<(), InboxClosedError> {
        let audience = if arrived.direct {
            Audience::Owner
        } else {
            self.audience(&arrived.room, bot).await
        };
        arrivals.push(Arrival {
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
                    from: Box::pin(std::future::ready(file.url.map(|url| self.api.fetch(&url)))),
                    page_means: Some(NO_FILES_READ),
                })
                .collect(),
            at: at.and_then(said_late),
        })
    }

    fn pressed(&self, clicked: Clicked) {
        if clicked.user != self.owner {
            if !self.refusals.first(&clicked.ts, &clicked.user) {
                return;
            }
            let api = self.api.once();
            let only_owner = self.only_owner;
            let owner = self.owner.clone();
            let known = self.names.lock().expect("unpoisoned").get(&owner).cloned();
            tokio::spawn(async move {
                let name = match known {
                    Some(name) => name,
                    None => api.user_name(&owner).await.unwrap_or(owner),
                };
                let told = only_owner(&name);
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
        self.presses.tell(Press {
            tag,
            button,
            posted: Posted {
                room: clicked.channel,
                message: clicked.ts,
            },
        });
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

    async fn room_of(&self, place: &str) -> Option<dotori_link::room::RoomName> {
        if place == OWNER_DIRECT {
            return Some(dotori_link::room::RoomName::Direct);
        }
        let (channel, thread) = envelope::target(place);
        let in_thread = |room: dotori_link::room::RoomName| match room {
            dotori_link::room::RoomName::Shared { group, name, .. } if thread.is_some() => {
                dotori_link::room::RoomName::Shared {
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
            Conversation::Direct => dotori_link::room::RoomName::Direct,
            Conversation::Channel(None) => return None,
            Conversation::Channel(Some(name)) => dotori_link::room::RoomName::Shared {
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
                dotori_link::room::RoomName::Shared {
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

#[cfg(test)]
#[path = "slack.test.rs"]
mod tests;
