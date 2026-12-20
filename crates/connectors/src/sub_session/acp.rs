//! A sub-session over the Agent Client Protocol, version 1: dotori is the client, and the coding
//! agent it started answers on its standard input and output, one JSON-RPC message a line.

use std::path::Path;
use std::time::Duration;

use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::time;
use tokio::time::Instant;

use super::Approver;
use super::PermissionAsk;
use super::cli::McpAddress;

const VERSION: u64 = 1;
const AUTH_REQUIRED: i64 = -32000;
const METHOD_NOT_FOUND: i64 = -32601;
const WIND_DOWN: Duration = Duration::from_secs(5);
const LINE_LIMIT: usize = 8 << 20;
const REPLY_LIMIT: usize = 1 << 20;
const CUT: &str = "\n\n[The rest of this answer was cut at 1 MiB.]";

/// What one sub-session asks of the agent.
pub(crate) struct Job<'a> {
    pub(crate) agent: &'a str,
    pub(crate) spec: &'a SubSessionSpec,
    pub(crate) folder: &'a Path,
    pub(crate) mcp: Option<&'a McpAddress>,
    pub(crate) model: Option<&'a str>,
    pub(crate) system: &'a str,
    pub(crate) approver: &'a dyn Approver,
    pub(crate) limit: Duration,
}

/// Runs `job` with the agent that reads `writer` and writes `reader`, and gives its last answer.
pub(crate) async fn run<R, W>(reader: R, writer: W, job: Job<'_>) -> SubSessionOutcome
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut peer = Peer {
        reader,
        line: Vec::new(),
        writer,
        next: 0,
        reply: Reply::default(),
        session: None,
        deadline: Instant::now() + job.limit,
        stopping: false,
    };
    match peer.work(&job).await {
        Ok(text) => SubSessionOutcome::Finished(text),
        Err(Ended::Failed(why)) => SubSessionOutcome::Failed(why),
        Err(Ended::Late) => {
            SubSessionOutcome::Failed(format!("the sub-session did not finish in {:?}", job.limit))
        }
    }
}

enum Ended {
    Failed(String),
    Late,
}

impl From<String> for Ended {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

struct Refused {
    code: i64,
    message: String,
}

#[derive(Default)]
struct Reply {
    message: Option<String>,
    text: String,
    cut: bool,
}

impl Reply {
    fn heard(&mut self, update: &Value) {
        match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => {
                let Some(text) = update.pointer("/content/text").and_then(Value::as_str) else {
                    return;
                };
                let message = update
                    .get("messageId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if message.is_some() && message != self.message {
                    self.text.clear();
                    self.cut = false;
                }
                self.message = message;
                if self.cut {
                    return;
                }
                if self.text.len() + text.len() <= REPLY_LIMIT {
                    self.text.push_str(text);
                } else {
                    self.cut = true;
                    self.text.push_str(CUT);
                }
            }
            Some("tool_call" | "tool_call_update") => {
                self.text.clear();
                self.cut = false;
                self.message = None;
            }
            _ => {}
        }
    }
}

struct Peer<L, W> {
    reader: L,
    line: Vec<u8>,
    writer: W,
    next: u64,
    reply: Reply,
    session: Option<String>,
    deadline: Instant,
    stopping: bool,
}

