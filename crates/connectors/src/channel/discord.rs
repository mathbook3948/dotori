//! Discord through the Gateway, so no public address is needed. The assistant hears the owner's
//! direct messages to the bot and the owner's mentions of it in servers, and answers each where it
//! was said. Nobody else is heard.

use std::collections::HashMap;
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
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Place;
use dotori_secret::Secret;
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
use tokio::sync::watch;

use super::ear::Ear;
use crate::channel::again::NotTaken;
use crate::channel::again::again;
use crate::channel::card::OnlyOwner;
use crate::channel::card::Press;
use crate::channel::card::Refusals;
use crate::channel::earlier::HeardBefore;
use crate::channel::earlier::Marks;
use crate::channel::earlier::Nothing;
use crate::channel::files;
use crate::channel::files::Outgoing;
use crate::channel::files::Unsent;

mod cards;
mod gateway;
mod messages;
mod missed;
mod names;
mod rooms;

use crate::channel::link::Block;
use crate::channel::link::Link;
use crate::channel::link::Pace;
use messages::pieces;
use messages::target;
use names::Names;

/// The channel id of Discord.
pub const DISCORD: &str = "discord";
/// Where the HTTP API lives.
pub const API_BASE: &str = "https://discord.com/api/v10";
/// The place in Discord that only the owner reads: the owner's direct messages with the bot.
pub const OWNER_DIRECT: &str = "@owner";
const CONTENT_INTENT_LIMITED: u64 = 1 << 19;
const TIMEOUT: Duration = Duration::from_secs(30);
const SENT_MOST: u64 = 100 << 20;
const BASE_MOST: u64 = 10 << 20;
const UPLOAD_WAIT: Duration = Duration::from_secs(10 * 60);
const FILES_A_MESSAGE: usize = 10;

/// What the Discord channel needs. The owner is the one Discord user id whose messages are
/// heard.
#[derive(Clone, Debug)]
pub struct DiscordConfig {
    pub token: Secret<String>,
    pub owner: String,
    /// What someone else is told when they press a button of the owner's card.
    pub only_owner: OnlyOwner,
    pub api_base: String,
    pub pace: Pace,
    /// What was heard here before, on any PC.
    pub before: Arc<dyn HeardBefore>,
}

impl DiscordConfig {
    pub fn new(
        token: impl Into<Secret<String>>,
        owner: impl Into<String>,
        only_owner: OnlyOwner,
    ) -> Self {
        Self {
            token: token.into(),
            owner: owner.into(),
            only_owner,
            api_base: String::from(API_BASE),
            pace: Pace::default(),
            before: Arc::new(Nothing),
        }
    }
}

/// The Discord channel.
pub struct DiscordChannel {
    id: ChannelId,
    owner: String,
    only_owner: OnlyOwner,
    token: Secret<String>,
    base: String,
    client: Client,
    direct: Mutex<Option<String>>,
    servers: Mutex<HashMap<String, (Instant, Audience)>>,
    owner_name: Mutex<Option<String>>,
    me: Mutex<Option<String>>,
    names: Mutex<Names>,
    presses: Ear<Press>,
    refusals: Refusals,
    pace: Pace,
    before: Arc<dyn HeardBefore>,
    marks: Marks,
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
    /// No connection opened, so nothing was sent.
    Unreached(String),
    /// Discord said the bot may not see it, or that it is not there.
    Refused(String),
    /// Discord took what was sent as larger than it allows.
    TooLarge(String),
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

impl DiscordChannel {
    pub fn new(config: DiscordConfig) -> Result<Self, ChannelError> {
        let client = dotori_http::client()
            .build()
            .map_err(|error| ChannelError {
                detail: error.to_string(),
            })?;
        Ok(Self {
            id: ChannelId::parse(DISCORD).map_err(|error| ChannelError {
                detail: error.to_string(),
            })?,
            owner: config.owner,
            only_owner: config.only_owner,
            token: config.token,
            base: config.api_base.trim_end_matches('/').to_owned(),
            client,
            direct: Mutex::new(None),
            servers: Mutex::new(HashMap::new()),
            owner_name: Mutex::new(None),
            me: Mutex::new(None),
            names: Mutex::new(Names::new()),
            presses: Ear::default(),
            refusals: Refusals::default(),
            pace: config.pace,
            before: config.before,
            marks: Marks::default(),
            link: watch::Sender::new(Link::Starting),
        })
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
            let unreached = error.is_connect();
            let detail = format!("{label} unreachable: {}", error.without_url());
            if unreached {
                Failed::Unreached(detail)
            } else {
                Failed::Passing(detail, None)
            }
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
        let mut unsent = Vec::new();
        for (n, together) in ready.chunks(FILES_A_MESSAGE).enumerate() {
            let answering = answering.filter(|_| n == 0);
            unsent.extend(self.send_together(channel, answering, together).await);
        }
        unsent
    }

    async fn send_together(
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
        let sent = again(|| self.post_files(channel, answering, files)).await;
        match sent {
            Ok(_) => Ok(()),
            Err(Failed::TooLarge(_)) => Err(Upload::TooLarge),
            Err(failed) => Err(Upload::Failed(detail(failed))),
        }
    }

    async fn post_files(
        &self,
        channel: &str,
        answering: Option<&str>,
        files: &[Outgoing],
    ) -> Result<Value, Failed> {
        let path = format!("/channels/{channel}/messages");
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
                .map_err(|unsent| Failed::Passing(unsent.reason, None))?;
            form = form.part(format!("files[{n}]"), part);
        }
        let request = self
            .client
            .post(format!("{}{path}", self.base))
            .timeout(UPLOAD_WAIT)
            .header(AUTHORIZATION, format!("Bot {}", self.token.expose()))
            .multipart(form);
        Self::answer(&path, request).await
    }

    async fn patiently(&self, method: Method, path: &str, body: Value) -> Result<Value, Failed> {
        again(|| self.call(method.clone(), path, Some(body.clone()))).await
    }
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
