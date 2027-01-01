//! Coding agents dotori talks to over their own protocols: Claude Code's stream-json, Codex's
//! app-server, Pi's RPC mode, and the Agent Client Protocol. Sub-sessions hand one brief to a session here.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::sub_session::JobInbox;
use dotori_core::sub_session::ResultFiles;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionReply;
use dotori_mcp::server::Server;
use dotori_secret::Secret;
use serde_json::Value;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncWrite;

pub(crate) mod launch;

mod acp;
mod claude;
mod codex;
#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
#[path = "parity.test.rs"]
mod parity;
mod pi;
mod steps;
mod wire;

pub use acp::OfferedModel;
pub use acp::offered_models;
pub(crate) use wire::Ended;
pub(crate) use wire::Wire;

/// The name dotori's MCP server goes by in every agent configuration.
pub(crate) const SERVER: &str = "dotori";

/// Where dotori's MCP server listens now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAddress {
    pub url: String,
    pub token: Secret<String>,
    /// The names of the tools it serves.
    pub tools: Vec<String>,
}

/// The MCP server a coding agent connects to. Its address can change when it restarts.
pub trait McpServer: Send + Sync + 'static {
    /// The address for one run, which drives a browser tab of its own there. Fails when the
    /// server is down and could not start again.
    fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodingAgent {
    ClaudeCode,
    Codex,
    OpenCode,
    Pi,
    Gemini,
    Antigravity,
}

impl CodingAgent {
    /// The command each agent installs.
    pub fn program(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Pi => "pi",
            Self::Gemini => "gemini",
            Self::Antigravity => "agy",
        }
    }

    /// The agent's command, found where dotori finds every program it starts.
    pub fn find(self) -> Option<PathBuf> {
        dotori_native::find_program(self.program())
    }

    /// The variable that points the agent at an account's folder, when it has one.
    pub fn account_variable(self) -> Option<&'static str> {
        match self {
            Self::ClaudeCode => Some("CLAUDE_CONFIG_DIR"),
            Self::Codex => Some("CODEX_HOME"),
            Self::OpenCode => Some("XDG_DATA_HOME"),
            Self::Pi => Some("PI_CODING_AGENT_DIR"),
            Self::Gemini => Some("GEMINI_CLI_HOME"),
            Self::Antigravity => None,
        }
    }

    /// The protocol the agent is talked to over.
    pub(crate) fn protocol(self) -> Protocol {
        match self {
            Self::ClaudeCode => Protocol::Claude,
            Self::Codex => Protocol::Codex,
            Self::OpenCode | Self::Gemini | Self::Antigravity => Protocol::Acp,
            Self::Pi => Protocol::Pi,
        }
    }

    /// Whether the agent may carry dotori's own conversation, with dotori's tools as its only
    /// ones. Antigravity's terms forbid driving it from another agent's loop, and the rest are
    /// not set up for it.
    pub fn chats(self) -> bool {
        matches!(self, Self::ClaudeCode | Self::Codex | Self::Gemini)
    }
}

/// How dotori talks to a running agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Protocol {
    Acp,
    Claude,
    Codex,
    Pi,
}

impl Protocol {
    /// Whether an agent talked to this way takes more words while it works. The Agent Client
    /// Protocol leaves a second prompt during a turn to each agent, and some drop the turn for it.
    pub(crate) fn takes_words(self) -> bool {
        self != Self::Acp
    }
}

/// `words` as an agent at work reads them, which gives one final answer for all it was told.
pub(crate) fn while_working(words: &str) -> String {
    format!(
        "The main session says this while you work:\n\n{words}\n\nGo on with your task with this \
         in mind. Your final answer must still give your whole result."
    )
}

/// What a coding agent asks leave to do, as the agent words it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PermissionAsk {
    pub title: String,
    /// What sort of thing it does, such as `edit` or `execute`, when the agent says.
    pub kind: Option<String>,
    /// The input of the tool it would call, when the agent shows it.
    pub input: Option<Value>,
    /// The files it would touch.
    pub paths: Vec<String>,
}

/// Answers what an agent asks leave for.
pub(crate) trait Asker: Sync {
    fn allow(&self, ask: PermissionAsk) -> BoxFuture<'_, bool>;

    /// Hears what the agent does, as it starts doing it.
    fn step(&self, _step: Step) {}
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AllowAll;

#[cfg(test)]
impl Asker for AllowAll {
    fn allow(&self, _ask: PermissionAsk) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }
}

/// What a session is opened with.
pub(crate) struct Opening<'a> {
    /// The coding agent this session talks to.
    pub(crate) agent: CodingAgent,
    pub(crate) folder: &'a Path,
    pub(crate) mcp: Option<&'a McpAddress>,
    /// Whether the agent has `mcp` from its own settings, so the protocol does not name it.
    pub(crate) mcp_in_settings: bool,
    /// The folder for a job's result files, which the agent may write in without asking.
    pub(crate) outbox: Option<&'a Path>,
    /// The model the protocol is told, when the command line does not name it.
    pub(crate) model: Option<&'a str>,
    /// What dotori adds to the agent's own instructions, when the command line does not carry it.
    /// With `only` it replaces them.
    pub(crate) system: Option<&'a str>,
    /// The only tools the agent may use, in place of its own, answered over its protocol. An
    /// agent over the Agent Client Protocol reaches them at `mcp` instead.
    pub(crate) only: Option<&'a Arc<Server>>,
    /// The agent's own session id to resume when continuing a previous sub-session.
    pub(crate) resume: Option<&'a str>,
    /// Whether to switch the session into an autonomous permission mode when the agent offers one.
    pub(crate) auto_mode: bool,
    /// Whether the owner opted to skip tool permission prompts for this sub-session runner.
    pub(crate) skip_permissions: bool,
}

