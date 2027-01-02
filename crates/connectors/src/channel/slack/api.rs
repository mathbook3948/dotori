use std::time::Duration;

use dotori_secret::Secret;
use reqwest::Client;
use reqwest::RequestBuilder;
use reqwest::StatusCode;
use reqwest::Url;
use reqwest::header::CONTENT_LENGTH;
use reqwest::header::CONTENT_TYPE;
use reqwest::header::RETRY_AFTER;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;

use crate::channel::files::Outgoing;
use crate::channel::files::Unsent;
use crate::channel::link::Block;

const TIMEOUT: Duration = Duration::from_secs(30);
const FILE_WAIT: Duration = Duration::from_secs(30 * 60);
const ATTEMPTS: u32 = 3;
const MEMBERS_PAGE: usize = 200;
const JOINED_PAGE: usize = 200;
const THREAD_PAGE: usize = 1000;
const FIRST_WAIT: Duration = Duration::from_secs(1);
const MAX_WAIT: Duration = Duration::from_secs(60);
const REFUSED_TOKENS: [&str; 5] = [
    "invalid_auth",
    "not_authed",
    "account_inactive",
    "token_revoked",
    "token_expired",
];
const MISSING_PERMISSIONS: [&str; 2] = ["missing_scope", "not_allowed_token_type"];

/// Why a Slack call failed. A blocked call will not pass until the owner changes something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ApiError {
    Blocked(Block, String),
    Passing(String),
}

impl ApiError {
    pub(crate) fn detail(self) -> String {
        match self {
            Self::Blocked(_, detail) | Self::Passing(detail) => detail,
        }
    }
}

/// The Slack Web API, with the app token for Socket Mode and the bot token for everything else.
#[derive(Clone)]
pub(crate) struct Api {
    client: Client,
    base: String,
    app_token: Secret<String>,
    bot_token: Secret<String>,
    attempts: u32,
}

/// What a Slack conversation's info says about who can read it and what it is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Room {
    pub(crate) public: bool,
    pub(crate) members: Option<usize>,
    pub(crate) kind: Conversation,
}

/// What sort of conversation a Slack room is, which decides how Slack names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Conversation {
    Channel(Option<String>),
    Direct,
    Group,
}

/// A page of conversations the assistant is in, and where the next page starts.
pub(crate) struct Joined {
    pub(crate) rooms: Vec<Value>,
    pub(crate) next: Option<String>,
}

#[derive(Deserialize)]
struct Reply {
    ok: bool,
    error: Option<String>,
    #[serde(flatten)]
    rest: Value,
}

