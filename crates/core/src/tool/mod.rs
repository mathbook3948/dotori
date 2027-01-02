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

/// The verbs a tool of dotori's own starts with, each with one meaning. A tool is named as a
/// verb, followed by what it acts on when the verb alone is unclear, such as `remove_routine`,
/// `read_page` or `say`. The meanings are in docs/architecture/agents.md.
pub const TOOL_VERBS: [&str; 21] = [
    "add",
    "remove",
    "read",
    "write",
    "edit",
    "save",
    "list",
    "search",
    "fetch",
    "run",
    "call",
    "ask",
    "answer",
    "say",
    "fill",
    "delegate",
    "stop",
    "end",
    "upload",
    "screenshot",
    "act",
];

const READING_VERBS: [&str; 4] = ["read", "list", "search", "fetch"];

/// Whether the tool of dotori's own called `name` only reads, as its verb says. The name of a
/// relayed MCP server's tool says nothing.
pub(crate) fn reads(name: &str) -> bool {
    !name.contains("__")
        && name
            .split('_')
            .next()
            .is_some_and(|verb| READING_VERBS.contains(&verb))
}

const NAME_LONGEST: usize = 64;

/// A tool's name as the model sees it. A tool of dotori's own follows [`TOOL_VERBS`]. A relayed
/// MCP server's tool keeps its own name after `<server>__`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ToolName(Name);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Name {
    Own(&'static str),
    Other(String),
}

impl ToolName {
    /// A tool of dotori's own. Panics when `name` does not follow [`TOOL_VERBS`], at compile
    /// time in a `const`.
    pub const fn own(name: &'static str) -> Self {
        assert!(
            well_named(name),
            "a tool of dotori's own is named as a verb of TOOL_VERBS and what it acts on"
        );
        Self(Name::Own(name))
    }

    /// `tool` of the MCP server `server`, under the name the server gave it, in the characters
    /// model APIs allow and no longer than 64. A `.`, which MCP allows in a tool's name, becomes
    /// `_`.
    pub fn relayed(server: &str, tool: &str) -> Option<Self> {
        let name = format!("{server}__{}", tool.replace('.', "_"));
        let fits = !server.is_empty()
            && !tool.is_empty()
            && name.len() <= NAME_LONGEST
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        fits.then_some(Self(Name::Other(name)))
    }

    /// A name dotori's own MCP server listed: one of [`ToolName::own`] or [`ToolName::relayed`].
    pub fn listed(name: &str) -> Option<Self> {
        if let Some((server, tool)) = name.split_once("__") {
            return Self::relayed(server, tool).filter(|relayed| relayed.as_str() == name);
        }
        well_named(name).then(|| Self(Name::Other(name.to_owned())))
    }

    pub fn as_str(&self) -> &str {
        match &self.0 {
            Name::Own(name) => name,
            Name::Other(name) => name,
        }
    }
}

impl fmt::Display for ToolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl PartialEq<str> for ToolName {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<String> for ToolName {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for ToolName {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

const fn well_named(name: &str) -> bool {
    let bytes = name.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        let joins = byte == b'_' && at > 0 && at + 1 < bytes.len() && bytes[at - 1] != b'_';
        if !byte.is_ascii_lowercase() && !joins {
            return false;
        }
        at += 1;
    }
    let mut verb = 0;
    while verb < TOOL_VERBS.len() {
        if starts_with_word(bytes, TOOL_VERBS[verb].as_bytes()) {
            return true;
        }
        verb += 1;
    }
    false
}

const fn starts_with_word(name: &[u8], word: &[u8]) -> bool {
    if name.len() < word.len() || (name.len() > word.len() && name[word.len()] != b'_') {
        return false;
    }
    let mut at = 0;
    while at < word.len() {
        if name[at] != word[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// The owner's message a tool call follows: where the agent last heard the owner before the
/// model asked for the call, the name the owner goes by there, and who else can read that room.
/// A call that follows a sub-session's result has the origin of the job, unless the owner spoke
/// in the same turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub address: Address,
    pub owner: String,
    pub audience: Option<Audience>,
}

tokio::task_local! {
    static ORIGIN: Option<Origin>;
    static TOPIC: Option<String>;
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

/// The topic of the tool call running now, or `None` for the default conversation or outside a
/// tool call.
pub fn topic() -> Option<String> {
    TOPIC.try_with(Clone::clone).ok().flatten()
}

/// Runs `run` inside `topic`, so tools know which topic invoked them even when two topics run at
/// the same time.
pub async fn in_topic<T>(topic: Option<String>, run: impl Future<Output = T>) -> T {
    TOPIC.scope(topic, run).await
}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: ToolName,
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
    /// Whether the call now waits for the owner to answer a card, so it has not run yet. The
    /// record keeps it, so a window that shows an earlier conversation again knows the card
    /// whatever `text` said.
    pub waits_for_owner: bool,
    /// How the model goes on from here, in dotori's own words. `text` may come from anywhere, so
    /// nothing in it is ever read as this.
    pub next: Option<String>,
    /// What the call started and left running, whose end comes later as another result of the
    /// same call. The record keeps it, so whichever PC runs the main session then asks for it.
    pub running: Option<Running>,
}

/// Work a call left running on one of the owner's PCs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Running {
    pub id: String,
    /// The key of the PC it runs on, or `None` on a PC that has none yet.
    pub pc: Option<String>,
}

/// Knows how the work that calls left running ends.
pub trait Ends: Send + Sync + 'static {
    /// Waits until `running` ended, however long that takes and also while its PC is away, and
    /// gives what came of it. Work that ended with the dotori it ran in is an error.
    fn end_of(&self, running: Running) -> BoxFuture<'_, Result<ToolOutput, ToolError>>;

    /// What came of `running` when that is already known on this PC. An agent that stops asks
    /// this, because whoever goes on after it may no longer reach this PC.
    fn ended(&self, running: &Running) -> Option<Result<ToolOutput, ToolError>>;
}

impl ToolOutput {
    /// Says `text` after what it already says of how the model goes on.
    pub fn add_next(&mut self, text: &str) {
        match &mut self.next {
            Some(next) => {
                next.push('\n');
                next.push_str(text);
            }
            None => self.next = Some(text.to_owned()),
        }
    }
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        Self {
            text,
            attachments: Vec::new(),
            waits_for_owner: false,
            next: None,
            running: None,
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
/// owner. `happened` may carry text from outside, such as a page title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    happened: String,
    next: Option<String>,
}

impl Told {
    pub fn happened(text: impl Into<String>) -> Self {
        Self {
            happened: text.into(),
            next: None,
        }
    }

