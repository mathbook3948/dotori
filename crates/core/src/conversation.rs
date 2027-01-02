use crate::id::ChannelId;
use crate::id::ExternalMessageId;
use crate::llm::Failure;
use crate::llm::ModelTrace;
use crate::message::Content;
use crate::message::Message;
use crate::sub_session::Ran;
use crate::sub_session::ResultFiles;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;
use crate::tool::Origin;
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
    /// With `more` the model was not done, so it is called again to go on. Beside a tool call it
    /// is false, as what the call returns decides that.
    Acted {
        actions: Vec<Action>,
        answered: usize,
        trace: Option<ModelTrace>,
        more: bool,
    },
    ToolReturned {
        call: ToolCallId,
        result: Result<ToolOutput, ToolError>,
    },
    SubSessionReturned {
        spec: SubSessionSpec,
        outcome: SubSessionOutcome,
        session: Option<String>,
        files: ResultFiles,
        ran: Option<Ran>,
    },
    /// The PC that runs the job `spec`, which the owner calls `pc`, has been out of reach for a
    /// while. The job is still open.
    SubSessionAway {
        spec: SubSessionSpec,
        pc: String,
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
    /// A step of a card that asks the owner to allow a call. It is only in the record, so that a
    /// card outlives the dotori that showed it, and never in a conversation the model reads.
    Card(CardStep),
    /// The facts from memory the heard message `message` got when the model first read it, by
    /// their ids, and none when no fact was near enough. It is only in the record, so that what
    /// was attached can be looked into, and never in a conversation the model reads.
    Recalled {
        message: MessageRef,
        facts: Vec<String>,
    },
}

/// What happened to the card `card`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardStep {
    /// Stored before the owner sees the card.
    Asked(AskedCard),
    /// A chat room shows the card, or only points to it when `answers` is false.
    Posted {
        card: u64,
        channel: ChannelId,
        room: String,
        message: String,
        tag: String,
        answers: bool,
    },
    /// Stored before the call runs, so a card never lets its call run twice.
    Answered { card: u64, ok: bool, app_wide: bool },
    /// What came of the call, when no main session here could hear it.
    Done { card: u64, text: String },
    /// The PC that wrote this no longer runs the call, and the PC with the key `to` may. Only one
    /// PC may at a time, first the one that asked, so two PCs that cannot reach each other never
    /// both run it.
    Passed { card: u64, to: String },
}

impl CardStep {
    pub fn card(&self) -> u64 {
        match self {
            CardStep::Asked(asked) => asked.card,
            CardStep::Posted { card, .. }
            | CardStep::Answered { card, .. }
            | CardStep::Done { card, .. }
            | CardStep::Passed { card, .. } => *card,
        }
    }
}

/// A card as it was first shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedCard {
    pub card: u64,
    /// The call the owner is asked to allow, which runs with this same input.
    pub call: ToolCall,
    /// Which of the app's ways to run an allowed call this one takes, and what that way needs to
    /// know. The app gives both and reads them back.
    pub by: String,
    pub with: Option<String>,
    /// A fingerprint of what the call goes to, to tell whether it is still the same.
    pub to: Option<String>,
    pub origin: Option<Origin>,
    /// The key of the PC that asked.
    pub pc: Option<String>,
    /// What the owner calls the PC the call acts on, for a call that acts on one.
    pub runs_on: Option<String>,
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

impl Action {
    /// The tool call this is, if it is one.
    pub fn tool_call(&self) -> Option<&ToolCall> {
        match self {
            Self::UseTool(call) => Some(call),
            _ => None,
        }
    }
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
