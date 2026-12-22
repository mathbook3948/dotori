use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_secret::Secret;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::process::ChildStdin;
use tokio::sync::Mutex;
use tokio::sync::oneshot;
use tokio::time;

use crate::fetch;
use crate::oauth;

use super::super::Auth;
use super::super::Login;
use super::super::Reach;
use super::super::Remote;
use super::super::messages::Era;
use super::super::messages::Failure;
use super::super::messages::answer_to_server;
use super::super::messages::event_message;
use super::super::messages::meta;
use super::super::messages::rpc_error;
use super::LINE;
use super::Link;
use super::SESSION;
use super::Waiting;

pub(super) async fn read_lines(
    output: tokio::process::ChildStdout,
    waiting: Waiting,
    input: Arc<Mutex<ChildStdin>>,
) {
    let mut lines = BufReader::new(output);
    loop {
        let mut bytes = Vec::new();
        match (&mut lines)
            .take(LINE as u64)
            .read_until(b'\n', &mut bytes)
            .await
        {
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

async fn read_events<F, Fut>(
    mut response: reqwest::Response,
    id: u64,
    answer: F,
) -> Result<Option<Value>, String>
where
    F: Fn(Value) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut pending = String::new();
    let mut scanned = 0;
    loop {
        while let Some(end) = pending.as_bytes()[scanned..]
            .windows(2)
            .position(|pair| pair == b"\n\n")
            .map(|at| at + scanned)
        {
            scanned = 0;
            let event: String = pending.drain(..end + 2).collect();
            if let Some(message) = event_message(&event) {
                if message.get("method").is_some() {
                    if let Some(reply) = answer_to_server(&message) {
                        answer(reply).await;
                    }
                } else if message.get("id").and_then(Value::as_u64) == Some(id) {
                    return Ok(Some(message));
                }
            }
        }
        scanned = pending.len().saturating_sub(1);
        if pending.len() > LINE {
            return Err(format!("the server sent an event larger than {LINE} bytes"));
        }
        match response.chunk().await {
            Ok(Some(chunk)) => pending.push_str(&String::from_utf8_lossy(&chunk).replace('\r', "")),
            _ => {
                pending.push_str("\n\n");
                return Ok(event_message(&pending)
                    .filter(|message| message.get("id").and_then(Value::as_u64) == Some(id)));
            }
        }
    }
}

impl Remote {
    pub(super) async fn exchange(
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
        match &last {
            Err(failure) if failure.wants_login() => self
                .states
                .turn_away(&self.config.name, failure.refused_token()),
            Err(_) => {}
            Ok(_) if method == "tools/call" => self.states.let_in(&self.config.name),
            Ok(_) => {}
        }
        last
    }

    pub(super) fn login(&self) -> Option<&Login> {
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
                    read_events(response, id, answer)
                        .await
                        .map_err(Failure::Other)?
                } else {
                    let mut response = response;
                    let bytes = fetch::body(&mut response, LINE)
                        .await
                        .map_err(Failure::Other)?;
                    serde_json::from_slice(&bytes).ok()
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
                let input = Arc::clone(input);
                let waiting = Arc::clone(waiting);
                drop(link);
                return Pending::send(id, modern, &message, input, waiting)
                    .await?
                    .within(wait)
                    .await;
            }
        };
        outcome(&answer)
    }

    pub(super) async fn ask(&self, method: &str, params: Value) -> Result<Pending, Failure> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let link = self.link.lock().await;
        let Some(Link::Command {
            input,
            waiting,
            era,
            ..
        }) = link.as_ref()
        else {
            return Err(Failure::Unsent(String::from(
                "not linked through standard input",
            )));
        };
        let modern = *era == Era::Modern;
        let params = if modern { meta(params) } else { params };
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let input = Arc::clone(input);
        let waiting = Arc::clone(waiting);
        drop(link);
        Pending::send(id, modern, &message, input, waiting).await
    }
}

pub(super) struct Pending {
    id: u64,
    modern: bool,
    answer: oneshot::Receiver<Value>,
    input: Arc<Mutex<ChildStdin>>,
    waiting: Waiting,
}

impl Pending {
    async fn send(
        id: u64,
        modern: bool,
        message: &Value,
        input: Arc<Mutex<ChildStdin>>,
        waiting: Waiting,
    ) -> Result<Self, Failure> {
        let (tx, answer) = oneshot::channel();
        match waiting.lock().expect("unpoisoned").as_mut() {
            Some(open) => {
                open.insert(id, tx);
            }
            None => return Err(Failure::Unsent(String::from("the server stopped"))),
        }
        let written = input
            .lock()
            .await
            .write_all(format!("{message}\n").as_bytes())
            .await;
        let pending = Self {
            id,
            modern,
            answer,
            input,
            waiting,
        };
        written
            .map(|()| pending)
            .map_err(|error| Failure::Unsent(format!("the server stopped: {error}")))
    }

    pub(super) async fn answer(&mut self) -> Result<Value, Failure> {
        match (&mut self.answer).await {
            Ok(answer) => outcome(&answer),
            Err(_) => Err(Failure::Other(String::from("the server stopped"))),
        }
    }

    pub(super) async fn within(mut self, wait: Duration) -> Result<Value, Failure> {
        match time::timeout(wait, self.answer()).await {
            Ok(answered) => answered,
            Err(_) => {
                self.cancel("no answer in time").await;
                Err(Failure::Late)
            }
        }
    }

    pub(super) async fn cancel(self, reason: &str) {
        let params = json!({ "requestId": self.id, "reason": reason });
        let params = if self.modern { meta(params) } else { params };
        let cancel = json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": params,
        });
        let _ = self
            .input
            .lock()
            .await
            .write_all(format!("{cancel}\n").as_bytes())
            .await;
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(waiting) = self.waiting.lock().expect("unpoisoned").as_mut() {
            waiting.remove(&self.id);
        }
    }
}

fn outcome(answer: &Value) -> Result<Value, Failure> {
    match rpc_error(answer) {
        Some((code, message, data)) => Err(Failure::Rpc {
            code,
            message,
            data,
        }),
        None => Ok(answer.get("result").cloned().unwrap_or(Value::Null)),
    }
}
