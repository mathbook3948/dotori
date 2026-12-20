//! A sub-session over Codex's app-server protocol: dotori is the client of `codex app-server`,
//! which answers on its standard input and output, one JSON-RPC message a line.

use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

use super::PermissionAsk;
use super::cli::TOKEN_VARIABLE;
use super::rpc::Ended;
use super::rpc::Job;
use super::rpc::Listener;
use super::rpc::Stop;
use super::rpc::Wire;
use super::rpc::capped;

const TOOLS: [&str; 6] = [
    "commandExecution",
    "fileChange",
    "webSearch",
    "imageGeneration",
    "imageView",
    "functionCallOutput",
];

/// Runs `job` with the app-server that reads `writer` and writes `reader`, and gives its final
/// answer.
pub(crate) async fn run<R, W>(reader: R, writer: W, job: &Job<'_>) -> Result<String, Ended>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut wire = Wire::new(job.agent, reader, writer, false, job.limit);
    let mut thread = Thread {
        job,
        id: None,
        turn: None,
        last: None,
        answer: None,
        ended: None,
    };
    thread.work(&mut wire).await
}

struct Thread<'a> {
    job: &'a Job<'a>,
    id: Option<String>,
    turn: Option<String>,
    last: Option<String>,
    answer: Option<String>,
    ended: Option<Value>,
}

impl Thread<'_> {
    async fn work<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<String, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let job = self.job;
        let agent = job.agent;
        wire.call(
            self,
            "initialize",
            json!({
                "clientInfo": {
                    "name": "dotori",
                    "title": "dotori",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": { "experimentalApi": false, "requestAttestation": false },
            }),
        )
        .await?
        .map_err(|refused| format!("{agent} did not start: {}", refused.message))?;
        wire.notify("initialized", Value::Null).await?;
        let mut start = json!({
            "cwd": job.folder,
            "approvalPolicy": "on-request",
            "approvalsReviewer": "user",
            "sandbox": "workspace-write",
            "developerInstructions": job.system,
        });
        if let Some(model) = job.model {
            start["model"] = json!(model);
        }
        if let Some(address) = job.mcp {
            start["config"] = json!({
                "mcp_servers": {
                    "dotori": { "url": address.url, "bearer_token_env_var": TOKEN_VARIABLE },
                },
            });
        }
        let started = wire
            .call(self, "thread/start", start)
            .await?
            .map_err(|refused| format!("{agent} could not open a session: {}", refused.message))?;
        let id = started
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{agent} opened a session without an id"))?
            .to_owned();
        self.id = Some(id.clone());
        let brief = format!("# {}\n\n{}", job.spec.title, job.spec.brief);
        let turned = wire
            .call(
                self,
                "turn/start",
                json!({
                    "threadId": id,
                    "input": [{ "type": "text", "text": brief, "text_elements": [] }],
                }),
            )
            .await?
            .map_err(|refused| format!("{agent} failed: {}", refused.message))?;
        self.turn = turned
            .pointer("/turn/id")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if wire.stopping() {
            self.late(wire).await?;
        }
        wire.serve(self).await?;
        let turn = self.ended.take().unwrap_or_default();
        match turn.get("status").and_then(Value::as_str) {
            Some("completed") => self
                .answer
                .take()
                .or_else(|| self.last.take())
                .filter(|text| !text.trim().is_empty())
                .map(|text| text.trim().to_owned())
                .ok_or_else(|| Ended::Failed(format!("{agent} gave no final answer"))),
            Some("interrupted") if wire.stopping() => Err(Ended::Late),
            Some("failed") => {
                let why = turn
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("no reason given");
                Err(Ended::Failed(format!("{agent} failed: {why}")))
            }
            Some(status) => Err(Ended::Failed(format!("{agent} stopped: {status}"))),
            None => Err(Ended::Failed(format!("{agent} stopped without a reason"))),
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
        } else if kind.ends_with("ToolCall") || TOOLS.contains(&kind) {
            self.last = None;
        }
    }

    async fn ask<L, W>(
        &mut self,
        wire: &mut Wire<L, W>,
        ask: PermissionAsk,
    ) -> Result<Option<bool>, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let job = self.job;
        wire.within(self, job.approver.approve(job.spec, ask)).await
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
                "turn/completed" if ours => self.ended = Some(params["turn"].clone()),
                _ => {}
            }
            return Ok(());
        };
        let text = |name: &str| params.get(name).and_then(Value::as_str).map(str::to_owned);
        let answer = match method {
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

    fn finished(&self) -> bool {
        self.ended.is_some()
    }
}

impl Stop for Thread<'_> {
    async fn late<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let (Some(thread), Some(turn)) = (self.id.clone(), self.turn.clone()) else {
            return if self.id.is_some() {
                Ok(())
            } else {
                Err(Ended::Late)
            };
        };
        wire.request(
            "turn/interrupt",
            json!({ "threadId": thread, "turnId": turn }),
        )
        .await
        .map(drop)
    }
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