impl<L, W> Peer<L, W>
where
    L: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    async fn work(&mut self, job: &Job<'_>) -> Result<String, Ended> {
        let agent = job.agent;
        let started = self
            .call(
                job,
                "initialize",
                json!({
                    "protocolVersion": VERSION,
                    "clientCapabilities": {
                        "fs": { "readTextFile": false, "writeTextFile": false },
                        "terminal": false,
                    },
                    "clientInfo": { "name": "dotori", "version": env!("CARGO_PKG_VERSION") },
                }),
            )
            .await?
            .map_err(|refused| format!("{agent} did not start: {}", refused.message))?;
        if started.get("protocolVersion").and_then(Value::as_u64) != Some(VERSION) {
            return Err(Ended::Failed(format!(
                "{agent} does not speak version {VERSION} of the Agent Client Protocol"
            )));
        }
        let capabilities = started.get("agentCapabilities").unwrap_or(&Value::Null);
        let servers = match job.mcp {
            Some(address) => {
                if capabilities.pointer("/mcpCapabilities/http") != Some(&Value::Bool(true)) {
                    return Err(Ended::Failed(format!(
                        "{agent} cannot reach dotori's tools, as it takes no MCP server over HTTP"
                    )));
                }
                json!([{
                    "type": "http",
                    "name": "dotori",
                    "url": address.url,
                    "headers": [{
                        "name": "Authorization",
                        "value": format!("Bearer {}", address.token.expose()),
                    }],
                }])
            }
            None => json!([]),
        };
        let own_system = capabilities
            .pointer("/sessionCapabilities/systemPrompt")
            .is_some_and(Value::is_object);
        let mut session = json!({ "cwd": job.folder, "mcpServers": servers });
        if own_system {
            session["systemPrompt"] = json!({
                "mode": "append",
                "content": [{ "type": "text", "text": job.system }],
            });
        }
        let opened =
            self.call(job, "session/new", session)
                .await?
                .map_err(|refused| match refused.code {
                    AUTH_REQUIRED => format!("{agent} is not signed in: {}", refused.message),
                    _ => format!("{agent} could not open a session: {}", refused.message),
                })?;
        let id = opened
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{agent} opened a session without an id"))?
            .to_owned();
        self.session = Some(id.clone());
        if let Some(model) = job.model {
            let config = model_option(&opened, model).map_err(|why| format!("{agent} {why}"))?;
            self.call(
                job,
                "session/set_config_option",
                json!({ "sessionId": id, "configId": config, "value": model }),
            )
            .await?
            .map_err(|refused| {
                format!(
                    "{agent} did not take the model {model}: {}",
                    refused.message
                )
            })?;
        }
        let brief = format!("# {}\n\n{}", job.spec.title, job.spec.brief);
        let prompt = if own_system {
            brief
        } else {
            format!("{}\n\n{brief}", job.system)
        };
        let answered = self
            .call(
                job,
                "session/prompt",
                json!({ "sessionId": id, "prompt": [{ "type": "text", "text": prompt }] }),
            )
            .await?
            .map_err(|refused| format!("{agent} failed: {}", refused.message))?;
        match answered.get("stopReason").and_then(Value::as_str) {
            Some("end_turn") => {
                let text = self.reply.text.trim();
                if text.is_empty() {
                    Err(Ended::Failed(format!("{agent} gave no final answer")))
                } else {
                    Ok(text.to_owned())
                }
            }
            Some("cancelled") if self.stopping => Err(Ended::Late),
            Some(reason) => Err(Ended::Failed(format!("{agent} stopped: {reason}"))),
            None => Err(Ended::Failed(format!("{agent} stopped without a reason"))),
        }
    }

    async fn call(
        &mut self,
        job: &Job<'_>,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, Refused>, Ended> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        loop {
            let message = self.receive(job.agent).await?;
            if message.get("method").is_some() {
                self.answer(job, message).await?;
                continue;
            }
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(result) = message.get("result") {
                return Ok(Ok(result.clone()));
            }
            let error = message.get("error").unwrap_or(&Value::Null);
            return Ok(Err(Refused {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("no reason given")
                    .to_owned(),
            }));
        }
    }

    async fn receive(&mut self, agent: &str) -> Result<Value, Ended> {
        loop {
            let room = (LINE_LIMIT + 1).saturating_sub(self.line.len()) as u64;
            let read = tokio::select! {
                read = read_capped(&mut self.reader, &mut self.line, room) => read,
                () = time::sleep_until(self.deadline) => {
                    self.stop().await?;
                    continue;
                }
            };
            let read = read.map_err(|error| format!("{agent} could not be read: {error}"))?;
            if self.line.last() != Some(&b'\n') {
                if read == 0 {
                    return Err(Ended::Failed(format!("{agent} ended before it answered")));
                }
                if self.line.len() > LINE_LIMIT {
                    return Err(Ended::Failed(format!(
                        "{agent} sent a message over {LINE_LIMIT} bytes"
                    )));
                }
                continue;
            }
            let line = std::mem::take(&mut self.line);
            if let Ok(message @ Value::Object(_)) = serde_json::from_slice::<Value>(&line) {
                return Ok(message);
            }
        }
    }

    async fn stop(&mut self) -> Result<(), Ended> {
        if self.stopping {
            return Err(Ended::Late);
        }
        self.stopping = true;
        self.deadline = Instant::now() + WIND_DOWN;
        match self.session.clone() {
            Some(session) => {
                self.send(&json!({
                    "jsonrpc": "2.0",
                    "method": "session/cancel",
                    "params": { "sessionId": session },
                }))
                .await
            }
            None => Err(Ended::Late),
        }
    }

    async fn answer(&mut self, job: &Job<'_>, message: Value) -> Result<(), Ended> {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").unwrap_or(&Value::Null);
        if method == "session/update" {
            if let Some(update) = params.get("update") {
                self.reply.heard(update);
            }
            return Ok(());
        }
        let Some(id) = message.get("id").cloned() else {
            return Ok(());
        };
        if method != "session/request_permission" {
            return self
                .send(&json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": METHOD_NOT_FOUND, "message": format!("dotori does not offer {method}") },
                }))
                .await;
        }
        let options = params
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let allowed = if self.stopping {
            None
        } else {
            let ask = permission_ask(params.get("toolCall").unwrap_or(&Value::Null));
            tokio::select! {
                allowed = job.approver.approve(job.spec, ask) => Some(allowed),
                () = time::sleep_until(self.deadline) => {
                    self.stop().await?;
                    None
                }
            }
        };
        let outcome = match allowed.and_then(|allowed| chosen(&options, allowed)) {
            Some(option) => json!({ "outcome": "selected", "optionId": option }),
            None => json!({ "outcome": "cancelled" }),
        };
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": outcome } }))
            .await
    }

    async fn send(&mut self, message: &Value) -> Result<(), Ended> {
        let mut line = message.to_string();
        line.push('\n');
        self.writer
            .write_all(line.as_bytes())
            .await
            .map_err(|error| Ended::Failed(format!("the agent stopped listening: {error}")))?;
        self.writer
            .flush()
            .await
            .map_err(|error| Ended::Failed(format!("the agent stopped listening: {error}")))
    }
}

