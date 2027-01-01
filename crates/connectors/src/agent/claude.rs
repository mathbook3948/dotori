//! Claude Code's stream-json control protocol: dotori writes each prompt as one user message to
//! `claude --print`, answers the requests it sends back on the same channel, and takes the
//! answer from its result.

use std::collections::HashMap;
use std::sync::Arc;

use dotori_core::sub_session::Telling;
use dotori_core::sub_session::Told;
use dotori_mcp::server::Server;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

use super::Asker;
use super::Opening;
use super::PermissionAsk;
use super::Piece;
use super::SERVER;
use super::launch::tail;
use super::steps;
use super::while_working;
use super::wire::Ended;
use super::wire::Steer;
use super::wire::Tools;
use super::wire::Wire;
use super::wire::capped;
use super::wire::unix_ms;

const STOP_ID: &str = "dotori-stop";
const INIT_ID: &str = "dotori-init";
const NO_MODEL: &str = "model_not_found";

/// A session with `claude --print`, which takes its instructions and tools on the command line.
pub(crate) struct Session {
    only: Option<Arc<Server>>,
    session: Option<String>,
    mcp: bool,
    skip_permissions: bool,
}

impl Session {
    pub(crate) async fn open<L, W>(
        wire: &mut Wire<L, W>,
        opening: &Opening<'_>,
    ) -> Result<Self, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let only = opening.only.cloned();
        let session = opening.resume.map(str::to_owned);
        if only.is_some() {
            wire.send(json!({
                "type": "control_request",
                "request_id": INIT_ID,
                "request": { "subtype": "initialize", "sdkMcpServers": [SERVER] },
            }))
            .await?;
        }
        Ok(Self {
            only,
            session,
            mcp: opening.mcp.is_some(),
            skip_permissions: opening.skip_permissions,
        })
    }

    pub(crate) fn id(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Writes `prompt` as one user message, answers what the agent asks until its result, and
    /// gives that. Words said just as the agent gives a result get a turn of their own, so that
    /// result is not the last one yet.
    pub(crate) async fn prompt<L, W>(
        &mut self,
        wire: &mut Wire<L, W>,
        prompt: &[Piece],
        asker: &dyn Asker,
    ) -> Result<String, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut turn = Turn::default();
        let content: Vec<Value> = prompt
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => json!({ "type": "text", "text": text }),
                Piece::Image { media_type, data } => json!({
                    "type": "image",
                    "source": { "type": "base64", "media_type": media_type, "data": data },
                }),
            })
            .collect();
        wire.send(user_message(content.into())).await?;
        let agent = wire.agent.clone();
        loop {
            let message = wire.receive(&mut turn).await?;
            if let Some(id) = message
                .get("session_id")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
            {
                if self.session.as_deref() != Some(id) {
                    wire.keep_session(id);
                }
                self.session = Some(id.to_owned());
            }
            match message.get("type").and_then(Value::as_str) {
                Some("control_request") => {
                    answer(wire, asker, self, &message).await?;
                }
                Some("command_lifecycle") => turn.queue_moved(&message),
                Some("rate_limit_event") => turn.limit = message.get("rate_limit_info").cloned(),
                Some("result") => {
                    let limit = turn.limit.as_ref();
                    let said =
                        result(&agent, &message, limit, wire.stopping()).map_err(|ended| {
                            match ended {
                                Ended::Failed(why) if turn.no_model => Ended::NoModel(why),
                                ended => ended,
                            }
                        })?;
                    if !said.is_empty() {
                        turn.said = said;
                    }
                    if turn.unread.is_empty() || !turn.tells_queue || wire.stopping() {
                        return Ok(turn.said);
                    }
                }
                Some("assistant") => {
                    turn.no_model = message.get("error").and_then(Value::as_str) == Some(NO_MODEL);
                    turn.called(asker, &message);
                }
                Some("user") => turn.returned(&message),
                _ => {}
            }
        }
    }
}

#[derive(Default)]
struct Turn {
    tools: Tools,
    unread: HashMap<String, Telling>,
    tells_queue: bool,
    limit: Option<Value>,
    no_model: bool,
    said: String,
}

fn user_message(content: Value) -> Value {
    json!({
        "type": "user",
        "uuid": uuid::Uuid::now_v7().to_string(),
        "message": { "role": "user", "content": content },
    })
}

impl Steer for Turn {
    fn working(&self) -> bool {
        self.tools.any()
    }

    async fn stuck<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        wire.send(json!({
            "type": "control_request",
            "request_id": STOP_ID,
            "request": { "subtype": "interrupt" },
        }))
        .await
    }

    async fn tell<L, W>(&mut self, wire: &mut Wire<L, W>, telling: Telling) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let words = while_working(&telling.words);
        let message = user_message(json!([{ "type": "text", "text": words }]));
        if let Some(id) = message["uuid"].as_str() {
            self.unread.insert(id.to_owned(), telling);
        }
        wire.send(message).await
    }
}

