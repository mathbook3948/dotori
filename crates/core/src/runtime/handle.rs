use std::error::Error;
use std::fmt;
use std::panic;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::agent::AgentState;
use crate::agent::Event;
use crate::agent::Left;
use crate::agent::heard_once;
use crate::conversation::Entry;
use crate::conversation::MessageRef;
use crate::lock::locked;
use crate::record::RecordError;
use crate::runtime::AgentConfig;
use crate::runtime::ConfigError;
use crate::runtime::Ports;
use crate::runtime::caught::caught;
use crate::runtime::config::validate;
use crate::runtime::shell::Acks;
use crate::runtime::shell::Shell;
use crate::runtime::shell::Stops;
use crate::runtime::shell::Waiting;
use crate::sub_session::SubSessionReply;
use crate::sub_session::SubSessionSpec;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;

static NEXT_ACK: AtomicU64 = AtomicU64::new(0);

/// Sends the agent the event that `event` makes of an ack, and waits for its answer. `None` once
/// the agent is gone.
pub(crate) async fn ask<T>(
    tx: &mpsc::Sender<Event>,
    acks: &Acks,
    waiting: impl FnOnce(oneshot::Sender<T>) -> Waiting,
    event: impl FnOnce(u64) -> Event,
) -> Option<T> {
    let (answer, answered) = oneshot::channel();
    let ack = NEXT_ACK.fetch_add(1, Ordering::Relaxed);
    locked(acks).insert(ack, waiting(answer));
    if tx.send(event(ack)).await.is_err() {
        locked(acks).remove(&ack);
        return None;
    }
    answered.await.ok()
}

/// What the app holds while the assistant runs.
#[derive(Debug)]
pub struct Agent {
    tx: mpsc::Sender<Event>,
    runs: Runs,
    left: oneshot::Receiver<Vec<Left>>,
    late: mpsc::UnboundedReceiver<Left>,
    acks: Acks,
}

#[derive(Debug)]
struct Runs(JoinHandle<()>);

impl Runs {
    async fn end(mut self) {
        if let Err(error) = (&mut self.0).await
            && error.is_panic()
        {
            panic::resume_unwind(error.into_panic());
        }
    }
}

impl Drop for Runs {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// An agent that stopped while tool calls and deliveries it had started may still go on. Another
/// agent can run already. Dropping this ends them.
#[derive(Debug)]
#[must_use]
pub struct Stopped {
    /// The turns the model did not have its say in, all of them recorded, for the agent that runs
    /// next to go on with.
    pub left: Vec<Left>,
    late: mpsc::UnboundedReceiver<Left>,
    runs: Option<Runs>,
}

impl Stopped {
    /// Waits for the next call or delivery to end, and gives its turn with what came of it, which
    /// is recorded too. `None` once everything ended. A panic in the agent loop resumes here.
    pub async fn late(&mut self) -> Option<Left> {
        let late = self.late.recv().await;
        if late.is_none()
            && let Some(runs) = self.runs.take()
        {
            runs.end().await;
        }
        late
    }
}

impl Agent {
    /// Validates the wiring, resumes the conversation from the raw record, then starts the
    /// agent loop and every channel on the current tokio runtime.
    pub async fn spawn(config: AgentConfig, ports: Ports) -> Result<Self, SpawnError> {
        Self::spawn_continuing(config, ports, Vec::new(), None).await
    }