    /// This, with `text` as how the model goes on.
    #[must_use]
    pub fn next(self, text: impl Into<String>) -> Self {
        Self {
            next: Some(text.into()),
            ..self
        }
    }

    /// This, with `head` in front of what happened.
    #[must_use]
    pub fn headed(self, head: &str) -> Self {
        Self {
            happened: format!("{head}{}", self.happened),
            ..self
        }
    }

    /// Both parts as one text, for a way that carries only text, with how the model goes on set
    /// apart in a `<next>` tag. A `<next>` tag in either part is written as text, so only the tag
    /// this sets apart reads as one.
    pub fn text(&self) -> String {
        match &self.next {
            Some(next) => format!("{}\n<next>{}</next>", quoted(&self.happened), quoted(next)),
            None => quoted(&self.happened),
        }
    }

    /// The parts of a text in which every `<next>` tag is dotori's own, as [`Told::text`] writes
    /// it and as [`quoted`] leaves text from outside.
    pub fn read(text: &str) -> Self {
        let mut happened = String::with_capacity(text.len());
        let mut next = Vec::new();
        let mut rest = text;
        while let Some((before, (said, after))) = rest
            .split_once("<next>")
            .and_then(|(before, inner)| Some((before, inner.split_once("</next>")?)))
        {
            happened.push_str(before.strip_suffix('\n').unwrap_or(before));
            next.push(said);
            rest = after;
        }
        happened.push_str(rest);
        Self {
            happened,
            next: (!next.is_empty()).then(|| next.join("\n")),
        }
    }

    pub fn into_parts(self) -> (String, Option<String>) {
        (self.happened, self.next)
    }
}

impl From<String> for Told {
    fn from(happened: String) -> Self {
        Self::happened(happened)
    }
}

impl From<&str> for Told {
    fn from(happened: &str) -> Self {
        Self::happened(happened)
    }
}

impl From<Told> for ToolOutput {
    fn from(told: Told) -> Self {
        let (text, next) = told.into_parts();
        Self {
            next,
            ..Self::from(text)
        }
    }
}

impl From<Told> for ToolError {
    fn from(told: Told) -> Self {
        let (detail, next) = told.into_parts();
        Self { detail, next }
    }
}

impl From<ToolOutput> for Told {
    fn from(output: ToolOutput) -> Self {
        Self {
            happened: output.text,
            next: output.next,
        }
    }
}

impl From<ToolError> for Told {
    fn from(error: ToolError) -> Self {
        Self {
            happened: error.detail,
            next: error.next,
        }
    }
}

/// `text` from outside dotori with every `<next>` tag in it written as text, so none reads as
/// dotori's own.
pub fn quoted(text: &str) -> String {
    without_tag(text, "next")
}

/// `text` with every opening and closing tag named `tag` written as text.
pub fn without_tag(text: &str, tag: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = rest[at + 1..].trim_start_matches(|c: char| c == '/' || c.is_whitespace());
        let named = after
            .get(..tag.len())
            .is_some_and(|word| word.eq_ignore_ascii_case(tag))
            && !after[tag.len()..].starts_with(|c: char| c.is_alphanumeric() || "-_:.".contains(c));
        out.push_str(if named { "&lt;" } else { "<" });
        rest = &rest[at + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolError {
    pub detail: String,
    /// How the model goes on from here, in dotori's own words, as in [`ToolOutput::next`].
    pub next: Option<String>,
}

impl ToolError {
    pub fn new(detail: String) -> Self {
        Self { detail, next: None }
    }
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
    /// the owner was asked. A call that can tell only once it ran says so in its output instead.
    /// When every call of a reply only asked, the model is not called again until something
    /// arrives, such as what the owner decided. A toolbox that wraps another passes this on.
    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        let _ = call;
        false
    }

    /// Whether the tool `call` names only reads and changes nothing, as the server that runs it
    /// says. A toolbox that wraps another passes this on. One that cannot tell says no, so that
    /// a call that must wait for the owner still does.
    fn only_reads(&self, call: &ToolCall) -> bool {
        let _ = call;
        false
    }

    /// Whether words the model writes beside `call` can only be about how it went, as when it
    /// changes what the owner keeps or does something once the owner allows it. Such words reach
    /// the owner once every call of the reply went through, and never when one failed or waits
    /// for the owner. A call that itself waits for the owner holds only the words after it: those
    /// before it say why the owner is asked, and the owner reads them above the card. A call that
    /// asks the owner to do something themselves holds none. A toolbox that wraps another passes
    /// this on.
    fn holds_words(&self, call: &ToolCall) -> bool {
        self.waits_for_owner(call)
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
