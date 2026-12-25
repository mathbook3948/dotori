use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::num::NonZeroUsize;

use crate::agent::ids::CallId;
use crate::agent::ids::GatherId;
use crate::agent::ids::Ids;
use crate::agent::ids::SubSessionId;
use crate::agent::ids::SummaryId;
use crate::agent::ids::ToolRunId;
use crate::agent::threads::Threads;
use crate::carried::Reason;
use crate::carried::Room;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::MessageRef;
use crate::id::ChannelId;
use crate::id::ExternalMessageId;
use crate::llm::ModelError;
use crate::llm::ModelReply;
use crate::runtime::Wiring;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;
use crate::sub_session::open_here;
use crate::tool::ToolCallId;
use crate::tool::ToolError;

/// Everything the agent knows. Owned by the single consumer of the queue, so it needs no lock.
pub(crate) struct AgentState {
    pub(crate) conversation: Vec<Entry>,
    pub(crate) phase: Phase,
    pub(crate) summarizing: Summarizing,
    /// The room of the model that answers next, set before each event.
    pub(crate) room: Room,
    pub(crate) wiring: Wiring,
    pub(crate) threads: Threads,
    pub(crate) sub_sessions: HashMap<SubSessionId, SubSessionSpec>,
    pub(crate) seen: Seen,
    pub(crate) ids: Ids,
    pub(crate) handing_off: bool,
    pub(crate) unrecorded: usize,
}

impl AgentState {
    /// Resumes a conversation loaded from the raw record. Threads are interned again in
    /// arrival order, so every recorded `ThreadRef` points at the same place, and recent
    /// message ids are seen again. Work this PC ran that was running when it stopped never
    /// returns, so it gets a result that says so, appended after the loaded entries. Each entry
    /// comes with whether this PC made it; tools another PC started are left to that PC, and so
    /// are sub-sessions another PC runs, as `open_here` tells. Sub-sessions in `running` still
    /// run here and are not closed.
    pub(crate) fn resume(
        wiring: Wiring,
        seen_capacity: NonZeroUsize,
        marked: Vec<(Entry, bool)>,
        running: Vec<SubSessionSpec>,
        pc: Option<&str>,
    ) -> Self {
        let mut state = Self::new(wiring, seen_capacity);
        let mut tools = Vec::new();
        let mut delegated = open_here(&marked, pc);
        for (entry, mine) in &marked {
            match entry {
                Entry::Heard { message, .. } => {
                    state.threads.intern(message.address.clone());
                    state.seen.first_time(MessageKey {
                        channel: message.address.channel.clone(),
                        message: message.id.clone(),
                    });
                }
                Entry::Acted { actions, .. } if *mine => {
                    for action in actions {
                        if let Action::UseTool(call) = action {
                            tools.push(call.id.clone());
                        }
                    }
                }
                Entry::ToolReturned { call, .. } if *mine => {
                    tools.retain(|running| running != call);
                }
                _ => {}
            }
        }
        for spec in running {
            if let Some(index) = delegated.iter().position(|open| *open == spec) {
                delegated.remove(index);
            }
        }
        state.conversation = marked.into_iter().map(|(entry, _)| entry).collect();
        let stopped = String::from("stopped by a restart");
        for call in tools {
            state.conversation.push(Entry::ToolReturned {
                call,
                result: Err(ToolError {
                    detail: stopped.clone(),
                }),
            });
        }
        for spec in delegated {
            state.conversation.push(Entry::SubSessionReturned {
                spec,
                outcome: SubSessionOutcome::Failed(stopped.clone()),
                session: None,
            });
        }
        state
    }

    pub(crate) fn new(wiring: Wiring, seen_capacity: NonZeroUsize) -> Self {
        Self {
            conversation: Vec::new(),
            phase: Phase::Idle,
            summarizing: Summarizing::Idle,
            room: Room::DEFAULT,
            wiring,
            threads: Threads::default(),
            sub_sessions: HashMap::new(),
            seen: Seen::new(seen_capacity),
            ids: Ids::default(),
            handing_off: false,
            unrecorded: 0,
        }
    }
}

impl AgentState {
    pub(crate) fn working(&self) -> bool {
        matches!(
            self.phase,
            Phase::Thinking { .. } | Phase::Replied { .. } | Phase::UsingTools { .. }
        )
    }
}

