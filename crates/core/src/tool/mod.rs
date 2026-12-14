use std::error::Error;
use std::fmt;
use std::sync::Arc;

use crate::BoxFuture;
use crate::message::Address;
use crate::message::Attachment;
use crate::message::Audience;

/// The id the model provider gave one tool call, so its result can be paired with it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ToolCallId(Arc<str>);

impl ToolCallId {
    pub fn new(raw: impl Into<Arc<str>>) -> Self {
        Self(raw.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub id: ToolCallId,
    pub name: String,
    pub input: String,
}

/// The verbs a tool of dotori's own starts with. A tool is named as a verb, followed by what it
/// acts on when the verb alone is unclear, such as `add_routine`, `read_page` or `say`.
pub const TOOL_VERBS: [&str; 17] = [
    "add",
    "remove",
    "read",
    "write",
    "edit",
    "run",
    "search",
    "erase",
    "fetch",
    "ask",
    "say",
    "fill",
    "delegate",
    "list",
    "upload",
    "screenshot",
    "act",
];

/// Whether `name` follows that rule: lowercase words joined by `_`, the first a verb of
/// [`TOOL_VERBS`]. A relayed MCP server's tool keeps its own name after `<server>__`.
pub fn well_named(name: &str) -> bool {
    if name.contains("__") {
        return true;
    }
    let first = name.split('_').next().unwrap_or_default();
    TOOL_VERBS.contains(&first)
        && name
            .split('_')
            .all(|word| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_lowercase()))
}

/// The owner's message a tool call follows: where the agent last heard the owner before the
/// model asked for the call, the name the owner goes by there, and who else can read that room.
/// A call that follows a sub-session's result has no origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub address: Address,
    pub owner: String,
    pub audience: Option<Audience>,
}

tokio::task_local! {
    static ORIGIN: Option<Origin>;
}

/// Where the owner asked for the tool call that is running now, or `None` outside a tool call.
/// A task the call spawns does not carry it, so a toolbox reads it before spawning.
pub fn origin() -> Option<Origin> {
    ORIGIN.try_with(Clone::clone).ok().flatten()
}

/// Runs `run` as the tool call that `origin` asked for.
pub async fn asked_from<T>(origin: Option<Origin>, run: impl Future<Output = T>) -> T {
    ORIGIN.scope(origin, run).await
}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema of the input object, as JSON text.
    pub input_schema: String,
}

/// What a tool gives back: its text, and the files it made for the model to look at, such as a
/// picture of a window. The files are named like the ones the owner sends, so the record keeps
/// their paths and the model sees each picture right after the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub attachments: Vec<Attachment>,
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self {
            text,
            attachments: Vec::new(),
        }
    }
}

impl From<&str> for ToolOutput {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}

/// What a call or a card says came of it, failed or not: what happened, in words the owner
/// knows, and how the model goes on from it, which is the model's alone. Tool names, input keys
/// and code belong in `next`, so nothing in `happened` reads as something to pass on to the
/// owner. Both may carry text from outside, such as a page title, so a `<next>` tag in them is
/// written as text and only the tag this sets apart reads as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    happened: String,
    next: Option<String>,
}

impl Told {
    pub fn happened(text: impl Into<String>) -> Self {
        Self {
            happened: untagged(&text.into()),
            next: None,
        }
    }

    /// This, with `text` as how the model goes on.
    #[must_use]
    pub fn next(self, text: impl Into<String>) -> Self {
        Self {
            next: Some(untagged(&text.into())),
            ..self
        }
    }

    /// The text the model reads, with how it goes on set apart in a `<next>` tag.
    pub fn text(&self) -> String {
        match &self.next {
            Some(next) => format!("{}\n<next>{next}</next>", self.happened),
            None => self.happened.clone(),
        }
    }
}

impl From<Told> for ToolOutput {
    fn from(told: Told) -> Self {
        Self::from(told.text())
    }
}

impl From<Told> for ToolError {
    fn from(told: Told) -> Self {
        Self {
            detail: told.text(),
        }
    }
}

fn untagged(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = rest[at + 1..].trim_start_matches(|c: char| c == '/' || c.is_whitespace());
        let tag = after
            .get(..4)
            .is_some_and(|word| word.eq_ignore_ascii_case("next"));
        out.push_str(if tag { "&lt;" } else { "<" });
        rest = &rest[at + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolError {
    pub detail: String,
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tool failed: {}", self.detail)
    }
}

impl Error for ToolError {}

pub trait Toolbox: Send + Sync + 'static {
    fn specs(&self) -> Vec<ToolSpec>;

    /// Core never cancels a running tool, except when it exceeds the configured timeout.
    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>>;

    /// Whether `call` only asks the owner, so that a result that is not an error says just that
    /// the owner was asked. When every call of a reply only asked, the model is not called again
    /// until something arrives, such as what the owner decided. A toolbox that wraps another
    /// passes this on.
    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        let _ = call;
        false
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