async fn read_capped<L>(reader: &mut L, line: &mut Vec<u8>, room: u64) -> std::io::Result<usize>
where
    L: AsyncBufRead + Unpin,
{
    reader.take(room).read_until(b'\n', line).await
}

fn model_option(opened: &Value, model: &str) -> Result<String, String> {
    let options = opened
        .get("configOptions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let option = options
        .iter()
        .find(|option| option.get("category").and_then(Value::as_str) == Some("model"))
        .ok_or("cannot pick a model for a session; a newer version may")?;
    let id = option
        .get("id")
        .and_then(Value::as_str)
        .ok_or("names its model setting without an id")?;
    let offered = option
        .get("options")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let values = offered.iter().flat_map(|entry| match entry.get("options") {
        Some(Value::Array(grouped)) => grouped.iter().collect::<Vec<_>>(),
        _ => vec![entry],
    });
    let mut values = values.filter_map(|entry| entry.get("value").and_then(Value::as_str));
    if values.any(|value| value == model) {
        Ok(id.to_owned())
    } else {
        Err(format!("has no model {model}"))
    }
}

fn permission_ask(call: &Value) -> PermissionAsk {
    let text = |name: &str| call.get(name).and_then(Value::as_str).map(str::to_owned);
    PermissionAsk {
        title: text("title").unwrap_or_default(),
        kind: text("kind"),
        input: call
            .get("rawInput")
            .filter(|input| !input.is_null())
            .cloned(),
        paths: call
            .get("locations")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|location| location.get("path").and_then(Value::as_str))
            .map(str::to_owned)
            .collect(),
    }
}

fn chosen(options: &[Value], allowed: bool) -> Option<Value> {
    let kinds: &[&str] = if allowed {
        &["allow_once", "allow_always"]
    } else {
        &["reject_once", "reject_always"]
    };
    kinds.iter().find_map(|kind| {
        options
            .iter()
            .find(|option| option.get("kind").and_then(Value::as_str) == Some(kind))
            .and_then(|option| option.get("optionId").cloned())
    })
}

#[cfg(test)]
#[path = "acp.test.rs"]
mod tests;