async fn answer<L, W>(
    wire: &mut Wire<L, W>,
    asker: &dyn Asker,
    session: &Session,
    message: &Value,
) -> Result<(), Ended>
where
    L: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let id = message.get("request_id").cloned().unwrap_or_default();
    let request = message.get("request").unwrap_or(&Value::Null);
    let kind = request.get("subtype").and_then(Value::as_str).unwrap_or("");
    if kind == "mcp_message"
        && let Some(server) = session.only.as_deref()
        && request.get("server_name").and_then(Value::as_str) == Some(SERVER)
    {
        let body = request.get("message").unwrap_or(&Value::Null).to_string();
        let reply = server
            .answer(body.as_bytes())
            .await
            .unwrap_or_else(|| json!({ "jsonrpc": "2.0", "id": 0, "result": {} }));
        return wire
            .send(json!({
                "type": "control_response",
                "response": {
                    "subtype": "success",
                    "request_id": id,
                    "response": { "mcp_response": reply },
                },
            }))
            .await;
    }
    if kind != "can_use_tool" {
        return wire
            .send(json!({
                "type": "control_response",
                "response": {
                    "subtype": "error",
                    "request_id": id,
                    "error": format!("dotori does not offer {kind}"),
                },
            }))
            .await;
    }
    let text = |name: &str| request.get(name).and_then(Value::as_str).map(str::to_owned);
    let tool = text("tool_name").unwrap_or_default();
    let input = request.get("input").cloned().unwrap_or_else(|| json!({}));
    let allowed = if session.skip_permissions || (session.mcp && is_dotori_mcp_tool(&tool)) {
        Some(true)
    } else {
        let ask = PermissionAsk {
            title: text("description")
                .or_else(|| text("display_name"))
                .unwrap_or_else(|| tool.clone()),
            kind: Some(tool),
            input: Some(input.clone()),
            paths: text("blocked_path").into_iter().collect(),
        };
        wire.owing(asker.allow(ask)).await?
    };
    let decision = match allowed {
        Some(true) => json!({ "behavior": "allow", "updatedInput": input }),
        Some(false) => json!({ "behavior": "deny", "message": "The owner declined." }),
        None => {
            json!({ "behavior": "deny", "message": "The sub-session is being stopped.", "interrupt": true })
        }
    };
    wire.send(json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": id, "response": decision },
    }))
    .await
}

fn is_dotori_mcp_tool(tool: &str) -> bool {
    tool.strip_prefix("mcp__")
        .and_then(|rest| rest.strip_prefix(SERVER))
        .and_then(|rest| rest.strip_prefix("__"))
        .is_some_and(|name| !name.is_empty())
}

fn blocks<'a>(message: &'a Value, kind: &'static str) -> impl Iterator<Item = &'a Value> {
    message
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(move |block| block.get("type").and_then(Value::as_str) == Some(kind))
}

impl Turn {
    fn queue_moved(&mut self, message: &Value) {
        self.tells_queue = true;
        let Some(id) = message.get("command_uuid").and_then(Value::as_str) else {
            return;
        };
        if let Some(telling) = self.unread.get_mut(id) {
            telling.answer(Ok(Told::Now));
        }
        if message.get("state").and_then(Value::as_str) != Some("queued") {
            self.unread.remove(id);
        }
    }

    fn called(&mut self, asker: &dyn Asker, message: &Value) {
        for block in blocks(message, "tool_use") {
            self.tools.started(block.get("id"));
            let name = block.get("name").and_then(Value::as_str).unwrap_or("");
            let input = block.get("input").unwrap_or(&Value::Null);
            if let Some(step) = steps::of_claude(name, input) {
                asker.step(step);
            }
        }
    }

    fn returned(&mut self, message: &Value) {
        for block in blocks(message, "tool_result") {
            self.tools.ended(block.get("tool_use_id"));
        }
    }
}

fn used_up(message: &Value, limit: &Value) -> bool {
    message.get("api_error_status").and_then(Value::as_u64) == Some(429)
        && limit.get("status").and_then(Value::as_str) == Some("rejected")
        && limit.get("rateLimitType").is_some_and(Value::is_string)
        && limit.get("isUsingOverage").and_then(Value::as_bool) != Some(true)
}

fn result(
    agent: &str,
    message: &Value,
    limit: Option<&Value>,
    stopping: bool,
) -> Result<String, Ended> {
    let text = message
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let failed = message.get("is_error").and_then(Value::as_bool) == Some(true);
    let kind = message.get("subtype").and_then(Value::as_str);
    if stopping && (failed || text.is_empty()) {
        return Err(Ended::Stuck);
    }
    if failed || !matches!(kind, Some("success") | None) {
        let why = match (text, kind) {
            ("", Some(kind)) => format!("{agent} failed: {kind}"),
            ("", None) => format!("{agent} failed"),
            (text, _) => format!("{agent} failed: {}", tail(text)),
        };
        return Err(match limit.filter(|limit| used_up(message, limit)) {
            Some(limit) => Ended::Limited {
                why,
                resets: limit.get("resetsAt").and_then(unix_ms),
            },
            None => Ended::Failed(why),
        });
    }
    Ok(capped(text))
}

#[cfg(test)]
#[path = "claude.test.rs"]
mod tests;
