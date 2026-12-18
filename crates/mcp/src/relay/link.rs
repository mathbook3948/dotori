//! The open link to one relayed server, over Streamable HTTP or a command's standard input
//! and output, and the requests sent over it.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_secret::Secret;
use reqwest::header::ACCEPT;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::process::Child;
use tokio::process::ChildStdin;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::sync::oneshot;
use tokio::time;

use crate::oauth;

use super::Auth;
use super::LEGACY;
use super::Login;
use super::MODERN;
use super::Reach;
use super::Remote;
use super::messages::Era;
use super::messages::Failure;
use super::messages::UNSUPPORTED_VERSION;
use super::messages::answer_to_server;
use super::messages::event_message;
use super::messages::header_value;
use super::messages::meta;
use super::messages::rpc_error;
use super::messages::shown_icon;
use super::states::Trouble;
use super::states::Unconnected;

const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";
const METHOD: &str = "mcp-method";
const PROBE_WAIT: Duration = Duration::from_secs(5);
const CALL_WAIT: Duration = Duration::from_secs(120);
const LINE: u64 = 16 * 1024 * 1024;
const RETRIES: usize = 8;

pub(super) enum Link {
    Http {
        client: reqwest::Client,
        session_id: Option<Secret<String>>,
        era: Era,
    },
    Command {
        _child: Box<Child>,
        input: Arc<Mutex<ChildStdin>>,
        waiting: Waiting,
        era: Era,
    },
}

impl Link {
    pub(super) fn era(&self) -> &Era {
        match self {
            Self::Http { era, .. } | Self::Command { era, .. } => era,
        }
    }

    fn set_era(&mut self, now: Era) {
        match self {
            Self::Http {
                era, session_id, ..
            } => {
                *era = now;
                *session_id = None;
            }
            Self::Command { era, .. } => *era = now,
        }
    }
}

type Waiting = Arc<std::sync::Mutex<Option<HashMap<u64, oneshot::Sender<Value>>>>>;

async fn read_lines(
    output: tokio::process::ChildStdout,
    waiting: Waiting,
    input: Arc<Mutex<ChildStdin>>,
) {
    let mut lines = BufReader::new(output);
    loop {
        let mut bytes = Vec::new();
        match (&mut lines).take(LINE).read_until(b'\n', &mut bytes).await {
            Ok(0) | Err(_) => {
                waiting.lock().expect("unpoisoned").take();
                return;
            }
            Ok(_) => {}
        }
        let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if message.get("method").is_some() {
            if let Some(answer) = answer_to_server(&message) {
                let _ = input
                    .lock()
                    .await
                    .write_all(format!("{answer}\n").as_bytes())
                    .await;
            }
            continue;
        }
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            continue;
        };
        if let Some(waiter) = waiting
            .lock()
            .expect("unpoisoned")
            .as_mut()
            .and_then(|waiting| waiting.remove(&id))
        {
            let _ = waiter.send(message);
        }
    }
}

async fn read_events<F, Fut>(mut response: reqwest::Response, id: u64, answer: F) -> Option<Value>
where
    F: Fn(Value) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut pending = String::new();
    loop {
        while let Some(end) = pending.find("\n\n") {
            let event: String = pending.drain(..end + 2).collect();
            if let Some(message) = event_message(&event) {
                if message.get("method").is_some() {
                    if let Some(reply) = answer_to_server(&message) {
                        answer(reply).await;
                    }
                } else if message.get("id").and_then(Value::as_u64) == Some(id) {
                    return Some(message);
                }
            }
        }
        match response.chunk().await {
            Ok(Some(chunk)) => pending.push_str(&String::from_utf8_lossy(&chunk).replace('\r', "")),
            _ => {
                pending.push_str("\n\n");
                return event_message(&pending)
                    .filter(|message| message.get("id").and_then(Value::as_u64) == Some(id));
            }
        }
    }
}

