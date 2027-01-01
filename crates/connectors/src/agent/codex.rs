//! Codex's app-server protocol: dotori is the client of `codex app-server`, which answers on its
//! standard input and output, one JSON-RPC message a line.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::LazyLock;

use dotori_core::sub_session::Telling;
use dotori_core::sub_session::Told;
use dotori_core::sub_session::Untold;
use dotori_mcp::server::Server;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

use super::Asker;
use super::Opening;
use super::PermissionAsk;
use super::Piece;
use super::launch::TOKEN_VARIABLE;
use super::launch::TOOL_WAIT;
use super::steps;
use super::while_working;
use super::wire::Ended;
use super::wire::Listener;
use super::wire::Steer;
use super::wire::Tools;
use super::wire::Wire;
use super::wire::capped;
use super::wire::unix_ms;

static CHAT_CONFIG: LazyLock<Value> = LazyLock::new(|| {
    json!({
        "features": {
            "shell_tool": false,
            "unified_exec": false,
            "multi_agent": false,
            "image_generation": false,
            "apps": false,
            "plugins": false,
            "tool_suggest": false,
        },
        "web_search": "disabled",
    })
});

const TOOLS: [&str; 6] = [
    "commandExecution",
    "fileChange",
    "webSearch",
    "imageGeneration",
    "imageView",
    "functionCallOutput",
];

const USAGE_LIMIT: &str = "usageLimitExceeded";
const SPEND_LIMITS: [&str; 4] = [
    "apiKeySpendLimitExceeded",
    "projectSpendLimitExceeded",
    "organizationSpendLimitExceeded",
    "gatewaySpendLimitExceeded",
];

