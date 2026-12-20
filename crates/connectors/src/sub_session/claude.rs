//! A sub-session over Claude Code's stream-json control protocol: dotori writes the brief as one
//! user message to `claude --print`, answers the permission requests it sends back on the same
//! channel, and takes the answer from its result.

use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

use super::PermissionAsk;
use super::cli::tail;
use super::rpc::Ended;
use super::rpc::Job;
use super::rpc::Stop;
use super::rpc::Wire;
use super::rpc::capped;

const STOP_ID: &str = "dotori-stop";

/// Runs `job` with the agent that reads `writer` and writes `reader`, and gives its result.
pub(crate) async fn run<R, W>(reader: R, writer: W, job: &Job<'_>) -> Result<String, Ended>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut wire = Wire::new(job.agent, reader, writer, false, job.limit);
    let mut turn = Turn;
    let brief = format!("# {}\n\n{}", job.spec.title, job.spec.brief);
    wire.send(json!({
        "type": "user",
        "message": { "role": "user", "content": brief },
    }))
    .await?;
    let agent = job.agent;
    loop {
        let message = wire.receive(&mut turn).await?;
        match message.get("type").and_then(Value::as_str) {
            Some("control_request") => answer(&mut wire, &mut turn, job, &message).await?,
            Some("result") => return result(agent, &message, wire.stopping()),
            _ => {}
        }
    }
}

struct Turn;

impl Stop for Turn {
    async fn late<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<(), Ended>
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
}

async fn answer<L, W>(
    wire: &mut Wire<L, W>,
    turn: &mut Turn,
    job: &Job<'_>,
    message: &Value,
) -> Result<(), Ended>
where
    L: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let id = message.get("request_id").cloned().unwrap_or_default();
    let request = message.get("request").unwrap_or(&Value::Null);
    let kind = request.get("subtype").and_then(Value::as_str).unwrap_or("");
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
    let ask = PermissionAsk {
        title: text("description")
            .or_else(|| text("display_name"))
            .unwrap_or_else(|| tool.clone()),
        kind: Some(tool),
        input: Some(input.clone()),
        paths: text("blocked_path").into_iter().collect(),
    };
    let decision = match wire
        .within(turn, job.approver.approve(job.spec, ask))
        .await?
    {
        Some(true) => json!({ "behavior": "allow", "updatedInput": input }),
        Some(false) => json!({ "behavior": "deny", "message": "The owner declined." }),
        None => {
            json!({ "behavior": "deny", "message": "The sub-session ran out of time.", "interrupt": true })
        }
    };
    wire.send(json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": id, "response": decision },
    }))
    .await
}

fn result(agent: &str, message: &Value, stopping: bool) -> Result<String, Ended> {
    let text = message
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if message.get("is_error").and_then(Value::as_bool) == Some(true) || text.is_empty() {
        if stopping {
            return Err(Ended::Late);
        }
        if text.is_empty() {
            let kind = message.get("subtype").and_then(Value::as_str);
            return Err(Ended::Failed(match kind {
                Some("success") | None => format!("{agent} gave no final answer"),
                Some(kind) => format!("{agent} failed: {kind}"),
            }));
        }
        return Err(Ended::Failed(format!("{agent} failed: {}", tail(text))));
    }
    Ok(capped(text))
}

#[cfg(test)]
#[path = "claude.test.rs"]
mod tests;