impl Api {
    pub(crate) fn new(
        base: String,
        app_token: Secret<String>,
        bot_token: Secret<String>,
    ) -> Result<Self, String> {
        let client = dotori_http::client()
            .timeout(TIMEOUT)
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            client,
            base: base.trim_end_matches('/').to_owned(),
            app_token,
            bot_token,
            attempts: ATTEMPTS,
        })
    }

    /// The same API, trying each call once.
    pub(crate) fn once(&self) -> Self {
        Self {
            attempts: 1,
            ..self.clone()
        }
    }

    /// The assistant's own user id, so its own messages are not read as someone else's.
    pub(crate) async fn bot_user(&self) -> Result<String, ApiError> {
        let reply = self
            .call("auth.test", || {
                self.post("auth.test").bearer_auth(self.bot_token.expose())
            })
            .await?;
        text_at(&reply, "/user_id", "auth.test")
    }

    /// A fresh Socket Mode address. Each one can be used once.
    pub(crate) async fn socket_url(&self) -> Result<String, ApiError> {
        let reply = self
            .call("apps.connections.open", || {
                self.post("apps.connections.open")
                    .bearer_auth(self.app_token.expose())
            })
            .await?;
        text_at(&reply, "/url", "apps.connections.open")
    }

    /// The name people see for `user`.
    pub(crate) async fn user_name(&self, user: &str) -> Result<String, ApiError> {
        let url = format!("{}/users.info?user={user}", self.base);
        let reply = self
            .call("users.info", || {
                self.client.get(&url).bearer_auth(self.bot_token.expose())
            })
            .await?;
        [
            "/user/profile/display_name",
            "/user/real_name",
            "/user/name",
        ]
        .iter()
        .find_map(|pointer| {
            reply
                .pointer(pointer)
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
        })
        .map(str::to_owned)
        .ok_or_else(|| ApiError::Passing(String::from("users.info gave no name")))
    }

    /// Whether anyone in the workspace can read `channel`, how many members it has, and its name.
    pub(crate) async fn room(&self, channel: &str) -> Result<Room, ApiError> {
        let url = format!(
            "{}/conversations.info?channel={channel}&include_num_members=true",
            self.base
        );
        let reply = self
            .call("conversations.info", || {
                self.client.get(&url).bearer_auth(self.bot_token.expose())
            })
            .await?;
        let flag = |name: &str| {
            reply
                .pointer(&format!("/channel/{name}"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        let name = reply
            .pointer("/channel/name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty());
        let kind = if flag("is_im") {
            Conversation::Direct
        } else if flag("is_mpim") {
            Conversation::Group
        } else {
            Conversation::Channel(name.map(str::to_owned))
        };
        Ok(Room {
            kind,
            public: flag("is_channel") && !flag("is_private"),
            members: reply
                .pointer("/channel/num_members")
                .and_then(Value::as_u64)
                .and_then(|count| usize::try_from(count).ok()),
        })
    }

    /// What Slack knows of the conversation `channel`, such as its name.
    pub(crate) async fn info(&self, channel: &str) -> Result<Value, ApiError> {
        let url = format!("{}/conversations.info?channel={channel}", self.base);
        let reply = self
            .call("conversations.info", || {
                self.client.get(&url).bearer_auth(self.bot_token.expose())
            })
            .await?;
        Ok(reply.get("channel").cloned().unwrap_or(Value::Null))
    }

    /// At most `limit` of the latest messages in `channel`, or of those before `latest` and after
    /// `oldest`, newest first, and whether there are older ones.
    pub(crate) async fn history(
        &self,
        channel: &str,
        latest: Option<&str>,
        oldest: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<Value>, bool), ApiError> {
        let mut url = format!(
            "{}/conversations.history?channel={channel}&limit={limit}",
            self.base
        );
        if let Some(latest) = latest {
            url.push_str(&format!("&latest={latest}&inclusive=false"));
        }
        if let Some(oldest) = oldest {
            url.push_str(&format!("&oldest={oldest}"));
        }
        let reply = self
            .call("conversations.history", || {
                self.client.get(&url).bearer_auth(self.bot_token.expose())
            })
            .await?;
        Ok((messages(&reply), more(&reply)))
    }

    /// The last `keep` messages of the thread `thread` in `channel`, or of those before
    /// `latest` and after `oldest`, oldest first, and whether older ones were left out. Slack gives a thread from
    /// its start, so every page is read to reach its end.
    pub(crate) async fn replies(
        &self,
        channel: &str,
        thread: &str,
        latest: Option<&str>,
        oldest: Option<&str>,
        keep: usize,
    ) -> Result<(Vec<Value>, bool), ApiError> {
        let mut url = format!(
            "{}/conversations.replies?channel={channel}&ts={thread}&limit={THREAD_PAGE}",
            self.base
        );
        if let Some(latest) = latest {
            url.push_str(&format!("&latest={latest}&inclusive=false"));
        }
        if let Some(oldest) = oldest {
            url.push_str(&format!("&oldest={oldest}"));
        }
        let mut kept = Vec::new();
        let mut older = false;
        let mut cursor: Option<String> = None;
        loop {
            let url = match &cursor {
                Some(cursor) => format!("{url}&cursor={cursor}"),
                None => url.clone(),
            };
            let reply = self
                .call("conversations.replies", || {
                    self.client.get(&url).bearer_auth(self.bot_token.expose())
                })
                .await?;
            let first = cursor.is_none();
            kept.extend(messages(&reply).into_iter().filter(|message| {
                first || message.get("ts").and_then(Value::as_str) != Some(thread)
            }));
            let dropped = kept.len().saturating_sub(keep);
            kept.drain(..dropped);
            older |= dropped > 0;
            cursor = next(&reply);
            if cursor.is_none() {
                return Ok((kept, older));
            }
        }
    }

    /// A page of the conversations the assistant is in, from `cursor`.
    pub(crate) async fn joined(&self, cursor: Option<&str>) -> Result<Joined, ApiError> {
        let mut url = format!(
            "{}/users.conversations?types=public_channel,private_channel,mpim,im\
             &exclude_archived=true&limit={JOINED_PAGE}",
            self.base
        );
        if let Some(cursor) = cursor {
            url.push_str(&format!("&cursor={cursor}"));
        }
        let reply = self
            .call("users.conversations", || {
                self.client.get(&url).bearer_auth(self.bot_token.expose())
            })
            .await?;
        Ok(Joined {
            rooms: reply
                .get("channels")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            next: next(&reply),
        })
    }

    /// The first page of `channel`'s member ids.
    pub(crate) async fn members(&self, channel: &str) -> Result<Vec<String>, ApiError> {
        let url = format!(
            "{}/conversations.members?channel={channel}&limit={MEMBERS_PAGE}",
            self.base
        );
        let reply = self
            .call("conversations.members", || {
                self.client.get(&url).bearer_auth(self.bot_token.expose())
            })
            .await?;
        Ok(reply
            .pointer("/members")
            .and_then(Value::as_array)
            .map(|members| {
                members
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default())
    }

    /// The direct message conversation between the assistant and `user`.
    pub(crate) async fn direct(&self, user: &str) -> Result<String, ApiError> {
        let body = json!({ "users": user }).to_string();
        let reply = self
            .call("conversations.open", || {
                self.post("conversations.open")
                    .bearer_auth(self.bot_token.expose())
                    .header(CONTENT_TYPE, "application/json; charset=utf-8")
                    .body(body.clone())
            })
            .await?;
        text_at(&reply, "/channel/id", "conversations.open")
    }

    /// Posts `blocks`, with `text` for notifications.
    pub(crate) async fn say(
        &self,
        channel: &str,
        thread: Option<&str>,
        text: &str,
        blocks: Value,
    ) -> Result<(), ApiError> {
        let mut body = json!({ "channel": channel, "text": text, "blocks": blocks });
        if let Some(thread) = thread {
            body["thread_ts"] = json!(thread);
        }
        self.send("chat.postMessage", &body).await.map(drop)
    }

    /// Posts `blocks`, with `text` for notifications, and says the conversation and the
    /// message's timestamp.
    pub(crate) async fn say_blocks(
        &self,
        channel: &str,
        thread: Option<&str>,
        text: &str,
        blocks: Value,
    ) -> Result<(String, String), ApiError> {
        let mut body = json!({ "channel": channel, "text": text, "blocks": blocks });
        if let Some(thread) = thread {
            body["thread_ts"] = json!(thread);
        }
        let reply = self.send("chat.postMessage", &body).await?;
        Ok((
            text_at(&reply, "/channel", "chat.postMessage")?,
            text_at(&reply, "/ts", "chat.postMessage")?,
        ))
    }

    /// Replaces the message at `ts` in `channel` with `text` and `blocks`.
    pub(crate) async fn update(
        &self,
        channel: &str,
        ts: &str,
        text: &str,
        blocks: Value,
    ) -> Result<(), ApiError> {
        let body = json!({ "channel": channel, "ts": ts, "text": text, "blocks": blocks });
        self.send("chat.update", &body).await.map(drop)
    }

    /// Shows `text` in `channel` to `user` alone.
    pub(crate) async fn whisper(
        &self,
        channel: &str,
        user: &str,
        thread: Option<&str>,
        text: &str,
    ) -> Result<(), ApiError> {
        let mut body = json!({ "channel": channel, "user": user, "text": text });
        if let Some(thread) = thread {
            body["thread_ts"] = json!(thread);
        }
        self.send("chat.postEphemeral", &body).await.map(drop)
    }

    /// A request that fetches a file Slack keeps, signed in as the bot.
    pub(crate) fn fetch(&self, url: &str) -> RequestBuilder {
        self.client
            .get(url)
            .timeout(FILE_WAIT)
            .bearer_auth(self.bot_token.expose())
    }

    /// Uploads each of `files` and shares them as one message in `channel`, in `thread` when
    /// given, and gives back each file that was not shared.
    pub(crate) async fn share(
        &self,
        channel: &str,
        thread: Option<&str>,
        files: &[Outgoing],
    ) -> Vec<Unsent> {
        let mut unsent = Vec::new();
        let mut uploaded = Vec::new();
        for file in files {
            match self.upload(file).await {
                Ok(id) => uploaded.push((id, file)),
                Err(error) => unsent.push(file.unsent(reason(error))),
            }
        }
        if uploaded.is_empty() {
            return unsent;
        }
        let mut body = json!({
            "channel_id": channel,
            "files": uploaded
                .iter()
                .map(|(id, file)| json!({ "id": id, "title": file.name }))
                .collect::<Vec<_>>(),
        });
        if let Some(thread) = thread {
            body["thread_ts"] = json!(thread);
        }
        if let Err(error) = self.send("files.completeUploadExternal", &body).await {
            let reason = reason(error);
            unsent.extend(uploaded.iter().map(|(_, file)| file.unsent(reason.clone())));
        }
        unsent
    }

    async fn upload(&self, file: &Outgoing) -> Result<String, ApiError> {
        const METHOD: &str = "files.getUploadURLExternal";
        let url = Url::parse_with_params(
            &format!("{}/{METHOD}", self.base),
            [
                ("filename", file.name.as_str()),
                ("length", &file.size.to_string()),
            ],
        )
        .map_err(|error| ApiError::Passing(format!("{METHOD} failed: {error}")))?;
        let reply = self
            .call(METHOD, || {
                self.client
                    .post(url.clone())
                    .bearer_auth(self.bot_token.expose())
            })
            .await?;
        let target = text_at(&reply, "/upload_url", METHOD)?;
        let id = text_at(&reply, "/file_id", METHOD)?;
        let body = file
            .body()
            .await
            .map_err(|unsent| ApiError::Passing(unsent.reason))?;
        let sent = self
            .client
            .post(target)
            .timeout(FILE_WAIT)
            .header(CONTENT_TYPE, "application/octet-stream")
            .header(CONTENT_LENGTH, file.size)
            .body(body)
            .send()
            .await
            .map_err(|error| {
                ApiError::Passing(format!("the upload failed: {}", error.without_url()))
            })?;
        if !sent.status().is_success() {
            return Err(ApiError::Passing(format!(
                "the upload was answered {}",
                sent.status()
            )));
        }
        Ok(id)
    }

    async fn send(&self, method: &str, body: &Value) -> Result<Value, ApiError> {
        let body = body.to_string();
        self.call(method, || {
            self.post(method)
                .bearer_auth(self.bot_token.expose())
                .header(CONTENT_TYPE, "application/json; charset=utf-8")
                .body(body.clone())
        })
        .await
    }

    fn post(&self, method: &str) -> RequestBuilder {
        self.client.post(format!("{}/{method}", self.base))
    }

    async fn call(
        &self,
        method: &str,
        request: impl Fn() -> RequestBuilder,
    ) -> Result<Value, ApiError> {
        let mut wait = FIRST_WAIT;
        let mut attempt = 1;
        loop {
            let (detail, retry_after) = match request().send().await {
                Ok(response) => {
                    let status = response.status();
                    let retry_after = response
                        .headers()
                        .get(RETRY_AFTER)
                        .and_then(|value| value.to_str().ok())
                        .and_then(|value| value.parse::<u64>().ok())
                        .map(Duration::from_secs);
                    if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                        (format!("{method} answered {status}"), retry_after)
                    } else {
                        return read_reply(method, status, response.text().await);
                    }
                }
                Err(error) if error.is_connect() => {
                    (format!("{method} unreachable: {error}"), None)
                }
                Err(error) => return Err(ApiError::Passing(format!("{method} failed: {error}"))),
            };
            if attempt >= self.attempts {
                return Err(ApiError::Passing(detail));
            }
            tokio::time::sleep(retry_after.unwrap_or(wait).min(MAX_WAIT)).await;
            wait = (wait * 2).min(MAX_WAIT);
            attempt += 1;
        }
    }
}

fn read_reply(
    method: &str,
    status: StatusCode,
    body: Result<String, reqwest::Error>,
) -> Result<Value, ApiError> {
    let body =
        body.map_err(|error| ApiError::Passing(format!("{method} reply unreadable: {error}")))?;
    let reply = serde_json::from_str::<Reply>(&body)
        .map_err(|_| ApiError::Passing(format!("{method} answered {status} without a reply")))?;
    if reply.ok {
        return Ok(reply.rest);
    }
    let error = reply.error.unwrap_or_else(|| String::from("unknown_error"));
    let detail = format!("{method} failed: {error}");
    if REFUSED_TOKENS.contains(&error.as_str()) {
        Err(ApiError::Blocked(Block::Token, detail))
    } else if MISSING_PERMISSIONS.contains(&error.as_str()) {
        Err(ApiError::Blocked(Block::Permission, detail))
    } else {
        Err(ApiError::Passing(detail))
    }
}

fn reason(error: ApiError) -> String {
    match error {
        ApiError::Blocked(Block::Permission, detail) => {
            format!("{detail}; the Slack app needs the files:write bot scope")
        }
        error => error.detail(),
    }
}

fn messages(reply: &Value) -> Vec<Value> {
    reply
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn next(reply: &Value) -> Option<String> {
    reply
        .pointer("/response_metadata/next_cursor")
        .and_then(Value::as_str)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_owned)
}

fn more(reply: &Value) -> bool {
    reply
        .get("has_more")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn text_at(reply: &Value, pointer: &str, method: &str) -> Result<String, ApiError> {
    reply
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| ApiError::Passing(format!("{method} gave no {}", &pointer[1..])))
}