    /// Like `spawn`, with `running` the sub-sessions this process still runs from before, which
    /// resume leaves open for their results to arrive through `returns`. `pc` is this PC's key:
    /// resume closes as stopped only the open delegations that name it as the PC running them,
    /// or that name none and were recorded here.
    pub async fn spawn_continuing(
        config: AgentConfig,
        ports: Ports,
        running: Vec<SubSessionSpec>,
        pc: Option<String>,
    ) -> Result<Self, SpawnError> {
        let wiring = validate(&ports).map_err(SpawnError::Config)?;
        let records = caught(|| ports.records.load_marked())
            .await
            .unwrap_or_else(|detail| Err(RecordError { detail }))
            .map_err(SpawnError::Load)?;
        let past = config.past_until.map_or(0, |until| {
            records
                .iter()
                .rposition(|marked| marked.record.at < until)
                .map_or(0, |last| last + 1)
        });
        let (marked, settled) = heard_once(
            records
                .into_iter()
                .map(|marked| (marked.record.topic, marked.record.entry, marked.here))
                .collect(),
            past,
            config.seen_capacity,
        );
        let mut state = AgentState::resume(
            wiring,
            config.seen_capacity,
            marked,
            &settled,
            running,
            pc.as_deref(),
            ports.toolbox.as_ref(),
        );
        let owed = state.owed(ports.toolbox.as_ref());
        let (tx, rx) = mpsc::channel(config.queue_capacity.get());
        let acks = Acks::default();
        let shell = Shell::start(
            rx,
            tx.clone(),
            ports,
            config.tool_timeout,
            config.gather_for,
            Arc::clone(&acks),
        );
        for (topic, ts) in &mut state.topics {
            if ts.flushed < ts.conversation.len() {
                shell.record(topic, &ts.conversation[ts.flushed..]);
                ts.flushed = ts.conversation.len();
            }
        }
        let _ = tx.send(Event::Resumed { owed }).await;
        let (left_tx, left) = oneshot::channel();
        let (late_tx, late) = mpsc::unbounded_channel();
        let stops = Stops {
            left: left_tx,
            late: late_tx,
        };
        let runs = Runs(tokio::spawn(shell.run(state, stops)));
        Ok(Self {
            tx,
            runs,
            left,
            late,
            acks,
        })
    }

    /// Stops taking input, waits for running tools, aborts sub-sessions and channels,
    /// gives queued replies up to the tool timeout to go out, then returns.
    /// A panic in the agent loop resumes here.
    pub async fn shutdown(self) {
        let mut stopped = self.quit().await;
        while stopped.late().await.is_some() {}
    }

    /// Stops as dotori quits on this PC, without waiting for running tools, so an agent on
    /// another PC can go on at once. Sub-sessions are recorded as stopped.
    pub async fn quit(self) -> Stopped {
        self.stop(false).await
    }

    /// Stops like `quit`, for when the main session moves to another PC: sub-sessions still
    /// running are not recorded as stopped, since whoever runs them passes their results on.
    pub async fn hand_off(self) -> Stopped {
        self.stop(true).await
    }

    /// Where turns come in that an agent on another PC left unfinished.
    pub fn takeovers(&self) -> Takeovers {
        Takeovers(self.returns())
    }

    /// Where results of sub-sessions this agent did not start itself come in, such as one
    /// handed off by another PC.
    pub fn returns(&self) -> Returns {
        Returns {
            tx: self.tx.clone(),
            acks: Arc::clone(&self.acks),
        }
    }

    /// Where records the owner erased come in, so the running conversation drops them too.
    pub fn forgets(&self) -> Forgets {
        Forgets {
            tx: self.tx.clone(),
        }
    }

    /// Where the owner's ask to call the model again after it failed comes in.
    pub fn retries(&self) -> Retries {
        Retries {
            tx: self.tx.clone(),
        }
    }

    async fn stop(self, handing_off: bool) -> Stopped {
        let Self {
            tx,
            runs,
            left,
            late,
            ..
        } = self;
        let _ = tx.send(Event::Shutdown { handing_off }).await;
        let Ok(left) = left.await else {
            runs.end().await;
            return Stopped {
                left: Vec::new(),
                late,
                runs: None,
            };
        };
        Stopped {
            left,
            late,
            runs: Some(runs),
        }
    }
}

/// Takes results of work that runs outside the agent into a running agent, which records them and goes on.
#[derive(Clone, Debug)]
pub struct Returns {
    tx: mpsc::Sender<Event>,
    acks: Acks,
}

impl Returns {
    /// Gives the agent what came of `spec`, which it records unless `record` is false because
    /// the PC that ran it recorded it already.
    pub async fn deliver(
        &self,
        spec: SubSessionSpec,
        reply: SubSessionReply,
        record: bool,
    ) -> Delivered {
        self.hand_in(|ack| Event::SubSessionReturned {
            spec,
            reply,
            record,
            ack,
        })
        .await
    }

