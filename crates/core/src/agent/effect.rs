use crate::agent::ids::CallId;
use crate::agent::ids::GatherId;
use crate::agent::ids::SubSessionId;
use crate::agent::ids::SummaryId;
use crate::agent::ids::ToolRunId;
use crate::channel::Traffic;
use crate::conversation::Entry;
use crate::conversation::ThreadRef;
use crate::llm::Failure;
use crate::llm::SummaryRequest;
use crate::message::Address;
use crate::message::Content;
use crate::sub_session::SubSessionSpec;
use crate::tool::Origin;
use crate::tool::Running;
use crate::tool::ToolCall;
use crate::tool::ToolCallId;

/// The closed set of things the agent asks the world to do.
/// Anything with a result comes back as an `Event` carrying the same id.
pub(crate) enum Effect {
    Deliver {
        topic: Option<String>,
        thread: ThreadRef,
        to: Address,
        content: Content,
        before_card: bool,
    },
    Show(Traffic),
    /// The shell adds the current tool specs to build the request. `gather` is the wait for more
    /// owner messages still running. The call may be cancelled until it ends, so a model that
    /// starts over after a dropped request is called only then.
    CallModel {
        topic: Option<String>,
        call: CallId,
        conversation: Vec<Entry>,
        gather: Option<GatherId>,
        apart: bool,
    },
    CancelModel(CallId),
    /// The shell waits, then sends `Event::Gathered` with the same id. It comes before the call
    /// that carries the same id.
    Gather {
        topic: Option<String>,
        gather: GatherId,
    },
    /// A result nobody waits for any more is ignored.
    Summarize {
        summary: SummaryId,
        request: SummaryRequest,
    },
    /// Stops a summary nobody waits for, so its request costs no more.
    CancelSummary(SummaryId),
    RunTool {
        topic: Option<String>,
        run: ToolRunId,
        call: ToolCall,
        origin: Option<Origin>,
    },
    /// Waits for the end of what `call` left running, which comes back as `Event::ReturnedLate`.
    AwaitEnd {
        topic: Option<String>,
        call: ToolCallId,
        running: Running,
    },
    SpawnSubSession {
        topic: Option<String>,
        sub_session: SubSessionId,
        spec: SubSessionSpec,
        origin: Option<Origin>,
    },
    /// Says whether a result handed in from outside was taken, once it is recorded.
    Acknowledge(u64, bool),
    /// Answers which jobs have no result yet.
    TellOpenJobs(u64, Vec<SubSessionSpec>),
    /// Tells the owner the model could not answer. `origin` is where the owner asked for it.
    Failed {
        topic: Option<String>,
        failure: Failure,
        detail: String,
        origin: Option<Origin>,
    },
    /// Tells the owner the model is being called again after it failed.
    Retried {
        topic: Option<String>,
    },
    Stop,
}