/// The loaded entries without a message heard again. Two PCs that were apart can each hear the
/// same message, such as one routine's run, and both records are kept once they link again. It is
/// one message, so an answer to it on either PC is the answer, by the same rule that hears a
/// redelivered message once while the assistant runs.
pub(crate) fn heard_once(
    marked: Vec<(Entry, bool)>,
    seen_capacity: NonZeroUsize,
) -> Vec<(Entry, bool)> {
    let mut seen = Seen::new(seen_capacity);
    let mut again: Vec<usize> = Vec::new();
    let mut once = Vec::with_capacity(marked.len());
    for (index, (mut entry, mine)) in marked.into_iter().enumerate() {
        match &mut entry {
            Entry::Heard { message, .. } => {
                if !seen.first_time(MessageKey {
                    channel: message.address.channel.clone(),
                    message: message.id.clone(),
                }) {
                    again.push(index);
                    continue;
                }
            }
            Entry::Acted { answered, .. } => {
                *answered -= again.partition_point(|dropped| *dropped < *answered);
            }
            _ => {}
        }
        once.push((entry, mine));
    }
    once
}

/// Whether the conversation is being summarized in the background. A restart starts `Idle`.
pub(crate) enum Summarizing {
    Idle,
    /// `kept` is the message the summary will name. A summary asked because the conversation
    /// went quiet is dropped when a request for a reply goes out before it comes back.
    Running {
        summary: SummaryId,
        kept: MessageRef,
        reason: Reason,
    },
    /// The last try failed. Another waits for a step more than `weight`.
    Failed {
        weight: usize,
    },
}

pub(crate) enum Phase {
    Idle,
    /// `reminded` is set on the call made only to tell the model its text reached no one, so
    /// text alone a second time ends the turn. `gather` is the wait for more owner messages that
    /// began with the call an owner message caused. A reply that comes before the wait ends is
    /// kept until it does, and another owner message cancels the call and starts both over.
    Thinking {
        call: CallId,
        after: AfterReply,
        answered: usize,
        reminded: bool,
        gather: Option<GatherId>,
    },
    /// The reply came while owner messages were still gathered. It runs once the wait ends, and
    /// another owner message drops it.
    Replied {
        gather: GatherId,
        reply: Box<Reply>,
        after: AfterReply,
        answered: usize,
        reminded: bool,
    },
    /// An owner message waits here too. Tools finish, or time out, before the next call.
    /// `held` is what the reply said beside calls that hold their words back, sent once every
    /// call is done only if every call went through: none failed, which clears `went`, and none
    /// only asked the owner, which sets `asked`.
    UsingTools {
        waiting: HashMap<ToolRunId, ToolCallId>,
        call_again: bool,
        held: Vec<Action>,
        went: bool,
        asked: bool,
    },
    /// Shutdown waits for running tools, so their results are recorded.
    Stopping {
        waiting: HashMap<ToolRunId, ToolCallId>,
    },
}

/// What a model call came back with.
pub(crate) struct Reply {
    pub(crate) result: Result<ModelReply, ModelError>,
    pub(crate) holds_words: bool,
}

/// What happens when the reply in flight arrives. Its actions always run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AfterReply {
    /// Nothing new arrived. The turn ends unless tools were requested.
    Finish,
    /// Someone else spoke during the call. The model is called again with the new input.
    CallAgain,
}

/// How a new input meets a model call in flight.
pub(crate) enum Arrival {
    /// An owner message. The call in flight is cancelled and the model is called anew. What it
    /// replies is kept until a wait for more owner messages ends.
    Interrupts,
    /// Anything else. The reply in flight runs, then the model is called again.
    Joins,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MessageKey {
    pub(crate) channel: ChannelId,
    pub(crate) message: ExternalMessageId,
}

/// Bounded set of recent message ids, so a redelivered Slack message is heard once.
pub(crate) struct Seen {
    order: VecDeque<MessageKey>,
    set: HashSet<MessageKey>,
    capacity: NonZeroUsize,
}

impl Seen {
    pub(crate) fn new(capacity: NonZeroUsize) -> Self {
        Self {
            order: VecDeque::with_capacity(capacity.get()),
            set: HashSet::with_capacity(capacity.get()),
            capacity,
        }
    }

    pub(crate) fn first_time(&mut self, key: MessageKey) -> bool {
        if !self.set.insert(key.clone()) {
            return false;
        }
        self.order.push_back(key);
        if self.order.len() > self.capacity.get()
            && let Some(oldest) = self.order.pop_front()
        {
            self.set.remove(&oldest);
        }
        true
    }
}