/// A thread of `codex app-server`.
pub(crate) struct Session {
    id: String,
    only: Option<Arc<Server>>,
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
        let only = opening.only.cloned();
        let mut thread = Thread::new(asker, None, None);
        let agent = opening.agent.program();
        wire.call(
            &mut thread,
            "initialize",
            json!({
                "clientInfo": {
                    "name": "dotori",
                    "title": "dotori",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": {
                    "experimentalApi": only.is_some() || opening.outbox.is_some(),
                    "requestAttestation": false,
                },
            }),
        )
        .await?
        .map_err(|refused| format!("{agent} did not start: {}", refused.message))?;
        wire.notify("initialized", Value::Null).await?;
        let mut start = match &only {
            Some(server) => json!({
                "cwd": opening.folder,
                "approvalPolicy": "never",
                "sandbox": "read-only",
                "ephemeral": true,
                "baseInstructions": opening.system.unwrap_or_default(),
                "config": CHAT_CONFIG.clone(),
                "dynamicTools": dynamic_tools(server).await,
            }),
            None => {
                let (approval, sandbox) = if opening.skip_permissions {
                    ("never", "danger-full-access")
                } else {
                    ("on-request", "workspace-write")
                };
                let mut start = json!({
                    "cwd": opening.folder,
                    "approvalPolicy": approval,
                    "approvalsReviewer": "auto_review",
                    "sandbox": sandbox,
                });
                if let Some(outbox) = opening.outbox {
                    start["runtimeWorkspaceRoots"] = json!([opening.folder, outbox]);
                }
                if let Some(system) = opening.system {
                    start["developerInstructions"] = json!(system);
                }
                start
            }
        };
        if let Some(model) = opening.model {
            start["model"] = json!(model);
        }
        if let Some(address) = opening.mcp {
            start["config"] = json!({
                "mcp_servers": {
                    super::SERVER: {
                        "url": address.url,
                        "bearer_token_env_var": TOKEN_VARIABLE,
                        "default_tools_approval_mode": "approve",
                        "tool_timeout_sec": TOOL_WAIT.as_secs(),
                    },
                },
            });
        }
        let method = if let Some(thread_id) = opening.resume {
            start["threadId"] = json!(thread_id);
            "thread/resume"
        } else {
            "thread/start"
        };
        let started = wire
            .call(&mut thread, method, start)
            .await?
            .map_err(|refused| {
                if opening.resume.is_some() {
                    format!("{agent} could not resume the session: {}", refused.message)
                } else {
                    format!("{agent} could not open a session: {}", refused.message)
                }
            })?;
        let id = started
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .or(opening.resume)
            .ok_or_else(|| format!("{agent} opened a session without an id"))?
            .to_owned();
        Ok(Self { id, only })
    }

    pub(crate) fn id(&self) -> Option<&str> {
        Some(&self.id)
    }

    /// Starts a turn with `prompt`, answers what the agent asks until the turn ends, and gives
    /// its final answer.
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
        let mut thread = Thread::new(asker, self.only.as_deref(), Some(self.id.clone()));
        let agent = wire.agent.clone();
        let input: Vec<Value> = prompt
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) => json!({ "type": "text", "text": text, "text_elements": [] }),
                Piece::Image { media_type, data } => json!({
                    "type": "image",
                    "url": format!("data:{media_type};base64,{data}"),
                }),
            })
            .collect();
        let turned = wire
            .call(
                &mut thread,
                "turn/start",
                json!({ "threadId": self.id, "input": input }),
            )
            .await?
            .map_err(|refused| format!("{agent} failed: {}", refused.message))?;
        thread.turn = turned
            .pointer("/turn/id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if wire.stopping() {
            thread.stuck(wire).await?;
        }
        wire.serve(&mut thread).await?;
        let turn = thread.ended.take().unwrap_or_default();
        match turn.get("status").and_then(Value::as_str) {
            Some("completed") => Ok(thread
                .answer
                .take()
                .filter(|text| !text.trim().is_empty())
                .or_else(|| thread.last.take())
                .map(|text| text.trim().to_owned())
                .unwrap_or_default()),
            Some("interrupted") if wire.stopping() => Err(Ended::Stuck),
            Some("failed") => {
                let why = turn
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("no reason given");
                let why = format!("{agent} failed: {why}");
                let info = turn
                    .pointer("/error/codexErrorInfo")
                    .and_then(Value::as_str);
                Err(match info {
                    Some(USAGE_LIMIT) => Ended::Limited {
                        why,
                        resets: thread.limits.as_ref().and_then(resets),
                    },
                    Some(info) if SPEND_LIMITS.contains(&info) => {
                        Ended::Limited { why, resets: None }
                    }
                    _ => Ended::Failed(why),
                })
            }
            Some(status) => Err(Ended::Failed(format!("{agent} stopped: {status}"))),
            None => Err(Ended::Failed(format!("{agent} stopped without a reason"))),
        }
    }
}

fn resets(limits: &Value) -> Option<i64> {
    ["primary", "secondary"]
        .into_iter()
        .filter_map(|window| limits.get(window))
        .filter(|window| {
            window["usedPercent"]
                .as_f64()
                .is_some_and(|used| used >= 100.)
        })
        .filter_map(|window| unix_ms(&window["resetsAt"]))
        .max()
}

struct Thread<'a> {
    asker: &'a dyn Asker,
    only: Option<&'a Server>,
    id: Option<String>,
    turn: Option<String>,
    last: Option<String>,
    answer: Option<String>,
    ended: Option<Value>,
    limits: Option<Value>,
    tools: Tools,
    tellings: HashMap<u64, Telling>,
}

impl<'a> Thread<'a> {
    fn new(asker: &'a dyn Asker, only: Option<&'a Server>, id: Option<String>) -> Self {
        Self {
            asker,
            only,
            id,
            turn: None,
            last: None,
            answer: None,
            ended: None,
            limits: None,
            tools: Tools::default(),
            tellings: HashMap::new(),
        }
    }

    fn completed(&mut self, item: &Value) {
        let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
        if kind == "agentMessage" {
            let text = item.get("text").and_then(Value::as_str).unwrap_or("");
            let text = capped(text);
            if item.get("phase").and_then(Value::as_str) == Some("final_answer") {
                self.answer = Some(text);
            } else {
                self.last = Some(text);
            }
        } else if is_tool(kind) {
            self.tools.ended(item.get("id"));
            self.last = None;
        }
    }

