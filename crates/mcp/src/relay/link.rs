//! The open link to one relayed server, over Streamable HTTP or a command's standard input
//! and output, and the requests sent over it.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use dotori_secret::Secret;
use reqwest::header::ACCEPT;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio::process::Child;
use tokio::process::ChildStdin;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::sync::oneshot;
use tokio::time;

use super::Auth;
use super::LEGACY;
use super::Login;
use super::MODERN;
use super::Reach;
use super::Remote;
use super::messages::Era;
use super::messages::Failure;
use super::messages::UNSUPPORTED_VERSION;
use super::messages::header_value;
use super::messages::meta;
use super::messages::shown_icon;
use super::states::Trouble;
use super::states::Unconnected;

const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";
const METHOD: &str = "mcp-method";
const PROBE_WAIT: Duration = Duration::from_secs(5);
const CALL_WAIT: Duration = Duration::from_secs(120);
#[cfg(not(test))]
pub(super) const LINE: usize = 16 * 1024 * 1024;
#[cfg(test)]
pub(super) const LINE: usize = 64 * 1024;
const RETRIES: usize = 8;

pub(super) enum Link {
    Http {
        client: reqwest::Client,
        session_id: Option<Secret<String>>,
        era: Era,
    },
    Command {
        _group: dotori_native::Group,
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

impl Remote {
    pub(super) async fn open(&self) -> Result<(), Unconnected> {
        let link = match &self.config.reach {
            Reach::Http { .. } => Link::Http {
                client: dotori_http::client()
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
                let (mut child, group) = dotori_native::spawn_grouped(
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
                    _group: group,
                    _child: Box::new(child),
                    input,
                    waiting,
                    era: Era::Modern,
                }
            }
        };
        *self.link.lock().await = Some(link);
        if matches!(self.config.reach, Reach::Command { .. }) {
            return self.probe_in_order().await;
        }
        let discovered = self
            .exchange("server/discover", json!({}), Vec::new(), PROBE_WAIT)
            .await;
        if self.speaks_modern(discovered)? {
            return Ok(());
        }
        self.handshake().await
    }

    async fn probe_in_order(&self) -> Result<(), Unconnected> {
        let mut discover = self
            .ask("server/discover", json!({}))
            .await
            .map_err(|failure| failure.unconnected("server/discover"))?;
        if let Ok(discovered) = time::timeout(PROBE_WAIT, discover.answer()).await {
            if self.speaks_modern(discovered)? {
                return Ok(());
            }
            return self.handshake().await;
        }
        self.set_era(Era::Legacy(String::from(LEGACY[0]))).await;
        let mut initialize = self
            .ask("initialize", initialize_params())
            .await
            .map_err(|failure| failure.unconnected("initialize"))?;
        let first = time::timeout(CALL_WAIT, async {
            tokio::select! {
                biased;
                discovered = discover.answer() => Ok(discovered),
                reply = initialize.answer() => Err(reply),
            }
        })
        .await;
        match first {
            Err(_) => {
                discover.cancel("no answer in time").await;
                initialize.cancel("no answer in time").await;
                Err(Failure::Late.unconnected("initialize"))
            }
            Ok(Err(reply)) => {
                discover.cancel("answered the handshake first").await;
                self.initialized(reply).await
            }
            Ok(Ok(discovered)) => match self.speaks_modern(discovered) {
                Ok(true) => {
                    initialize.cancel("answered the probe first").await;
                    self.set_era(Era::Modern).await;
                    Ok(())
                }
                Ok(false) => self.initialized(initialize.within(CALL_WAIT).await).await,
                Err(unconnected) => {
                    initialize.cancel("cannot be spoken to").await;
                    Err(unconnected)
                }
            },
        }
    }

    fn speaks_modern(&self, discovered: Result<Value, Failure>) -> Result<bool, Unconnected> {
        match discovered {
            Ok(result) => {
                self.named_icon(&result);
                let versions: Vec<&str> = result
                    .get("supportedVersions")
                    .and_then(Value::as_array)
                    .map(|versions| versions.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if versions.contains(&MODERN) {
                    return Ok(true);
                }
                if !versions.is_empty() && !versions.iter().any(|v| LEGACY.contains(v)) {
                    return Err(Unconnected::because(
                        Trouble::Unspoken,
                        format!("speaks only {}, which dotori does not", versions.join(", ")),
                    ));
                }
                Ok(false)
            }
            Err(failure @ Failure::Unsent(_)) => Err(failure.unconnected("server/discover")),
            Err(failure) if failure.wants_login() => Err(failure.unconnected("server/discover")),
            Err(failure) => match failure.modern() {
                Some((UNSUPPORTED_VERSION, data)) => {
                    let supported: Vec<&str> = data
                        .get("supported")
                        .and_then(Value::as_array)
                        .map(|versions| versions.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    if supported.iter().any(|v| LEGACY.contains(v)) {
                        Ok(false)
                    } else {
                        Err(Unconnected::because(
                            Trouble::Unspoken,
                            format!(
                                "speaks only {}, which dotori does not",
                                supported.join(", ")
                            ),
                        ))
                    }
                }
                Some(_) => Err(failure.unconnected("server/discover")),
                None => Ok(false),
            },
        }
    }

    async fn set_era(&self, now: Era) {
        if let Some(link) = self.link.lock().await.as_mut() {
            link.set_era(now);
        }
    }

    async fn handshake(&self) -> Result<(), Unconnected> {
        self.set_era(Era::Legacy(String::from(LEGACY[0]))).await;
        let reply = self
            .exchange("initialize", initialize_params(), Vec::new(), CALL_WAIT)
            .await;
        self.initialized(reply).await
    }

    async fn initialized(&self, reply: Result<Value, Failure>) -> Result<(), Unconnected> {
        let reply = reply.map_err(|failure| failure.unconnected("initialize"))?;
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

    pub(super) async fn speaks_modern_http(&self) -> bool {
        self.link
            .lock()
            .await
            .as_ref()
            .is_some_and(|link| *link.era() == Era::Modern && matches!(link, Link::Http { .. }))
    }
}

fn initialize_params() -> Value {
    json!({
        "protocolVersion": LEGACY[0],
        "capabilities": {},
        "clientInfo": { "name": "dotori", "version": env!("CARGO_PKG_VERSION") },
    })
}

mod exchanges;

use exchanges::read_lines;