    /// Has the agent tell the owner that the PC which runs `spec`, which they call `pc`, has been
    /// out of reach for a while. A job with no result to come, or already told of, is left alone.
    pub async fn away(&self, spec: SubSessionSpec, pc: String) {
        let _ = self.tx.send(Event::SubSessionAway { spec, pc }).await;
    }

    /// Gives the agent what came of a tool call that the PC which ran the main session before
    /// finished and recorded only after the main session moved here.
    pub async fn deliver_late(
        &self,
        topic: Option<String>,
        call: ToolCallId,
        result: Result<ToolOutput, ToolError>,
    ) -> Delivered {
        self.hand_in(|ack| Event::ReturnedLate {
            topic,
            call,
            result,
            record: false,
            ack: Some(ack),
        })
        .await
    }

    /// The jobs handed to sub-sessions that have no result yet, in every topic, or `None` once
    /// the agent is gone.
    pub async fn open_jobs(&self) -> Option<Vec<SubSessionSpec>> {
        self.ask(Waiting::OpenJobs, |ask| Event::OpenJobs { ask })
            .await
    }

    async fn hand_in(&self, event: impl FnOnce(u64) -> Event) -> Delivered {
        match self.ask(Waiting::Taken, event).await {
            Some(true) => Delivered::Taken,
            Some(false) => Delivered::NotOpen,
            None => Delivered::Gone,
        }
    }

    async fn ask<T>(
        &self,
        waiting: impl FnOnce(oneshot::Sender<T>) -> Waiting,
        event: impl FnOnce(u64) -> Event,
    ) -> Option<T> {
        ask(&self.tx, &self.acks, waiting, event).await
    }
}

/// Takes turns that an agent on another PC left unfinished into a running agent, which goes on
/// with them.
#[derive(Clone, Debug)]
pub struct Takeovers(Returns);

impl Takeovers {
    pub async fn take(&self, left: Left) -> Delivered {
        self.0.hand_in(|ack| Event::TakenOver { left, ack }).await
    }
}

/// Takes erased records into a running agent, which drops them from its conversation.
#[derive(Clone, Debug)]
pub struct Forgets {
    tx: mpsc::Sender<Event>,
}

impl Forgets {
    pub async fn forget(&self, entries: Vec<Entry>) {
        let _ = self.tx.send(Event::Forgotten { entries }).await;
    }

    /// Drops the summaries made after `messages`, which had something attached that is erased.
    pub async fn attachment_erased(&self, messages: Vec<MessageRef>) {
        let _ = self.tx.send(Event::AttachmentErased { messages }).await;
    }
}

/// Takes the owner's ask to call the model again into a running agent. It does nothing unless
/// the model's failure is the last thing in that topic's conversation.
#[derive(Clone, Debug)]
pub struct Retries {
    tx: mpsc::Sender<Event>,
}

impl Retries {
    pub async fn retry(&self, topic: Option<String>) {
        let _ = self.tx.send(Event::Retry { topic }).await;
    }
}

/// What came of handing a result to an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivered {
    /// The agent recorded it, or showed it when it was recorded already, and goes on.
    Taken,
    /// Nothing waits for that result, so it was not taken.
    NotOpen,
    /// The agent is gone or stopping, so another may take it later.
    Gone,
}

#[derive(Clone, Debug)]
pub enum SpawnError {
    Config(ConfigError),
    Load(RecordError),
}

impl fmt::Display for SpawnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(f, "{error}"),
            Self::Load(error) => write!(f, "{error}"),
        }
    }
}

impl Error for SpawnError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::Load(error) => Some(error),
        }
    }
}

#[cfg(test)]
#[path = "handle.test.rs"]
mod tests;
