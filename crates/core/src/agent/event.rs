use std::time::SystemTime;

use crate::agent::ids::CallId;
use crate::agent::ids::GatherId;
use crate::agent::ids::SubSessionId;
use crate::agent::ids::SummaryId;
use crate::agent::ids::ToolRunId;
use crate::agent::left::Left;
use crate::channel::ChannelError;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::MessageRef;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::llm::ModelError;
use crate::llm::ModelReply;
use crate::message::Incoming;
use crate::message::Place;
use crate::sub_session::SubSessionReply;
use crate::sub_session::SubSessionSpec;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;
use crate::tool::Toolbox;
use crate::tool::reads;

/// How the words of a reply stand to the calls beside them, by place among its actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Beside {
    /// Words from here on are held back until every call of the reply is done.
    pub(crate) holds_from: Option<usize>,
    /// The last call that waits for the owner. Words before it say why the owner is asked, so
    /// they go out before its card shows.
    pub(crate) card_at: Option<usize>,
    /// Something in the reply reaches the owner, hands work off or may change something, so more
    /// came of it than reading.
    pub(crate) acts: bool,
}

impl Beside {
    /// What the calls among `actions` say of the words beside them.
    pub(crate) fn of(actions: &[Action], toolbox: &dyn Toolbox) -> Self {
        let mut beside = Beside::default();
        for (n, action) in actions.iter().enumerate() {
            let Action::UseTool(call) = action else {
                beside.acts = true;
                continue;
            };
            beside.acts |= !reads(&call.name) && !toolbox.only_reads(call);
            let (waits, holds) = (toolbox.waits_for_owner(call), toolbox.holds_words(call));
            if waits {
                beside.card_at = Some(n);
            }
            match (holds, waits) {
                (true, false) => beside.holds_from = Some(0),
                (true, true) if beside.holds_from != Some(0) => beside.holds_from = Some(n),
                _ => {}
            }
        }
        beside
    }
}

/// The single inbound queue item. Crate-private, so outside code reaches the queue only
/// through an `Inbox` and cannot forge a model reply or a sub-session outcome.
/// The runtime turns a panic in any spawned task into an `Err`, so every effect gets exactly one result.
pub(crate) enum Event {
    Received {
        channel: ChannelId,
        incoming: Incoming,
        at: SystemTime,
        host: Option<String>,
    },
    /// dotori's own timer asks the assistant to look for something to bring up. It is turned down
    /// while anything is under way, and given up when the owner speaks before it did anything.
    /// `ack` hears whether it was done.
    CheckIn {
        channel: ChannelId,
        incoming: Incoming,
        at: SystemTime,
        host: Option<String>,
        ack: u64,
    },
    ModelDone {
        call: CallId,
        result: Result<ModelReply, ModelError>,
        beside: Beside,
    },
    Gathered(GatherId),
    SummaryDone {
        summary: SummaryId,
        result: Result<String, ModelError>,
    },
    ToolDone {
        run: ToolRunId,
        result: Result<ToolOutput, ToolError>,
        asked_owner: bool,
    },
    SubSessionDone {
        sub_session: SubSessionId,
        reply: SubSessionReply,
    },
    /// `before_card` says that the words went ahead of a card for the owner.
    DeliveryDone {
        topic: Option<String>,
        thread: ThreadRef,
        place: Place,
        text: String,
        files: Vec<String>,
        before_card: bool,
        result: Result<(), ChannelError>,
    },
    ChannelEnded {
        channel: ChannelId,
        result: Result<(), ChannelError>,
    },
    SubSessionReturned {
        spec: SubSessionSpec,
        reply: SubSessionReply,
        record: bool,
        ack: u64,
    },
    /// The PC that runs the job `spec`, which the owner calls `pc`, has been out of reach for a
    /// while.
    SubSessionAway {
        spec: SubSessionSpec,
        pc: String,
    },
    /// What came of a call after its first result: of one that was cut off here while the PC that
    /// ran it still did, or of what a call left running. `record` is false when another PC
    /// recorded it already, and `ack` is who waits to hear whether it was taken.
    ReturnedLate {
        topic: Option<String>,
        call: ToolCallId,
        result: Result<ToolOutput, ToolError>,
        record: bool,
        ack: Option<u64>,
    },
    /// A turn the agent on another PC left unfinished when the main session moved here. That PC
    /// recorded it already.
    TakenOver {
        left: Left,
        ack: u64,
    },
    /// Asks which jobs handed to sub-sessions have no result yet, in every topic.
    OpenJobs {
        ask: u64,
    },
    /// Records the owner erased, which must leave the conversation too.
    Forgotten {
        entries: Vec<Entry>,
    },
    /// The owner erased what was attached to `messages`. They stay, and the summaries made after
    /// them, which may tell it, leave the conversation.
    AttachmentErased {
        messages: Vec<MessageRef>,
    },
    /// The owner asks to call the model again after it failed in `topic`.
    Retry {
        topic: Option<String>,
    },
    /// The conversation was loaded from the record. The turns in the topics `owed`, which the
    /// agent stopped in the middle of, go on now.
    Resumed {
        owed: Vec<Option<String>>,
    },
    /// The conversation in `topic` has been quiet since the last request for a reply, and the
    /// provider's cache of that request is about to run out.
    Quiet {
        topic: Option<String>,
    },
    Shutdown {
        handing_off: bool,
    },
}