impl Remote {
    pub(super) async fn open(&self) -> Result<(), Unconnected> {
        let link = match &self.config.reach {
            Reach::Http { .. } => Link::Http {
                client: reqwest::Client::builder()
                    .timeout(CALL_WAIT)
                    .build()
                    .map_err(|error| error.to_string())?,
                session_id: None,
                era: Era::Modern,
            },
            Reach::Command {
                program,
                args,
                token,
                hidden_env,
            } => {
                let mut command = Command::from(dotori_native::command(program));
                for hidden in hidden_env {
                    command.env_remove(hidden);
                }
                if let Some(given) = token {
                    command.env(&given.variable, given.value.expose());
                }
                let mut child = dotori_native::spawn_async(
                    command
                        .args(args)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .kill_on_drop(true),
                )
                .map_err(|error| {
                    Unconnected::because(
                        Trouble::Unreached,
                        format!("cannot start {program}: {error}"),
                    )
                })?;
                let input = Arc::new(Mutex::new(
                    child.stdin.take().ok_or("the server has no input")?,
                ));
                let output = child.stdout.take().ok_or("the server has no output")?;
                let waiting: Waiting = Arc::new(std::sync::Mutex::new(Some(HashMap::new())));
                tokio::spawn(read_lines(output, Arc::clone(&waiting), Arc::clone(&input)));
                Link::Command {
                    _child: Box::new(child),
                    input,
                    waiting,
                    era: Era::Modern,
                }
            }
        };
        *self.link.lock().await = Some(link);
        let discovered = self
            .exchange("server/discover", json!({}), Vec::new(), PROBE_WAIT)
            .await;
        match discovered {
            Ok(result) => {
                self.named_icon(&result);
                let versions: Vec<&str> = result
                    .get("supportedVersions")
                    .and_then(Value::as_array)
                    .map(|versions| versions.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if versions.contains(&MODERN) {
                    return Ok(());
                }
                if !versions.is_empty() && !versions.iter().any(|v| LEGACY.contains(v)) {
                    return Err(Unconnected::because(
                        Trouble::Unspoken,
                        format!("speaks only {}, which dotori does not", versions.join(", ")),
                    ));
                }
            }
            Err(failure @ Failure::Unsent(_)) => {
                return Err(failure.unconnected("server/discover"));
            }
            Err(failure) if failure.wants_login() => {
                return Err(failure.unconnected("server/discover"));
            }
            Err(failure) => match failure.modern() {
                Some((UNSUPPORTED_VERSION, data)) => {
                    let supported: Vec<&str> = data
                        .get("supported")
                        .and_then(Value::as_array)
                        .map(|versions| versions.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    if !supported.iter().any(|v| LEGACY.contains(v)) {
                        return Err(Unconnected::because(
                            Trouble::Unspoken,
                            format!(
                                "speaks only {}, which dotori does not",
                                supported.join(", ")
                            ),
                        ));
                    }
                }
                Some(_) => return Err(failure.unconnected("server/discover")),
                None => {}
            },
        }
        self.handshake().await
    }

    async fn handshake(&self) -> Result<(), Unconnected> {
        if let Some(link) = self.link.lock().await.as_mut() {
            link.set_era(Era::Legacy(String::from(LEGACY[0])));
        }
        let reply = self
            .exchange(
                "initialize",
                json!({
                    "protocolVersion": LEGACY[0],
                    "capabilities": {},
                    "clientInfo": { "name": "dotori", "version": env!("CARGO_PKG_VERSION") },
                }),
                Vec::new(),
                CALL_WAIT,
            )
            .await
            .map_err(|failure| failure.unconnected("initialize"))?;
        self.named_icon(&reply);
        let agreed = reply
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(LEGACY[0]);
        if !LEGACY.contains(&agreed) {
            return Err(Unconnected::because(
                Trouble::Unspoken,
                format!("speaks only {agreed}, which dotori does not"),
            ));
        }
        if let Some(Link::Http { era, .. } | Link::Command { era, .. }) =
            self.link.lock().await.as_mut()
        {
            *era = Era::Legacy(agreed.to_owned());
        }
        self.notify("notifications/initialized", json!({}))
            .await
            .map_err(Unconnected::from)
    }

    fn named_icon(&self, reply: &Value) {
        if let Ok(mut icon) = self.icon.lock() {
            *icon = reply.get("serverInfo").and_then(shown_icon);
        }
    }

    async fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        let mut link = self.link.lock().await;
        let link = link.as_mut().ok_or("not connected")?;
        let params = if *link.era() == Era::Modern {
            meta(params)
        } else {
            params
        };
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        match link {
            Link::Http {
                client,
                session_id,
                era,
            } => {
                let bearer = match &self.config.reach {
                    Reach::Http {
                        auth: Auth::Token(token),
                        ..
                    } => Some(token.expose().clone()),
                    _ => self
                        .login()
                        .and_then(Login::kept)
                        .map(|kept| kept.access_token.expose().clone()),
                };
                let request = self.post(
                    client,
                    session_id.as_ref(),
                    era,
                    method,
                    &message,
                    bearer.as_deref(),
                )?;
                request.send().await.map_err(|error| error.to_string())?;
                Ok(())
            }
            Link::Command { input, .. } => input
                .lock()
                .await
                .write_all(format!("{message}\n").as_bytes())
                .await
                .map_err(|error| error.to_string()),
        }
    }

    fn post(
        &self,
        client: &reqwest::Client,
        session_id: Option<&Secret<String>>,
        era: &Era,
        method: &str,
        message: &Value,
        bearer: Option<&str>,
    ) -> Result<reqwest::RequestBuilder, String> {
        let Reach::Http { url, .. } = &self.config.reach else {
            return Err(String::from("not an HTTP server"));
        };
        let mut request = client
            .post(url)
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .header(PROTOCOL, era.version())
            .body(message.to_string());
        if let Some(bearer) = bearer {
            request = request.bearer_auth(bearer);
        }
        if let Some(session_id) = session_id {
            request = request.header(SESSION, session_id.expose());
        }
        if *era == Era::Modern && !method.is_empty() {
            request = request.header(METHOD, header_value(method));
        }
        Ok(request)
    }

    pub(super) async fn request(
        &self,
        method: &str,
        params: Value,
        headers: Vec<(String, String)>,
    ) -> Result<Value, Failure> {
        let mut params = params;
        for _ in 0..RETRIES {
            let result = self
                .exchange(method, params.clone(), headers.clone(), CALL_WAIT)
                .await?;
            match result.get("resultType").and_then(Value::as_str) {
                None | Some("complete") => return Ok(result),
                Some("input_required") if result.get("inputRequests").is_none() => {
                    let Some(state) = result.get("requestState").cloned() else {
                        return Err(Failure::Other(format!(
                            "{method}: the server asked again with nothing to send"
                        )));
                    };
                    if let Some(params) = params.as_object_mut() {
                        params.insert(String::from("requestState"), state);
                    }
                }
                Some("input_required" | "task") if method == "tools/call" => return Ok(result),
                Some("input_required") => {
                    return Err(Failure::Other(format!(
                        "{method}: the server asks the owner for input, which dotori gives only \
                         to a tool call"
                    )));
                }
                Some(other) => {
                    return Err(Failure::Other(format!(
                        "{method}: the server answered with an unknown result `{other}`"
                    )));
                }
            }
        }
        Err(Failure::Other(format!(
            "{method}: the server kept asking to be asked again"
        )))
    }

    async fn exchange(
        &self,
        method: &str,
        params: Value,
        headers: Vec<(String, String)>,
        wait: Duration,
    ) -> Result<Value, Failure> {
        let first = self
            .exchange_as(method, params.clone(), headers.clone(), wait, false)
            .await;
        let last = match first {
            Err(Failure::Status { status: 401, .. }) if self.refreshable() => {
                self.exchange_as(method, params, headers, wait, true).await
            }
            other => other,
        };
        if let Err(failure) = &last
            && failure.wants_login()
        {
            self.states.turn_away(&self.config.name);
        }
        last
    }

    fn login(&self) -> Option<&Login> {
        match &self.config.reach {
            Reach::Http {
                auth: Auth::Login(login),
                ..
            } => Some(login),
            _ => None,
        }
    }

    fn refreshable(&self) -> bool {
        self.login()
            .and_then(Login::kept)
            .is_some_and(|kept| kept.refresh_token.is_some())
    }

    async fn bearer(&self, refresh_now: bool) -> Option<String> {
        let Reach::Http { auth, .. } = &self.config.reach else {
            return None;
        };
        match auth {
            Auth::None => None,
            Auth::Token(token) => Some(token.expose().clone()),
            Auth::Login(login) => login.bearer(refresh_now).await,
        }
    }

    async fn exchange_as(
        &self,
        method: &str,
        params: Value,
        headers: Vec<(String, String)>,
        wait: Duration,
        refresh_now: bool,
    ) -> Result<Value, Failure> {
        let bearer = self.bearer(refresh_now).await;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut link = self.link.lock().await;
        let Some(open) = link.as_mut() else {
            return Err(Failure::Unsent(String::from("not connected")));
        };
        let modern = *open.era() == Era::Modern;
        let params = if modern { meta(params) } else { params };
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = match open {
            Link::Http {
                client,
                session_id,
                era,
            } => {
                let mut request = self
                    .post(
                        client,
                        session_id.as_ref(),
                        era,
                        method,
                        &message,
                        bearer.as_deref(),
                    )
                    .map_err(Failure::Other)?;
                for (name, value) in &headers {
                    request = request.header(name.as_str(), value.as_str());
                }
                let had_session = session_id.is_some();
                let client = client.clone();
                let session_id = session_id.clone();
                let era = era.clone();
                drop(link);
                let response = request.send().await.map_err(|error| {
                    if error.is_connect() {
                        Failure::Unsent(error.to_string())
                    } else {
                        Failure::Other(error.to_string())
                    }
                })?;
                let status = response.status();
                let challenge = response
                    .headers()
                    .get(reqwest::header::WWW_AUTHENTICATE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(oauth::challenge)
                    .map(Box::new);
                if !modern
                    && let Some(given) = response
                        .headers()
                        .get(SESSION)
                        .and_then(|value| value.to_str().ok())
                    && let Some(Link::Http { session_id, .. }) = self.link.lock().await.as_mut()
                {
                    *session_id = Some(Secret::from(given));
                }
                if status == reqwest::StatusCode::NOT_FOUND && had_session {
                    return Err(Failure::Unsent(String::from(
                        "the server forgot this session",
                    )));
                }
                let kind = response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let found = if kind.starts_with("text/event-stream") {
                    let answer = |request: Value| {
                        let bearer = bearer.clone();
                        let client = client.clone();
                        let session_id = session_id.clone();
                        let era = era.clone();
                        async move {
                            if let Ok(post) = self.post(
                                &client,
                                session_id.as_ref(),
                                &era,
                                "",
                                &request,
                                bearer.as_deref(),
                            ) {
                                let _ = post.send().await;
                            }
                        }
                    };
                    read_events(response, id, answer).await
                } else {
                    let text = response
                        .text()
                        .await
                        .map_err(|error| Failure::Other(error.to_string()))?;
                    serde_json::from_str(&text).ok()
                };
                if !status.is_success() {
                    return Err(Failure::Status {
                        status: status.as_u16(),
                        body: found,
                        challenge,
                    });
                }
                found.ok_or_else(|| Failure::Other(format!("gave no answer to {method}")))?
            }
            Link::Command { input, waiting, .. } => {
                let (tx, rx) = oneshot::channel();
                match waiting.lock().expect("unpoisoned").as_mut() {
                    Some(waiting) => waiting.insert(id, tx),
                    None => return Err(Failure::Unsent(String::from("the server stopped"))),
                };
                let input = Arc::clone(input);
                let waiting = Arc::clone(waiting);
                drop(link);
                if let Err(error) = input
                    .lock()
                    .await
                    .write_all(format!("{message}\n").as_bytes())
                    .await
                {
                    if let Some(waiting) = waiting.lock().expect("unpoisoned").as_mut() {
                        waiting.remove(&id);
                    }
                    return Err(Failure::Unsent(format!("the server stopped: {error}")));
                }
                match time::timeout(wait, rx).await {
                    Ok(Ok(answer)) => answer,
                    Ok(Err(_)) => return Err(Failure::Other(String::from("the server stopped"))),
                    Err(_) => {
                        if let Some(waiting) = waiting.lock().expect("unpoisoned").as_mut() {
                            waiting.remove(&id);
                        }
                        let params = json!({ "requestId": id, "reason": "no answer in time" });
                        let params = if modern { meta(params) } else { params };
                        let cancel = json!({
                            "jsonrpc": "2.0",
                            "method": "notifications/cancelled",
                            "params": params,
                        });
                        let _ = input
                            .lock()
                            .await
                            .write_all(format!("{cancel}\n").as_bytes())
                            .await;
                        return Err(Failure::Late);
                    }
                }
            }
        };
        match rpc_error(&answer) {
            Some((code, message, data)) => Err(Failure::Rpc {
                code,
                message,
                data,
            }),
            None => Ok(answer.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    pub(super) async fn speaks_modern_http(&self) -> bool {
        self.link
            .lock()
            .await
            .as_ref()
            .is_some_and(|link| *link.era() == Era::Modern && matches!(link, Link::Http { .. }))
    }
}
