use std::time::SystemTime;

use crate::agent::ids::CallId;
use crate::agent::ids::GatherId;
use crate::agent::ids::SubSessionId;
use crate::agent::ids::SummaryId;
use crate::agent::ids::ToolRunId;
use crate::channel::ChannelError;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::id::ChannelId;
use crate::llm::ModelError;
use crate::llm::ModelReply;
use crate::message::Incoming;
use crate::message::Place;
use crate::sub_session::SubSessionOutcome;
use crate::sub_session::SubSessionSpec;
use crate::tool::ToolCallId;
use crate::tool::ToolError;
use crate::tool::ToolOutput;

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
    /// `holds_words` says whether a call of the reply holds back the words beside it.
    ModelDone {
        call: CallId,
        result: Result<ModelReply, ModelError>,
        holds_words: bool,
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
        outcome: SubSessionOutcome,
        session: Option<String>,
    },
    DeliveryDone {
        topic: Option<String>,
        thread: ThreadRef,
        place: Place,
        text: String,
        result: Result<(), ChannelError>,
    },
    ChannelEnded {
        channel: ChannelId,
        result: Result<(), ChannelError>,
    },
    SubSessionReturned {
        spec: SubSessionSpec,
        outcome: SubSessionOutcome,
        session: Option<String>,
        record: bool,
        ack: u64,
    },
    /// What came of a call that was cut off here while the PC that ran it still did. That PC
    /// recorded it already.
    ReturnedLate {
        topic: Option<String>,
        call: ToolCallId,
        result: Result<ToolOutput, ToolError>,
        ack: u64,
    },
    /// Records the owner erased, which must leave the conversation too.
    Forgotten {
        entries: Vec<Entry>,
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