    async fn ask<L, W>(
        &self,
        wire: &mut Wire<L, W>,
        ask: PermissionAsk,
    ) -> Result<Option<bool>, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        wire.owing(self.asker.allow(ask)).await
    }
}

impl Listener for Thread<'_> {
    async fn heard<L, W>(&mut self, wire: &mut Wire<L, W>, message: Value) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").unwrap_or(&Value::Null);
        let Some(id) = message.get("id").cloned() else {
            let ours = self.id.is_some()
                && params.get("threadId").and_then(Value::as_str) == self.id.as_deref();
            match method {
                "item/completed" if ours => self.completed(&params["item"]),
                "item/started" if ours => {
                    let item = &params["item"];
                    if item
                        .get("type")
                        .and_then(Value::as_str)
                        .is_some_and(is_tool)
                    {
                        self.tools.started(item.get("id"));
                    }
                    if let Some(step) = steps::of_codex(item) {
                        self.asker.step(step);
                    }
                }
                "turn/completed" if ours => self.ended = Some(params["turn"].clone()),
                "account/rateLimits/updated" => self.limits = params.get("rateLimits").cloned(),
                _ => {}
            }
            return Ok(());
        };
        let text = |name: &str| params.get(name).and_then(Value::as_str).map(str::to_owned);
        let answer = match method {
            "item/tool/call" => {
                let Some(server) = self.only else {
                    return wire.refuse(id, method).await;
                };
                let call = json!({
                    "jsonrpc": "2.0",
                    "id": 0,
                    "method": "tools/call",
                    "params": {
                        "name": params.get("tool").cloned().unwrap_or_default(),
                        "arguments": params.get("arguments").cloned().unwrap_or_else(|| json!({})),
                    },
                })
                .to_string();
                tool_answer(server.answer(call.as_bytes()).await)
            }
            "item/commandExecution/requestApproval" => {
                let ask = PermissionAsk {
                    title: text("command")
                        .or_else(|| text("reason"))
                        .unwrap_or_else(|| String::from("Run a command")),
                    kind: Some(String::from("execute")),
                    input: params.get("command").filter(|it| !it.is_null()).cloned(),
                    paths: text("cwd").into_iter().collect(),
                };
                let decision = match self.ask(wire, ask).await? {
                    Some(true) => "accept",
                    Some(false) => "decline",
                    None => "cancel",
                };
                json!({ "decision": decision })
            }
            "item/fileChange/requestApproval" => {
                let ask = PermissionAsk {
                    title: text("reason").unwrap_or_else(|| String::from("Change files")),
                    kind: Some(String::from("edit")),
                    input: None,
                    paths: text("grantRoot").into_iter().collect(),
                };
                let decision = match self.ask(wire, ask).await? {
                    Some(true) => "accept",
                    Some(false) => "decline",
                    None => "cancel",
                };
                json!({ "decision": decision })
            }
            "item/permissions/requestApproval" => {
                let wanted = params.get("permissions").cloned().unwrap_or_default();
                let ask = PermissionAsk {
                    title: text("reason").unwrap_or_else(|| String::from("Widen permissions")),
                    kind: Some(String::from("permissions")),
                    input: Some(wanted.clone()),
                    paths: text("cwd").into_iter().collect(),
                };
                let granted = match self.ask(wire, ask).await? {
                    Some(true) => wanted
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(_, value)| !value.is_null())
                        .map(|(name, value)| (name.clone(), value.clone()))
                        .collect::<Map<_, _>>(),
                    _ => Map::new(),
                };
                json!({ "permissions": granted, "scope": "turn" })
            }
            "execCommandApproval" => {
                let command = params
                    .get("command")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(Value::as_str)
                    .map(quoted)
                    .collect::<Vec<_>>()
                    .join(" ");
                let ask = PermissionAsk {
                    title: command,
                    kind: Some(String::from("execute")),
                    input: params.get("command").cloned(),
                    paths: text("cwd").into_iter().collect(),
                };
                let allowed = self.ask(wire, ask).await?;
                json!({ "decision": review(allowed) })
            }
            "applyPatchApproval" => {
                let paths = params
                    .get("fileChanges")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flat_map(Map::keys)
                    .cloned()
                    .collect();
                let ask = PermissionAsk {
                    title: text("reason").unwrap_or_else(|| String::from("Change files")),
                    kind: Some(String::from("edit")),
                    input: None,
                    paths,
                };
                let allowed = self.ask(wire, ask).await?;
                json!({ "decision": review(allowed) })
            }
            _ => return wire.refuse(id, method).await,
        };
        wire.respond(id, answer).await
    }

    fn answered(&mut self, answer: &Value) {
        let id = answer.get("id").and_then(Value::as_u64);
        if let Some(mut telling) = id.and_then(|id| self.tellings.remove(&id)) {
            telling.answer(match answer.get("result") {
                Some(_) => Ok(Told::Now),
                None => Err(Untold::Refused),
            });
        }
    }

    fn finished(&self) -> bool {
        self.ended.is_some()
    }
}

