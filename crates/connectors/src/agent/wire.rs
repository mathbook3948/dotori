//! A JSON-RPC conversation with a coding agent over its standard input and output, one message a
//! line, that ends an agent gone silent when it was told how long a silence to take.

use std::collections::HashSet;
use std::collections::VecDeque;
use std::time::Duration;

use dotori_core::sub_session::JobInbox;
use dotori_core::sub_session::Telling;
use dotori_core::sub_session::Told;
use dotori_core::sub_session::Untold;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::time;
use tokio::time::Instant;

use super::Protocol;

const LOOK_EVERY: Duration = Duration::from_secs(60);
const WIND_DOWN: Duration = Duration::from_secs(5);
const PI_ANSWER: &[u8] = br#"{"type":"message_end","message":{"role":"assistant""#;
const LINE_LIMIT: usize = 8 << 20;
const HELD_LIMIT: usize = LINE_LIMIT;
pub(crate) const METHOD_NOT_FOUND: i64 = -32601;
pub(crate) const ANSWER_LIMIT: usize = 1 << 20;
pub(crate) const CUT: &str = "\n\n[The rest of this answer was cut at 1 MiB.]";

/// Why a conversation ended early.
pub(crate) enum Ended {
    Failed(String),
    /// The agent does not have the model it was told to use.
    NoModel(String),
    /// The agent told that its plan had no usage left, and when it has some again, in
    /// milliseconds since the Unix epoch, if it told that.
    Limited {
        why: String,
        resets: Option<i64>,
    },
    /// The agent said nothing for longer than it may, with no tool of its own at work.
    Stuck,
}

impl From<String> for Ended {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

/// A time the agent gave in seconds since the Unix epoch, in milliseconds.
pub(crate) fn unix_ms(seconds: &Value) -> Option<i64> {
    seconds.as_i64()?.checked_mul(1000)
}

/// An error the agent answered a request with.
pub(crate) struct Refused {
    pub(crate) code: i64,
    pub(crate) message: String,
}

/// The tool calls the agent started and has not ended, by the ids it gave them.
#[derive(Debug, Default)]
pub(crate) struct Tools(HashSet<String>);

impl Tools {
    pub(crate) fn started(&mut self, id: Option<&Value>) {
        if let Some(id) = id.and_then(Value::as_str) {
            self.0.insert(id.to_owned());
        }
    }

    pub(crate) fn ended(&mut self, id: Option<&Value>) {
        if let Some(id) = id.and_then(Value::as_str) {
            self.0.remove(id);
        }
    }

    pub(crate) fn any(&self) -> bool {
        !self.0.is_empty()
    }
}

/// What tells an agent at work from a stuck one, asks a stuck one to stop, and hands an agent at
/// work more words.
pub(crate) trait Steer {
    /// Whether a tool of the agent runs. A build or a test may say nothing for hours, and the
    /// agent itself ends one that takes too long, so its silence then does not count.
    fn working(&self) -> bool;

    /// Asks the agent to stop. The agent then has a little while to wind down before the
    /// conversation ends as stuck.
    async fn stuck<L, W>(&mut self, wire: &mut Wire<L, W>) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin;

    /// Whether the agent is far enough into its turn to take more words.
    fn takes_words(&self) -> bool {
        true
    }

    /// Hands the agent words said to it while it works, and answers `telling` once it took them.
    async fn tell<L, W>(
        &mut self,
        _wire: &mut Wire<L, W>,
        mut telling: Telling,
    ) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        telling.answer(Err(Untold::Cannot));
        Ok(())
    }
}

/// What hears the agent's own requests and notifications while dotori waits for an answer.
pub(crate) trait Listener: Steer {
    /// Takes one request or notification from the agent.
    async fn heard<L, W>(&mut self, wire: &mut Wire<L, W>, message: Value) -> Result<(), Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin;

    /// Takes the agent's answer to a request nobody waits for in place.
    fn answered(&mut self, _answer: &Value) {}

    /// Whether the work is over, for a conversation that waits on notifications.
    fn finished(&self) -> bool {
        false
    }
}

/// One conversation with an agent.
pub(crate) struct Wire<L, W> {
    pub(crate) agent: String,
    incoming: Incoming<L>,
    held: VecDeque<Value>,
    writer: W,
    inbox: Option<JobInbox>,
    untold: VecDeque<Telling>,
    protocol: Protocol,
    next: u64,
    silence: Option<Duration>,
    stopping: Option<Instant>,
}

