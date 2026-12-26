//! The Agent Client Protocol, version 1: dotori is the client, and the coding agent it started
//! answers on its standard input and output, one JSON-RPC message a line.

use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

use super::Asker;
use super::Opening;
use super::PermissionAsk;
use super::Piece;
use super::steps;
use super::wire::ANSWER_LIMIT;
use super::wire::CUT;
use super::wire::Ended;
use super::wire::Listener;
use super::wire::Stop;
use super::wire::Wire;

const VERSION: u64 = 1;
const AUTH_REQUIRED: i64 = -32000;
const NO_IMAGES: &str = "[A picture was here, but this agent cannot take pictures.]";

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
                if self.text.len() + text.len() <= ANSWER_LIMIT {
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

/// A session of an agent that speaks the Agent Client Protocol.
pub(crate) struct Session {
    id: String,
    system: Option<String>,
    images: bool,
    resumable: bool,
}

impl Session {
    pub(crate) async fn open<L, W>(
        wire: &mut Wire<L, W>,
        opening: &Opening<'_>,
        asker: &dyn Asker,
    ) -> Result<Self, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut heard = Heard::new(asker, None);
        let agent = opening.agent;
        let started = wire
            .call(
                &mut heard,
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
        let servers = match opening.mcp {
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
        let images = capabilities.pointer("/promptCapabilities/image") == Some(&Value::Bool(true));
        let own_system = capabilities
            .pointer("/sessionCapabilities/systemPrompt")
            .is_some_and(Value::is_object);
        let can_resume = capabilities
            .pointer("/sessionCapabilities/resume")
            .is_some_and(Value::is_object);
        let can_load = capabilities.get("loadSession") == Some(&Value::Bool(true));
        let resumable = can_resume || can_load;
        let mut session = json!({ "cwd": opening.folder, "mcpServers": servers });
        let mut system = opening.system.map(str::to_owned);
        if opening.resume.is_none()
            && own_system
            && let Some(text) = system.take()
        {
            session["systemPrompt"] = json!({
                "mode": "append",
                "content": [{ "type": "text", "text": text }],
            });
        }
        let (opened, id) = if let Some(resume) = opening.resume {
            let method = if can_resume {
                "session/resume"
            } else if can_load {
                heard.replaying = true;
                "session/load"
            } else {
                return Err(Ended::Failed(format!(
                    "{agent} cannot resume a previous session"
                )));
            };
            system = None;
            session["sessionId"] = json!(resume);
            let opened = wire
                .call(&mut heard, method, session)
                .await?
                .map_err(|refused| match refused.code {
                    AUTH_REQUIRED => format!("{agent} is not signed in: {}", refused.message),
                    _ => format!("{agent} could not resume the session: {}", refused.message),
                })?;
            heard.replaying = false;
            let id = opened
                .get("sessionId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .unwrap_or(resume)
                .to_owned();
            (opened, id)
        } else {
            let opened = wire
                .call(&mut heard, "session/new", session)
                .await?
                .map_err(|refused| match refused.code {
                    AUTH_REQUIRED => format!("{agent} is not signed in: {}", refused.message),
                    _ => format!("{agent} could not open a session: {}", refused.message),
                })?;
            let id = opened
                .get("sessionId")
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| format!("{agent} opened a session without an id"))?
                .to_owned();
            (opened, id)
        };
        heard.id = Some(id.clone());
        if let Some(model) = opening.model
            && (opening.resume.is_none() || opened.get("configOptions").is_some())
        {
            let config = model_option(&opened, model).map_err(|why| format!("{agent} {why}"))?;
            wire.call(
                &mut heard,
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
        Ok(Self {
            id,
            system,
            images,
            resumable,
        })
    }

    pub(crate) fn id(&self) -> Option<&str> {
        self.resumable.then_some(self.id.as_str())
    }

    /// Sends `prompt`, answers what the agent asks until the turn ends, and gives the agent's
    /// last message.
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
        let mut heard = Heard::new(asker, Some(self.id.clone()));
        let agent = wire.agent.clone();
        let mut content: Vec<Value> = Vec::new();
        for piece in prompt {
            content.push(match piece {
                Piece::Text(text) => json!({ "type": "text", "text": text }),
                Piece::Image { media_type, data } if self.images => {
                    json!({ "type": "image", "mimeType": media_type, "data": data })
                }
                Piece::Image { .. } => json!({ "type": "text", "text": NO_IMAGES }),
            });
        }
        if let Some(system) = self.system.take() {
            match content.first_mut() {
                Some(first) if first["type"] == "text" => {
                    let text = first["text"].as_str().unwrap_or_default();
                    first["text"] = json!(format!("{system}\n\n{text}"));
                }
                _ => content.insert(0, json!({ "type": "text", "text": system })),
            }
        }
        let answered = wire
            .call(
                &mut heard,
                "session/prompt",
                json!({ "sessionId": self.id, "prompt": content }),
            )
            .await?
            .map_err(|refused| format!("{agent} failed: {}", refused.message))?;
        match answered.get("stopReason").and_then(Value::as_str) {
            Some("end_turn") => Ok(heard.reply.text.trim().to_owned()),
            Some("cancelled") if wire.stopping() => Err(Ended::Late),
            Some(reason) => Err(Ended::Failed(format!("{agent} stopped: {reason}"))),
            None => Err(Ended::Failed(format!("{agent} stopped without a reason"))),
        }
    }
}

struct Heard<'a> {
    asker: &'a dyn Asker,
    reply: Reply,
    id: Option<String>,
    replaying: bool,
}

impl<'a> Heard<'a> {
    fn new(asker: &'a dyn Asker, id: Option<String>) -> Self {
        Self {
            asker,
            reply: Reply::default(),
            id,
            replaying: false,
        }
    }
}

impl Listener for Heard<'_> {
    async fn heard<L, W>(&mut self, wire: &mut Wire<L, W>, message: Value) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").unwrap_or(&Value::Null);
        if method == "session/update" {
            if !self.replaying
                && let Some(update) = params.get("update")
            {
                self.reply.heard(update);
                if update.get("sessionUpdate").and_then(Value::as_str) == Some("tool_call")
                    && let Some(step) = steps::of_acp(update)
                {
                    self.asker.step(step);
                }
            }
            return Ok(());
        }
        let Some(id) = message.get("id").cloned() else {
            return Ok(());
        };
        if method != "session/request_permission" {
            return wire.refuse(id, method).await;
        }
        let options = params
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let asker = self.asker;
        let ask = permission_ask(params.get("toolCall").unwrap_or(&Value::Null));
        let allowed = wire.within(self, asker.allow(ask)).await?;
        let outcome = match allowed.and_then(|allowed| chosen(&options, allowed)) {
            Some(option) => json!({ "outcome": "selected", "optionId": option }),
            None => json!({ "outcome": "cancelled" }),
        };
        wire.respond(id, json!({ "outcome": outcome })).await
    }
}

impl Stop for Heard<'_> {
    async fn late<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        match self.id.clone() {
            Some(session) => {
                wire.notify("session/cancel", json!({ "sessionId": session }))
                    .await
            }
            None => Err(Ended::Late),
        }
    }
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
