//! The gateway connection: identifying, the heartbeat, resuming after a drop, the button
//! presses it delivers, and Message Content Intent, which the bot needs to read messages.

use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use dotori_core::BoxFuture;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::channel::InboxClosedError;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Audience;
use dotori_core::message::Place;
use futures_util::SinkExt;
use futures_util::StreamExt;
use futures_util::future::OptionFuture;
use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use tokio::time;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::tungstenite::Message;

use crate::backoff::Backoff;
use crate::channel::card;
use crate::channel::card::Posted;
use crate::channel::card::Press;
use crate::channel::earlier;
use crate::channel::earlier::said_late;
use crate::channel::files::Arrival;
use crate::channel::files::Arrivals;
use crate::channel::files::Offered;
use crate::channel::link;
use crate::channel::link::Block;
use crate::channel::link::Link;

use super::CONTENT_INTENT_LIMITED;
use super::DiscordChannel;
use super::Failed;
use super::failed;
use super::messages::Arrived;
use super::messages::Bot;
use super::messages::Clicked;
use super::messages::clicked;
use super::messages::read;
use super::messages::role_of;
use super::missed::Kept;

pub(super) const INTENTS: u64 = (1 << 0) | (1 << 9) | (1 << 12) | (1 << 15);
pub(super) const CONTENT_INTENT: u64 = 1 << 18;
const CHANGEABLE_INTENTS: u64 = (1 << 13) | (1 << 15) | CONTENT_INTENT_LIMITED;
const CONNECT_WAIT: Duration = Duration::from_secs(30);
const STEADY: Duration = Duration::from_secs(30);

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

impl DiscordChannel {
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

    pub(super) async fn listen(&self, inbox: Arc<dyn Inbox>) -> Result<(), ChannelError> {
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
                Err(
                    Failed::Unreached(detail) | Failed::Refused(detail) | Failed::TooLarge(detail),
                ) => {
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
        let mut catching_up = OptionFuture::default();
        loop {
            let frame = tokio::select! {
                biased;
                frame = socket.next() => frame,
                Some(()) = &mut catching_up => {
                    catching_up = OptionFuture::default();
                    continue;
                }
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
                Some("RESUMED") => {
                    link::say(&self.link, Link::Up);
                    catching_up = self.catch_up(bot, arrivals);
                }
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
                    catching_up = self.catch_up(bot, arrivals);
                }
                Some("GUILD_CREATE" | "GUILD_ROLE_CREATE" | "GUILD_ROLE_UPDATE") => {
                    let roles = data
                        .get("roles")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .chain(data.get("role"));
                    for role in roles {
                        bot.roles.extend(role_of(role, &bot.id));
                    }
                }
                Some("MESSAGE_CREATE") => {
                    let Some(arrived) = read(data, &self.owner, bot) else {
                        continue;
                    };
                    if self.hear(arrived, None, arrivals).await.is_err() {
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

    fn catch_up<'a>(
        &'a self,
        bot: &Bot,
        arrivals: &'a Arrivals,
    ) -> OptionFuture<BoxFuture<'a, ()>> {
        let kept = Kept {
            discord: self,
            bot: bot.id.clone(),
            arrivals,
        };
        let caught_up: BoxFuture<'a, ()> = Box::pin(async move {
            earlier::catch_up(
                self.before.as_ref(),
                &self.id,
                &self.marks,
                self.pace,
                &kept,
            )
            .await;
        });
        Some(caught_up).into()
    }

    pub(super) async fn hear(
        &self,
        arrived: Arrived,
        at: Option<SystemTime>,
        arrivals: &Arrivals,
    ) -> Result<(), InboxClosedError> {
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
        arrivals.push(Arrival {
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
            at: at.and_then(said_late),
        })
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
                "content": (self.only_owner)(&name),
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
            Failed::Blocked(_, detail)
            | Failed::Passing(detail, _)
            | Failed::Unreached(detail)
            | Failed::Refused(detail),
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
        self.presses.tell(Press {
            tag,
            button,
            posted: Posted {
                room: clicked.channel,
                message: clicked.message,
            },
        });
    }
}
