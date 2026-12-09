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
}

/// Words the app adds right after one heard message. They are not part of the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    pub message: MessageRef,
    pub text: String,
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
    /// The text the model wrote when it called no tool, which reached no one.
    pub unsent: Option<String>,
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
}
