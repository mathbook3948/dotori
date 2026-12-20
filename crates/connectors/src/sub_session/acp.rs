//! A sub-session over the Agent Client Protocol, version 1: dotori is the client, and the coding
//! agent it started answers on its standard input and output, one JSON-RPC message a line.

use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

use super::PermissionAsk;
use super::rpc::ANSWER_LIMIT;
use super::rpc::CUT;
use super::rpc::Ended;
use super::rpc::Job;
use super::rpc::Listener;
use super::rpc::Stop;
use super::rpc::Wire;

const VERSION: u64 = 1;
const AUTH_REQUIRED: i64 = -32000;

/// Runs `job` with the agent that reads `writer` and writes `reader`, and gives its last answer.
pub(crate) async fn run<R, W>(reader: R, writer: W, job: &Job<'_>) -> Result<String, Ended>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut wire = Wire::new(job.agent, reader, writer, true, job.limit);
    let mut session = Session {
        job,
        reply: Reply::default(),
        id: None,
    };
    session.work(&mut wire).await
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

struct Session<'a> {
    job: &'a Job<'a>,
    reply: Reply,
    id: Option<String>,
}

impl Session<'_> {
    async fn work<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<String, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let job = self.job;
        let agent = job.agent;
        let started = wire
            .call(
                self,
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
            wire.call(self, "session/new", session)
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
        self.id = Some(id.clone());
        if let Some(model) = job.model {
            let config = model_option(&opened, model).map_err(|why| format!("{agent} {why}"))?;
            wire.call(
                self,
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
        let answered = wire
            .call(
                self,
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
            Some("cancelled") if wire.stopping() => Err(Ended::Late),
            Some(reason) => Err(Ended::Failed(format!("{agent} stopped: {reason}"))),
            None => Err(Ended::Failed(format!("{agent} stopped without a reason"))),
        }
    }
}

impl Listener for Session<'_> {
    async fn heard<L, W>(&mut self, wire: &mut Wire<L, W>, message: Value) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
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
            return wire.refuse(id, method).await;
        }
        let options = params
            .get("options")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let job = self.job;
        let ask = permission_ask(params.get("toolCall").unwrap_or(&Value::Null));
        let allowed = wire
            .within(self, job.approver.approve(job.spec, ask))
            .await?;
        let outcome = match allowed.and_then(|allowed| chosen(&options, allowed)) {
            Some(option) => json!({ "outcome": "selected", "optionId": option }),
            None => json!({ "outcome": "cancelled" }),
        };
        wire.respond(id, json!({ "outcome": outcome })).await
    }
}

impl Stop for Session<'_> {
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