fn is_tool(kind: &str) -> bool {
    kind.ends_with("ToolCall") || TOOLS.contains(&kind)
}

impl Steer for Thread<'_> {
    fn working(&self) -> bool {
        self.tools.any()
    }

    async fn stuck<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let (Some(thread), Some(turn)) = (self.id.clone(), self.turn.clone()) else {
            return if self.id.is_some() {
                Ok(())
            } else {
                Err(Ended::Stuck)
            };
        };
        wire.request(
            "turn/interrupt",
            json!({ "threadId": thread, "turnId": turn }),
        )
        .await
        .map(drop)
    }

    fn takes_words(&self) -> bool {
        self.turn.is_some()
    }

    async fn tell<L, W>(&mut self, wire: &mut Wire<L, W>, mut telling: Telling) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        if self.ended.is_some() {
            telling.answer(Err(Untold::Ended));
            return Ok(());
        }
        let words = while_working(&telling.words);
        let id = wire
            .request(
                "turn/steer",
                json!({
                    "threadId": self.id,
                    "expectedTurnId": self.turn,
                    "input": [{ "type": "text", "text": words, "text_elements": [] }],
                }),
            )
            .await?;
        self.tellings.insert(id, telling);
        Ok(())
    }
}

async fn dynamic_tools(server: &Server) -> Value {
    let listed = server
        .answer(br#"{"jsonrpc":"2.0","id":0,"method":"tools/list"}"#)
        .await
        .unwrap_or_default();
    let tools = listed
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    tools
        .iter()
        .map(|tool| {
            json!({
                "name": tool.get("name").cloned().unwrap_or_default(),
                "description": tool.get("description").cloned().unwrap_or_default(),
                "inputSchema": tool.get("inputSchema").cloned().unwrap_or_else(|| json!({})),
            })
        })
        .collect()
}

fn tool_answer(reply: Option<Value>) -> Value {
    let reply = reply.unwrap_or_default();
    let (failed, text, pictures) = match reply.get("result") {
        Some(result) => {
            let content = result
                .get("content")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let text = content
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n");
            let failed = result.get("isError").and_then(Value::as_bool) == Some(true);
            (failed, text, content.iter().filter_map(picture).collect())
        }
        None => {
            let why = reply
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("The call did not finish.");
            (true, why.to_owned(), Vec::new())
        }
    };
    let mut items = vec![json!({ "type": "inputText", "text": text })];
    items.extend(pictures);
    json!({ "success": !failed, "contentItems": items })
}

fn picture(part: &Value) -> Option<Value> {
    let field = |key: &str| part.get(key).and_then(Value::as_str);
    (field("type")? == "image").then_some(())?;
    let url = format!("data:{};base64,{}", field("mimeType")?, field("data")?);
    Some(json!({ "type": "inputImage", "imageUrl": url }))
}

fn quoted(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./=:,+@%".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

fn review(allowed: Option<bool>) -> Value {
    match allowed {
        Some(true) => json!("approved"),
        Some(false) => json!({ "denied": { "rejection": "The owner declined." } }),
        None => json!("abort"),
    }
}

#[cfg(test)]
#[path = "codex.test.rs"]
mod tests;