impl<L, W> Wire<L, W>
where
    L: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    /// A conversation with `agent` that reads `reader` and writes `writer` for as long as it
    /// lasts. With a `silence`, an agent that says nothing for that long while no tool of its own
    /// runs is stuck, and is asked to stop. The silence is counted in short looks, so the hours a
    /// PC slept through count as one.
    pub(crate) fn new(
        agent: &str,
        reader: L,
        writer: W,
        protocol: Protocol,
        silence: Option<Duration>,
    ) -> Self {
        Self {
            agent: agent.to_owned(),
            incoming: Incoming {
                agent: agent.to_owned(),
                reader,
                line: Vec::new(),
                protocol,
            },
            held: VecDeque::new(),
            writer,
            inbox: None,
            untold: VecDeque::new(),
            protocol,
            next: 0,
            silence,
            stopping: None,
        }
    }

    /// Takes words for the agent from `inbox` from now on, and keeps its session id there.
    pub(crate) fn reached_through(&mut self, inbox: JobInbox) {
        self.inbox = Some(inbox);
    }

    /// Keeps `id` as the session a run cut short can be continued with.
    pub(crate) fn keep_session(&self, id: &str) {
        if let Some(inbox) = &self.inbox {
            inbox.keep_session(id);
        }
    }

    /// Whether the agent was stuck and asked to stop.
    pub(crate) fn stopping(&self) -> bool {
        self.stopping.is_some()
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
                listener.answered(&message);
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
            } else {
                listener.answered(&message);
            }
        }
        Ok(())
    }

    /// Waits for `answer`, which the agent waits for too, for as long as it takes. Gives `None`
    /// when the agent was already asked to stop, and fails once the agent ended. What the agent
    /// says meanwhile is held for [`Wire::receive`], up to a limit past which it is left unread.
    /// Words said to the agent meanwhile wait there too, so they never take the place of the
    /// answer.
    pub(crate) async fn owing<T>(
        &mut self,
        answer: impl Future<Output = T>,
    ) -> Result<Option<T>, Ended> {
        if self.stopping() {
            return Ok(None);
        }
        let mut answer = std::pin::pin!(answer);
        let mut held = 0;
        loop {
            tokio::select! {
                biased;
                answer = &mut answer => return Ok(Some(answer)),
                message = self.incoming.read(), if held < HELD_LIMIT => {
                    let (message, size) = message?.ok_or_else(|| gone(&self.agent, false))?;
                    held += size;
                    self.held.push_back(message);
                }
                mut telling = said(&mut self.inbox) => {
                    if self.protocol.takes_words() {
                        telling.answer(Ok(Told::AfterAnswer));
                        self.untold.push_back(telling);
                    } else {
                        telling.answer(Err(Untold::Cannot));
                    }
                }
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

    async fn tell_waiting(&mut self, listener: &mut impl Steer) -> Result<(), Ended> {
        while listener.takes_words()
            && let Some(mut telling) = self.untold.pop_front()
        {
            if self.stopping() {
                telling.answer(Err(Untold::Ended));
            } else if !telling.given_up() {
                listener.tell(self, telling).await?;
            }
        }
        Ok(())
    }

    /// The next message from the agent, asking it to stop through `listener` once it is stuck.
    /// What is said to the agent meanwhile goes to it through `listener` in the order it was said.
    pub(crate) async fn receive(&mut self, listener: &mut impl Steer) -> Result<Value, Ended> {
        self.tell_waiting(listener).await?;
        if let Some(message) = self.held.pop_front() {
            return Ok(message);
        }
        let mut silent = Duration::ZERO;
        loop {
            let allowed = self
                .silence
                .filter(|_| !self.stopping() && !listener.working());
            let look = allowed.map(|allowed| LOOK_EVERY.min(allowed.saturating_sub(silent)));
            let stopping = self.stopping;
            tokio::select! {
                message = self.incoming.read() => {
                    let (message, _) = message?.ok_or_else(|| gone(&self.agent, stopping.is_some()))?;
                    return Ok(message);
                }
                telling = said(&mut self.inbox) => {
                    self.untold.push_back(telling);
                    self.tell_waiting(listener).await?;
                }
                () = passed(stopping) => return Err(Ended::Stuck),
                () = elapsed(look) => {
                    silent += look.unwrap_or_default();
                    if allowed.is_some_and(|allowed| silent >= allowed) {
                        self.stopping = Some(Instant::now() + WIND_DOWN);
                        listener.stuck(self).await?;
                    }
                }
            }
        }
    }

    /// Sends one message as it is.
    pub(crate) async fn send(&mut self, mut message: Value) -> Result<(), Ended> {
        if self.protocol == Protocol::Acp {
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

struct Incoming<L> {
    agent: String,
    reader: L,
    line: Vec<u8>,
    protocol: Protocol,
}

impl<L> Incoming<L>
where
    L: AsyncBufRead + Unpin,
{
    async fn read(&mut self) -> Result<Option<(Value, usize)>, Ended> {
        loop {
            let room = (LINE_LIMIT + 1).saturating_sub(self.line.len()) as u64;
            let read = read_capped(&mut self.reader, &mut self.line, room).await;
            let agent = &self.agent;
            let read = read.map_err(|error| format!("{agent} could not be read: {error}"))?;
            if self.line.last() != Some(&b'\n') {
                if read == 0 {
                    return Ok(None);
                }
                if self.line.len() > LINE_LIMIT {
                    if self.protocol != Protocol::Pi || self.line.starts_with(PI_ANSWER) {
                        return Err(Ended::Failed(format!(
                            "{agent} sent a message over {LINE_LIMIT} bytes"
                        )));
                    }
                    self.line.clear();
                }
                continue;
            }
            let line = std::mem::take(&mut self.line);
            if let Ok(message @ Value::Object(_)) = serde_json::from_slice::<Value>(&line) {
                return Ok(Some((message, line.len())));
            }
        }
    }
}

fn gone(agent: &str, stopping: bool) -> Ended {
    if stopping {
        return Ended::Stuck;
    }
    Ended::Failed(format!("{agent} ended before it answered"))
}

async fn said(inbox: &mut Option<JobInbox>) -> Telling {
    let told = match inbox {
        Some(inbox) => inbox.next().await,
        None => None,
    };
    match told {
        Some(telling) => telling,
        None => std::future::pending().await,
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

async fn passed(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

async fn elapsed(look: Option<Duration>) {
    match look {
        Some(look) => time::sleep(look).await,
        None => std::future::pending().await,
    }
}

async fn read_capped<L>(reader: &mut L, line: &mut Vec<u8>, room: u64) -> std::io::Result<usize>
where
    L: AsyncBufRead + Unpin,
{
    reader.take(room).read_until(b'\n', line).await
}

#[cfg(test)]
#[path = "wire.test.rs"]
mod tests;
