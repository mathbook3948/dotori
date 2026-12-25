use crate::id::ChannelId;
use crate::id::ExternalMessageId;
use crate::llm::Failure;
use crate::llm::ModelTrace;
use crate::message::Content;
use crate::message::Message;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;
use crate::tool::ToolCall;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;

/// Short handle core gives each place it has heard from.
/// The model replies by handle and never writes connector ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ThreadRef(u32);

impl ThreadRef {
    /// For connectors that read a handle back, such as from model output or the raw record.
    /// Core refuses a reply to a handle it never gave out.
    pub fn new(index: u32) -> Self {
        Self(index)
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

/// A heard message, named by what is the same on every PC. Conversation positions and record
/// numbers are not.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageRef {
    pub channel: ChannelId,
    pub id: ExternalMessageId,
}

impl MessageRef {
    /// The reference to `message`.
    pub fn of(message: &Message) -> Self {
        Self {
            channel: message.address.channel.clone(),
            id: message.id.clone(),
        }
    }
}

/// One line of the main session, in arrival order. The model reads this.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Heard {
        thread: ThreadRef,
        message: Message,
    },
    /// What the model decided in one reply, recorded before any of it runs.
    /// `answered` is how many entries the model had read, so a connector can place the reply
    /// before the entries that arrived while it was thinking.
    Acted {
        actions: Vec<Action>,
        answered: usize,
        trace: Option<ModelTrace>,
    },
    ToolReturned {
        call: ToolCallId,
        result: Result<ToolOutput, ToolError>,
    },
    SubSessionReturned {
        spec: SubSessionSpec,
        outcome: SubSessionOutcome,
        session: Option<String>,
    },
    /// An action core could not carry out, such as a reply to a thread it never heard from.
    Refused(Action),
    DeliveryFailed {
        thread: ThreadRef,
        text: String,
        detail: String,
    },
    ModelFailed {
        failure: Failure,
        detail: String,
    },
    ChannelEnded {
        channel: ChannelId,
        detail: Option<String>,
    },
    /// The model wrote this text and called no tool, so it reached no one. The model is called
    /// once more to send it or let it go.
    Unsent {
        text: String,
    },
    /// A summary of everything before the heard message `kept`, which is the first one kept word
    /// for word. It is appended when made, so it always sits after `kept`.
    Summarized {
        kept: MessageRef,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// `privately` sends it to the room on the thread's channel that only the owner reads,
    /// instead of to the thread itself. The files go with the text.
    Say {
        thread: ThreadRef,
        content: Content,
        privately: bool,
    },
    UseTool(ToolCall),
    Delegate(SubSessionSpec),
}

impl Entry {
    /// Whether `other` is this same entry as a record loaded it. A heard message is told by its
    /// channel and id, because the record may keep a different time for it. A reply is told by
    /// what it did, because forgetting an earlier entry moves its `answered` here but not in the
    /// record.
    pub fn is_same(&self, other: &Entry) -> bool {
        match (self, other) {
            (Entry::Heard { message: a, .. }, Entry::Heard { message: b, .. }) => {
                a.address.channel == b.address.channel && a.id == b.id
            }
            (
                Entry::Acted {
                    actions: a,
                    trace: x,
                    ..
                },
                Entry::Acted {
                    actions: b,
                    trace: y,
                    ..
                },
            ) => a == b && x == y,
            _ => self == other,
        }
    }
}