/// One part of a prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Text(String),
    /// A picture as base64 `data` of type `media_type`.
    Image {
        media_type: String,
        data: String,
    },
}

/// One session with an agent, over its own protocol.
pub(crate) enum Session {
    Acp(acp::Session),
    Claude(claude::Session),
    Codex(codex::Session),
    Pi(pi::Session),
}

impl Session {
    pub(crate) async fn open<L, W>(
        protocol: Protocol,
        wire: &mut Wire<L, W>,
        opening: &Opening<'_>,
        asker: &dyn Asker,
    ) -> Result<Self, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        Ok(match protocol {
            Protocol::Acp => Self::Acp(acp::Session::open(wire, opening, asker).await?),
            Protocol::Claude => Self::Claude(claude::Session::open(wire, opening).await?),
            Protocol::Codex => Self::Codex(codex::Session::open(wire, opening, asker).await?),
            Protocol::Pi => Self::Pi(pi::Session::open(opening)?),
        })
    }

    pub(crate) fn id(&self) -> Option<&str> {
        match self {
            Self::Acp(session) => session.id(),
            Self::Claude(session) => session.id(),
            Self::Codex(session) => session.id(),
            Self::Pi(_) => None,
        }
    }

    /// Sends `prompt` and gives the agent's last words once its turn ends, which are empty when
    /// it ended the turn without any. Each prompt starts with nothing heard.
    pub(crate) async fn prompt<L, W>(
        &mut self,
        wire: &mut Wire<L, W>,
        prompt: &[Piece],
        asker: &dyn Asker,
    ) -> Result<String, Ended>
    where
        L: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        match self {
            Self::Acp(session) => session.prompt(wire, prompt, asker).await,
            Self::Claude(session) => session.prompt(wire, prompt, asker).await,
            Self::Codex(session) => session.prompt(wire, prompt, asker).await,
            Self::Pi(session) => session.prompt(wire, prompt).await,
        }
    }
}

/// One brief handed to an agent, which may work on it for as long as it takes.
pub(crate) struct Job<'a> {
    pub(crate) opening: Opening<'a>,
    pub(crate) brief: String,
    pub(crate) asker: &'a dyn Asker,
    /// How long the agent may say nothing, with no tool of its own at work, before it is stuck.
    pub(crate) silence: Duration,
}

impl Job<'_> {
    /// Opens a session over `protocol` with the agent that reads `writer` and writes `reader`,
    /// hands it the brief, and gives its answer. A session that finished, got stuck or ran out of
    /// usage can be resumed, so its id comes along when the agent gave one. What is said to the
    /// job meanwhile comes from `inbox`, which also keeps the id for a run that is cut short.
    pub(crate) async fn run<R, W>(
        &self,
        protocol: Protocol,
        reader: R,
        writer: W,
        inbox: JobInbox,
    ) -> SubSessionReply
    where
        R: AsyncBufRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let agent = self.opening.agent.program();
        let mut wire = Wire::new(agent, reader, writer, protocol, Some(self.silence));
        let mut session = match Session::open(protocol, &mut wire, &self.opening, self.asker).await
        {
            Ok(session) => session,
            Err(ended) => return self.outcome(ended).into(),
        };
        wire.reached_through(inbox);
        if let Some(id) = session.id() {
            wire.keep_session(id);
        }
        let brief = [Piece::Text(self.brief.clone())];
        let answer = session.prompt(&mut wire, &brief, self.asker).await;
        let id = || session.id().map(str::to_owned);
        match answer {
            Ok(text) if text.is_empty() => {
                SubSessionOutcome::Failed(format!("{agent} gave no final answer")).into()
            }
            Ok(text) => SubSessionReply {
                outcome: SubSessionOutcome::Finished(text),
                session: id(),
                files: ResultFiles::default(),
                ran: None,
            },
            Err(ended) => SubSessionReply {
                session: matches!(ended, Ended::Stuck | Ended::Limited { .. })
                    .then(id)
                    .flatten(),
                outcome: self.outcome(ended),
                files: ResultFiles::default(),
                ran: None,
            },
        }
    }

    fn outcome(&self, ended: Ended) -> SubSessionOutcome {
        match ended {
            Ended::Failed(why) => SubSessionOutcome::Failed(why),
            Ended::NoModel(why) => SubSessionOutcome::NoModel(why),
            Ended::Limited { why, resets } => SubSessionOutcome::Limited { why, resets },
            Ended::Stuck => SubSessionOutcome::Failed(format!(
                "{} got stuck: it said nothing for {} minutes while no tool of its own ran, so \
                 dotori ended it. What it did until then stands",
                self.opening.agent.program(),
                self.silence.as_secs() / 60
            )),
        }
    }
}
