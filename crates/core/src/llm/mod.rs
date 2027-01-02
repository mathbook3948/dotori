use std::error::Error;
use std::fmt;
use std::time::Duration;

use crate::BoxFuture;
use crate::carried::Room;
use crate::conversation::Action;
use crate::conversation::Entry;
use crate::conversation::MessageRef;
use crate::tool::ToolSpec;

#[derive(Clone, Debug)]
pub struct ModelRequest {
    pub conversation: Vec<Entry>,
    pub tools: Vec<ToolSpec>,
    /// What the app adds to the model's instructions, such as the owner's profile. Core leaves
    /// it empty.
    pub context: Option<String>,
    /// What the app adds right after heard messages, such as memory related to them. Core
    /// leaves it empty.
    pub attached: Vec<Attached>,
    /// The IANA name of the time zone message times are shown in, or `None` for the connector's own PC.
    pub time_zone: Option<String>,
    /// The topic whose conversation this request carries, or `None` for the default conversation.
    pub topic: Option<String>,
    /// Where the files of the conversation are as this PC sees them. Core leaves it empty.
    pub files: FilesHere,
}

/// The files of a conversation as the PC that calls the model sees them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilesHere {
    /// What the owner calls this PC, while they have more than one. A file that names no PC is on
    /// this one.
    pub pc: Option<String>,
    /// The copies this PC has of pictures that are on other PCs.
    pub copies: Vec<CopyHere>,
}

/// A copy of the file at `path` on the PC `pc`, kept on this PC at `here`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyHere {
    pub pc: String,
    pub path: String,
    pub here: String,
}

/// Words the app adds right after one heard message. They are not part of the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    pub message: MessageRef,
    pub text: String,
    pub kind: Added,
}

/// What words the app adds to a heard message are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    /// What the app looked up for it, such as related memory.
    Memory,
    /// How the model goes on from it, in dotori's own words.
    Next,
}

/// What a model is asked to summarize: the summary so far and what came after it.
#[derive(Clone, Debug)]
pub struct SummaryRequest {
    /// The summary so far, which the new one merges.
    pub previous: Option<String>,
    /// What came after it, oldest first.
    pub conversation: Vec<Entry>,
    /// Same meaning as [`ModelRequest::time_zone`].
    pub time_zone: Option<String>,
    /// The main request the summary is asked at the end of, so the provider reads it from its
    /// cache. `None` asks for the summary on its own, from `previous` and `conversation`.
    pub branch: Option<Branch>,
}

/// A summary asked as the next turn of the main conversation. The request is the one the main
/// session would send now, so it starts with what the provider cached of the last one.
#[derive(Clone, Debug)]
pub struct Branch {
    /// Filled like a request for a reply: the shell adds the tools, and the app what it adds to
    /// every main request.
    pub request: ModelRequest,
    /// The message the summary stops before. It and everything after it stay word for word.
    pub kept: MessageRef,
}

/// A one-off task apart from the conversation, such as reading part of it for facts. The model
/// answers by calling the one tool the task offers.
#[derive(Clone, Debug)]
pub struct TaskRequest {
    /// The whole system prompt of the task.
    pub instructions: String,
    /// What the task works on.
    pub input: String,
    /// The tool the model must call to answer.
    pub tool: ToolSpec,
}

#[derive(Clone, Debug)]
pub struct ModelReply {
    pub actions: Vec<Action>,
    pub trace: Option<ModelTrace>,
    /// The text the model wrote when it called no tool that does anything, which reached no one.
    pub unsent: Option<Unsent>,
    /// The model is not done and is to be called again: it said so beside its
    /// words, or one of its calls was turned down.
    pub more: bool,
}

/// Text that reached no one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsent {
    pub text: String,
    /// The model also said that it ends its turn without a word, so the text is most likely a
    /// remark to itself.
    pub ended: bool,
}

/// What a connector needs to replay a reply exactly, such as the provider's raw content with
/// its thinking blocks. Core records it and hands it back unread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelTrace {
    pub provider: String,
    pub data: String,
}

/// Why a model call failed, in the words an owner can act on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Failure {
    /// The provider turned the key down.
    Key,
    /// The provider has no such model or address.
    Missing,
    /// The provider stayed overloaded or erroring after the retries.
    Busy,
    /// Nothing answered at the provider's address.
    Unreachable,
    /// The model answered with nothing usable, or the conversation no longer fits.
    Unfinished,
    /// The coding agent chosen to carry the conversation is on no PC that could run it.
    NoAgent,
    #[default]
    Other,
}

#[derive(Clone, Debug)]
pub struct ModelError {
    pub failure: Failure,
    pub detail: String,
}

impl ModelError {
    /// A failure with no cause the owner can act on.
    pub fn other(detail: impl Into<String>) -> Self {
        Self {
            failure: Failure::Other,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "model failed: {}", self.detail)
    }
}

impl Error for ModelError {}

/// The tokens one model call used, split by how the provider bills them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    /// Input the provider read fresh.
    pub input: u64,
    /// Input the provider read from its cache.
    pub cache_read: u64,
    /// Input the provider wrote to its cache.
    pub cache_write: u64,
    pub output: u64,
}

/// What a model call was made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Work {
    /// A turn of the conversation.
    Reply,
    /// A summary of the conversation.
    Summary,
    /// A task apart from the conversation.
    Task,
}

impl Work {
    pub const ALL: [Self; 3] = [Self::Reply, Self::Summary, Self::Task];

    /// The name the work is kept under.
    pub fn name(self) -> &'static str {
        match self {
            Self::Reply => "reply",
            Self::Summary => "summary",
            Self::Task => "task",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|work| work.name() == name)
    }
}

/// Where a connector counts the tokens of every call that the provider answered.
pub trait Meter: Send + Sync + fmt::Debug + 'static {
    fn count(&self, model: &str, work: Work, tokens: Tokens);
}

/// Why a model could not be reached when it was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// The provider answered and turned the key down.
    KeyRefused,
    /// Nothing answered at the model's address.
    NoAnswer,
}

pub trait Model: Send + Sync + 'static {
    /// Dropping the returned future cancels the request.
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>>;

    /// One summary of the request's conversation, merged with the previous one.
    /// Dropping the returned future cancels the request.
    fn summarize(&self, _: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(async { Err(ModelError::other("this model cannot summarize")) })
    }

    /// The input of the one call the model made to the task's tool, as JSON. The request is
    /// apart from the conversation and carries no tools but that one.
    /// Dropping the returned future cancels the request.
    fn task(&self, _: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(async {
            Err(ModelError::other(
                "this model cannot do a task apart from the conversation",
            ))
        })
    }

    /// Whether the request after a dropped one starts over, as a model that keeps a session does.
    /// Such a model is not called while the owner may still add to what they said.
    fn restarts_when_dropped(&self) -> bool {
        false
    }

    /// How much of the conversation a request to this model carries.
    fn room(&self) -> Room {
        Room::DEFAULT
    }

    /// How long the provider keeps a request cached, counted from when it is sent. `None` when
    /// it keeps nothing, so a quiet conversation is never summarized to save rereading it.
    fn cache(&self) -> Option<Duration> {
        None
    }

    /// Whether the model answers with its address and key, asked in a way that costs nothing,
    /// such as listing the provider's models. A model with nothing to reach passes.
    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        Box::pin(async { Ok(()) })
    }

    /// Asks the provider how many tokens the model takes, so a model with a smaller window than
    /// the one set fits from the first request. A model whose provider does not say does nothing.
    fn measure(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}
