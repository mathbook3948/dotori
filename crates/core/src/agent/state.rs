use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::num::NonZeroUsize;

use crate::agent::event::Beside;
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

/// One topic's independent conversation state: its entries, phase, background summary, thread
/// table, and running sub-sessions. Multiple topics can think and run tools at the same time.
pub(crate) struct TopicState {
    pub(crate) conversation: Vec<Entry>,
    pub(crate) phase: Phase,
    pub(crate) summarizing: Summarizing,
    pub(crate) threads: Threads,
    pub(crate) sub_sessions: HashMap<SubSessionId, SubSessionSpec>,
    /// How many entries of `conversation` have already been handed to the record store.
    pub(crate) flushed: usize,
}

impl Default for TopicState {
    fn default() -> Self {
        Self {
            conversation: Vec::new(),
            phase: Phase::Idle,
            summarizing: Summarizing::Idle,
            threads: Threads::default(),
            sub_sessions: HashMap::new(),
            flushed: 0,
        }
    }
}

impl TopicState {
    pub(crate) fn working(&self) -> bool {
        matches!(
            self.phase,
            Phase::Thinking { .. } | Phase::Replied { .. } | Phase::UsingTools { .. }
        )
    }

    pub(crate) fn waiting_tools(&self) -> bool {
        matches!(&self.phase, Phase::Stopping { waiting } if !waiting.is_empty())
    }
}

/// Everything the agent knows. Owned by the single consumer of the queue, so it needs no lock.
pub(crate) struct AgentState {
    pub(crate) topics: BTreeMap<Option<String>, TopicState>,
    /// The room of the model that answers next, set before each event.
    pub(crate) room: Room,
    pub(crate) wiring: Wiring,
    pub(crate) seen: Seen,
    pub(crate) ids: Ids,
    pub(crate) handing_off: bool,
    pub(crate) stopping: bool,
    pub(crate) calls: HashMap<CallId, Option<String>>,
    pub(crate) tools: HashMap<ToolRunId, Option<String>>,
    pub(crate) subs: HashMap<SubSessionId, Option<String>>,
    pub(crate) summaries: HashMap<SummaryId, Option<String>>,
    pub(crate) gathers: HashMap<GatherId, Option<String>>,
}

impl AgentState {
    /// Resumes every topic's conversation loaded from the raw record. Each topic interns its
    /// threads in arrival order so recorded `ThreadRef`s match, while recent message ids are seen
    /// across all topics. Open tools and sub-sessions this PC started before stopping get a
    /// stopped result appended in their own topic.
    pub(crate) fn resume(
        wiring: Wiring,
        seen_capacity: NonZeroUsize,
        marked: Vec<(Option<String>, Entry, bool)>,
        running: Vec<SubSessionSpec>,
        pc: Option<&str>,
    ) -> Self {
        let mut state = Self::new(wiring, seen_capacity);
        let mut grouped: BTreeMap<Option<String>, Vec<(Entry, bool)>> = BTreeMap::new();
        grouped.insert(None, Vec::new());
        for (topic, entry, mine) in marked {
            if let Entry::Heard { message, .. } = &entry {
                state.seen.first_time(MessageKey {
                    channel: message.address.channel.clone(),
                    message: message.id.clone(),
                });
            }
            grouped.entry(topic).or_default().push((entry, mine));
        }
        let mut running_by_topic: BTreeMap<Option<String>, Vec<SubSessionSpec>> = BTreeMap::new();
        for spec in running {
            running_by_topic
                .entry(spec.topic.clone())
                .or_default()
                .push(spec);
        }
        let stopped = String::from("stopped by a restart");
        for (topic, entries) in grouped {
            let mut ts = TopicState::default();
            let mut tools = Vec::new();
            let mut delegated = open_here(&entries, pc);
            for (entry, mine) in &entries {
                match entry {
                    Entry::Heard { message, .. } => {
                        ts.threads.intern(message.address.clone());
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
            if let Some(still_running) = running_by_topic.remove(&topic) {
                for spec in still_running {
                    if let Some(index) = delegated.iter().position(|open| *open == spec) {
                        delegated.remove(index);
                    }
                }
            }
            ts.conversation = entries.into_iter().map(|(entry, _)| entry).collect();
            ts.flushed = ts.conversation.len();
            for call in tools {
                ts.conversation.push(Entry::ToolReturned {
                    call,
                    result: Err(ToolError {
                        detail: stopped.clone(),
                    }),
                });
            }
            for spec in delegated {
                ts.conversation.push(Entry::SubSessionReturned {
                    spec,
                    outcome: SubSessionOutcome::Failed(stopped.clone()),
                    session: None,
                });
            }
            state.topics.insert(topic, ts);
        }
        state
    }

    pub(crate) fn new(wiring: Wiring, seen_capacity: NonZeroUsize) -> Self {
        let mut topics = BTreeMap::new();
        topics.insert(None, TopicState::default());
        Self {
            topics,
            room: Room::DEFAULT,
            wiring,
            seen: Seen::new(seen_capacity),
            ids: Ids::default(),
            handing_off: false,
            stopping: false,
            calls: HashMap::new(),
            tools: HashMap::new(),
            subs: HashMap::new(),
            summaries: HashMap::new(),
            gathers: HashMap::new(),
        }
    }

    pub(crate) fn topic(&self, topic: &Option<String>) -> Option<&TopicState> {
        self.topics.get(topic)
    }

    pub(crate) fn topic_mut(&mut self, topic: &Option<String>) -> &mut TopicState {
        let stopping = self.stopping;
        self.topics.entry(topic.clone()).or_insert_with(|| {
            let mut ts = TopicState::default();
            if stopping {
                ts.phase = Phase::Stopping {
                    waiting: HashMap::new(),
                };
            }
            ts
        })
    }

    pub(crate) fn any_waiting_tools(&self) -> bool {
        self.topics.values().any(TopicState::waiting_tools)
    }
}

/// The loaded entries without a message heard again. Two PCs that were apart can each hear the
/// same message, such as one routine's run, and both records are kept once they link again. It is
/// one message, so an answer to it on either PC is the answer, by the same rule that hears a
/// redelivered message once while the assistant runs.
pub(crate) fn heard_once(
    marked: Vec<(Option<String>, Entry, bool)>,
    seen_capacity: NonZeroUsize,
) -> Vec<(Option<String>, Entry, bool)> {
    let mut seen = Seen::new(seen_capacity);
    let mut indices: HashMap<Option<String>, usize> = HashMap::new();
    let mut again: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    let mut once = Vec::with_capacity(marked.len());
    for (topic, mut entry, mine) in marked {
        let index = {
            let count = indices.entry(topic.clone()).or_insert(0);
            let current = *count;
            *count += 1;
            current
        };
        match &mut entry {
            Entry::Heard { message, .. } => {
                if !seen.first_time(MessageKey {
                    channel: message.address.channel.clone(),
                    message: message.id.clone(),
                }) {
                    again.entry(topic).or_default().push(index);
                    continue;
                }
            }
            Entry::Acted { answered, .. } => {
                if let Some(dropped) = again.get(&topic) {
                    *answered -= dropped.partition_point(|dropped| *dropped < *answered);
                }
            }
            _ => {}
        }
        once.push((topic, entry, mine));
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
    pub(crate) beside: Beside,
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
