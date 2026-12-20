//! A JSON-RPC conversation with a coding agent over its standard input and output, one message a
//! line, that winds down at a deadline.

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
use super::cli::McpAddress;

const WIND_DOWN: Duration = Duration::from_secs(5);
const LINE_LIMIT: usize = 8 << 20;
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
pub(crate) const ANSWER_LIMIT: usize = 1 << 20;
pub(crate) const CUT: &str = "\n\n[The rest of this answer was cut at 1 MiB.]";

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

impl Job<'_> {
    /// The outcome of a conversation that gave `answer`.
    pub(crate) fn outcome(&self, answer: Result<String, Ended>) -> SubSessionOutcome {
        match answer {
            Ok(text) => SubSessionOutcome::Finished(text),
            Err(Ended::Failed(why)) => SubSessionOutcome::Failed(why),
            Err(Ended::Late) => SubSessionOutcome::Failed(format!(
                "the sub-session did not finish in {:?}",
                self.limit
            )),
        }
    }
}

/// Why a conversation ended early.
pub(crate) enum Ended {
    Failed(String),
    Late,
}

impl From<String> for Ended {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// An error the agent answered a request with.
pub(crate) struct Refused {
    pub(crate) code: i64,
    pub(crate) message: String,
}

/// What asks the agent to stop once the deadline passed.
pub(crate) trait Stop {
    /// Asks the agent to stop. The agent then has a little while to wind down before the
    /// conversation ends as late.
    async fn late<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin;
}

/// What hears the agent's own requests and notifications while dotori waits for an answer.
pub(crate) trait Listener: Stop {
    /// Takes one request or notification from the agent.
    async fn heard<L, W>(&mut self, wire: &mut Wire<L, W>, message: Value) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin;

    /// Whether the work is over, for a conversation that waits on notifications.
    fn finished(&self) -> bool {
        false
    }
}

/// One conversation with an agent.
pub(crate) struct Wire<L, W> {
    pub(crate) agent: String,
    reader: L,
    line: Vec<u8>,
    writer: W,
    tagged: bool,
    next: u64,
    deadline: Instant,
    stopping: bool,
}

impl<L, W> Wire<L, W>
where
    L: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    /// A conversation with `agent` that reads `reader` and writes `writer` until `limit` passes.
    /// A `tagged` one names its version in every message, as JSON-RPC 2.0 asks.
    pub(crate) fn new(agent: &str, reader: L, writer: W, tagged: bool, limit: Duration) -> Self {
        Self {
            agent: agent.to_owned(),
            reader,
            line: Vec::new(),
            writer,
            tagged,
            next: 0,
            deadline: Instant::now() + limit,
            stopping: false,
        }
    }

    /// Whether the deadline passed and the agent was asked to stop.
    pub(crate) fn stopping(&self) -> bool {
        self.stopping
    }

    /// Sends a request and waits for its answer, handing everything else the agent says to
    /// `listener`.
    pub(crate) async fn call(
        &mut self,
        listener: &mut impl Listener,
        method: &str,
        params: Value,
    ) -> Result<Result<Value, Refused>, Ended> {
        let id = self.request(method, params).await?;
        loop {
            let message = self.receive(listener).await?;
            if message.get("method").is_some() {
                listener.heard(self, message).await?;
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

    /// Hands everything the agent says to `listener` until it is finished.
    pub(crate) async fn serve(&mut self, listener: &mut impl Listener) -> Result<(), Ended> {
        while !listener.finished() {
            let message = self.receive(listener).await?;
            if message.get("method").is_some() {
                listener.heard(self, message).await?;
            }
        }
        Ok(())
    }

    /// Waits for `asked`, or for the deadline, when it asks the agent to stop and gives `None`.
    pub(crate) async fn within<T>(
        &mut self,
        listener: &mut impl Stop,
        asked: impl Future<Output = T>,
    ) -> Result<Option<T>, Ended> {
        if self.stopping {
            return Ok(None);
        }
        tokio::select! {
            answer = asked => Ok(Some(answer)),
            () = time::sleep_until(self.deadline) => {
                self.give_notice(listener).await?;
                Ok(None)
            }
        }
    }

    /// Sends a request without waiting for its answer, and gives its id.
    pub(crate) async fn request(&mut self, method: &str, params: Value) -> Result<u64, Ended> {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "id": id, "method": method, "params": params }))
            .await?;
        Ok(id)
    }

    /// Sends a notification, with no parameters when `params` is null.
    pub(crate) async fn notify(&mut self, method: &str, params: Value) -> Result<(), Ended> {
        let mut message = json!({ "method": method });
        if !params.is_null() {
            message["params"] = params;
        }
        self.send(message).await
    }

    /// Answers the agent's request `id`.
    pub(crate) async fn respond(&mut self, id: Value, result: Value) -> Result<(), Ended> {
        self.send(json!({ "id": id, "result": result })).await
    }

    /// Refuses the agent's request `id` as one dotori does not offer.
    pub(crate) async fn refuse(&mut self, id: Value, method: &str) -> Result<(), Ended> {
        self.send(json!({
            "id": id,
            "error": {
                "code": METHOD_NOT_FOUND,
                "message": format!("dotori does not offer {method}"),
            },
        }))
        .await
    }

    /// The next message from the agent, asking it to stop through `listener` once the deadline
    /// passed.
    pub(crate) async fn receive(&mut self, listener: &mut impl Stop) -> Result<Value, Ended> {
        loop {
            let room = (LINE_LIMIT + 1).saturating_sub(self.line.len()) as u64;
            let read = tokio::select! {
                read = read_capped(&mut self.reader, &mut self.line, room) => read,
                () = time::sleep_until(self.deadline) => {
                    self.give_notice(listener).await?;
                    continue;
                }
            };
            let agent = &self.agent;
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

    async fn give_notice(&mut self, listener: &mut impl Stop) -> Result<(), Ended> {
        if self.stopping {
            return Err(Ended::Late);
        }
        self.stopping = true;
        self.deadline = Instant::now() + WIND_DOWN;
        listener.late(self).await
    }

    /// Sends one message as it is.
    pub(crate) async fn send(&mut self, mut message: Value) -> Result<(), Ended> {
        if self.tagged {
            message["jsonrpc"] = json!("2.0");
        }
        let mut line = message.to_string();
        line.push('\n');
        let agent = &self.agent;
        let stopped = |error: std::io::Error| format!("{agent} stopped listening: {error}");
        self.writer
            .write_all(line.as_bytes())
            .await
            .map_err(stopped)?;
        self.writer.flush().await.map_err(stopped)?;
        Ok(())
    }
}

/// `text`, cut at the most dotori keeps of one answer.
pub(crate) fn capped(text: &str) -> String {
    if text.len() <= ANSWER_LIMIT {
        return text.to_owned();
    }
    let mut end = ANSWER_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{CUT}", &text[..end])
}

async fn read_capped<L>(reader: &mut L, line: &mut Vec<u8>, room: u64) -> std::io::Result<usize>
where
    L: AsyncBufRead + Unpin,
{
    reader.take(room).read_until(b'\n', line).await
}
