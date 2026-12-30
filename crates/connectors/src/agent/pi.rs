//! Pi's RPC mode: dotori writes the prompt as one command to `pi --mode rpc`, and takes the answer
//! from the last message Pi ends before it settles.

use std::collections::HashMap;

use dotori_core::sub_session::Telling;
use dotori_core::sub_session::Told;
use dotori_core::sub_session::Untold;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

use super::Opening;
use super::Piece;
use super::launch::tail;
use super::while_working;
use super::wire::Ended;
use super::wire::Steer;
use super::wire::Tools;
use super::wire::Wire;
use super::wire::capped;

const PROMPT_ID: &str = "dotori-prompt";
const DIALOGS: [&str; 4] = ["select", "confirm", "input", "editor"];

/// A session with `pi --mode rpc`, which takes its instructions and tools on the command line and
/// keeps nothing to resume.
pub(crate) struct Session;

impl Session {
    pub(crate) fn open(opening: &Opening<'_>) -> Result<Self, Ended> {
        if opening.resume.is_some() {
            return Err(Ended::Failed(format!(
                "{} cannot resume a previous session",
                opening.agent.program()
            )));
        }
        Ok(Self)
    }

    /// Writes `prompt` as one command and gives the last message's words once Pi settles.
    pub(crate) async fn prompt<L, W>(
        &mut self,
        wire: &mut Wire<L, W>,
        prompt: &[Piece],
    ) -> Result<String, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let mut turn = Turn::default();
        let texts: Vec<&str> = prompt
            .iter()
            .filter_map(|piece| match piece {
                Piece::Text(text) => Some(text.as_str()),
                Piece::Image { .. } => None,
            })
            .collect();
        let images: Vec<Value> = prompt
            .iter()
            .filter_map(|piece| match piece {
                Piece::Text(_) => None,
                Piece::Image { media_type, data } => {
                    Some(json!({ "type": "image", "mimeType": media_type, "data": data }))
                }
            })
            .collect();
        wire.send(json!({
            "id": PROMPT_ID,
            "type": "prompt",
            "message": texts.join("\n\n"),
            "images": images,
        }))
        .await?;
        let agent = wire.agent.clone();
        let mut last = Ok(String::new());
        loop {
            let message = wire.receive(&mut turn).await?;
            let text = |name: &str| message.get(name).and_then(Value::as_str);
            match text("type") {
                Some("response") if text("id") == Some(PROMPT_ID) => {
                    if message.get("success") == Some(&Value::Bool(false)) {
                        let why = text("error").unwrap_or("no reason given");
                        return Err(Ended::Failed(format!("{agent} failed: {}", tail(why))));
                    }
                    if message.pointer("/data/disposition") == Some(&json!("handled")) {
                        return Ok(String::new());
                    }
                    turn.started = true;
                }
                Some("response") => turn.answered(&message),
                Some("tool_execution_start") => turn.tools.started(message.get("toolCallId")),
                Some("tool_execution_end") => turn.tools.ended(message.get("toolCallId")),
                Some("message_end") => {
                    if let Some(said) = said(&message["message"]) {
                        last = said;
                    }
                }
                Some("extension_ui_request")
                    if text("method").is_some_and(|method| DIALOGS.contains(&method)) =>
                {
                    wire.send(json!({
                        "type": "extension_ui_response",
                        "id": message["id"],
                        "cancelled": true,
                    }))
                    .await?;
                }
                Some("agent_settled") if wire.stopping() => return Err(Ended::Stuck),
                Some("agent_settled") => {
                    return last.map_err(|why| {
                        Ended::Failed(format!("{agent} failed: {}", tail(why.trim())))
                    });
                }
                _ => {}
            }
        }
    }
}

fn said(message: &Value) -> Option<Result<String, String>> {
    let text = |name: &str| message.get(name).and_then(Value::as_str);
    if text("role") != Some("assistant") {
        return None;
    }
    if let Some(reason @ ("error" | "aborted")) = text("stopReason") {
        return Some(Err(text("errorMessage").unwrap_or(reason).to_owned()));
    }
    let words: Vec<&str> = message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect();
    Some(Ok(capped(words.join("\n").trim())))
}

#[derive(Default)]
struct Turn {
    tools: Tools,
    started: bool,
    told: usize,
    tellings: HashMap<String, Telling>,
}

impl Turn {
    fn answered(&mut self, message: &Value) {
        let id = message.get("id").and_then(Value::as_str).unwrap_or("");
        if let Some(mut telling) = self.tellings.remove(id) {
            let took = message.get("success") == Some(&Value::Bool(true));
            telling.answer(if took {
                Ok(Told::Now)
            } else {
                Err(Untold::Refused)
            });
        }
    }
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
        wire.send(json!({ "type": "abort" })).await
    }

    fn takes_words(&self) -> bool {
        self.started
    }

    async fn tell<L, W>(&mut self, wire: &mut Wire<L, W>, telling: Telling) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        self.told += 1;
        let id = format!("dotori-tell-{}", self.told);
        let words = while_working(&telling.words);
        self.tellings.insert(id.clone(), telling);
        wire.send(json!({ "id": id, "type": "steer", "message": words }))
            .await
    }
}

#[cfg(test)]
#[path = "pi.test.rs"]
mod tests;
