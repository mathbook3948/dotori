use std::fmt;
use std::path::PathBuf;

use dotori_connectors::agent::CodingAgent;
use dotori_connectors::llm::anthropic::DEFAULT_MODEL;
use dotori_connectors::llm::anthropic::DEFAULT_SUMMARY_MODEL;
use dotori_memory::LocalModel;
use serde::Deserialize;
use serde::Serialize;

use crate::character::Character;
use crate::language::Language;
use crate::words::words;

pub(crate) use forms::DiscordForm;
pub(crate) use forms::Form;
pub(crate) use forms::SlackForm;
pub(crate) use forms::TelegramForm;
pub(crate) use store::changes;
#[cfg(feature = "window")]
pub(crate) use store::format;
#[cfg(test)]
pub(crate) use store::kept_at;
pub(crate) use store::leave_only_own;
#[cfg(feature = "window")]
pub(crate) use store::leave_only_shared;
pub(crate) use store::let_go;
pub(crate) use store::take_own_of;
#[cfg(feature = "window")]
pub(crate) use store::time_shared;

/// The time a part gets when it is given its first value without the owner choosing it against
/// another PC's, such as the system's language or the value the part has by default. Any later
/// change comes after it.
pub(crate) const UNCHOSEN_MS: i64 = 1;
const CONNECTOR_TIME: &str = "connector:";
/// The settings part that keeps [`Settings::commands_ask`].
pub(crate) const COMMANDS_ASK: &str = "commands_ask";

/// Where the time the connector `name` last changed, was added or was taken away is kept, among
/// the parts' times. Every PC shares the connectors one by one, so each has a time of its own,
/// and a connector taken away keeps its time, so an older copy of it on another PC does not
/// bring it back.
pub(crate) fn connector_time(name: &str) -> String {
    format!("{CONNECTOR_TIME}{name}")
}

/// The connector a time kept under `key` belongs to, if it is a connector's.
pub(crate) fn connector_of_time(key: &str) -> Option<&str> {
    key.strip_prefix(CONNECTOR_TIME)
}

/// What time a saved part is kept with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Changed {
    /// Changed on this PC just now.
    Here,
    /// Taken from another PC, which changed it at this time in milliseconds since the Unix epoch.
    At(i64),
}

/// The name the Anthropic API key is kept under in the vault.
pub(crate) const ANTHROPIC_KEY: &str = "ANTHROPIC_API_KEY";
/// The name the OpenAI API key is kept under in the vault.
pub(crate) const OPENAI_KEY: &str = "OPENAI_API_KEY";
/// The name the Slack app token is kept under in the vault.
pub(crate) const SLACK_APP_KEY: &str = "SLACK_APP_TOKEN";
/// The name the Telegram bot token is kept under in the vault.
pub(crate) const TELEGRAM_KEY: &str = "TELEGRAM_BOT_TOKEN";
/// The name the Discord bot token is kept under in the vault.
pub(crate) const DISCORD_KEY: &str = "DISCORD_BOT_TOKEN";
/// The name the Slack bot token is kept under in the vault.
pub(crate) const SLACK_BOT_KEY: &str = "SLACK_BOT_TOKEN";
/// The name an OpenAI-compatible API key is kept under in the vault. The server is sent no key
/// while none is kept.
pub(crate) const MODEL_KEY: &str = "DOTORI_MODEL_API_KEY";
/// The name an embedding API key is kept under in the vault. The API is sent no key while none
/// is kept.
pub(crate) const EMBEDDING_KEY: &str = "DOTORI_EMBEDDING_API_KEY";
/// Whether the key kept under `name` may be missing, as the key of a server or an embedding API
/// that may take none.
pub(crate) fn optional_key(name: &str) -> bool {
    [MODEL_KEY, EMBEDDING_KEY].contains(&name)
}

/// The largest context window the settings window takes, in tokens.
pub(crate) const LARGEST_CONTEXT_WINDOW: u32 = 10_000_000;
/// The largest reply limit the settings window takes, in tokens.
pub(crate) const LARGEST_MAX_TOKENS: u32 = 1_000_000;

/// Why a model could not be built.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ModelError {
    /// The key kept under `name` is not in the vault. The owner can still give it in the
    /// settings window while dotori runs.
    MissingKey {
        name: String,
        what: &'static str,
    },
    /// The coding agent chosen to carry the conversation is not on this PC.
    NoAgent(RunnerKind),
    Other(String),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKey { what, .. } => {
                write!(f, "give your {what} in the settings window")
            }
            Self::NoAgent(kind) => write!(
                f,
                "{} carries the conversation, and it is not on this PC",
                kind.agent().program()
            ),
            Self::Other(message) => f.write_str(message),
        }
    }
}

/// What the owner sets in the settings window. The settings live in a SQLite file of their own,
/// one row per part, such as `model` or `slack`, which holds that part as JSON. A missing file
/// means every default. Keys never live there; each is kept in the vault under a name dotori
/// gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    /// The language dotori speaks, shared by every PC: `ko` or `en`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) language: Option<crate::language::Language>,
    #[serde(default)]
    pub(crate) model: ModelSettings,
    /// The kind of coding agent that carries the main conversation in place of the model, when
    /// the owner chose one. Every PC shares it, and each runs the agent of that kind it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) chat_agent: Option<RunnerKind>,
    /// Whether each command and file change of the main session waits for the owner's OK. Unless
    /// the owner turned this on, a judge reads them and only stops the ones that could do harm.
    /// Every PC shares it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) commands_ask: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) slack: Option<SlackSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) telegram: Option<TelegramSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) discord: Option<DiscordSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) browser: Option<BrowserSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sub_sessions: Option<SubSessionSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) memory: Option<MemorySettings>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) mcp: Vec<RelaySettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) peers: Option<PeerSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pc: Option<PcSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) window: Option<WindowSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) assistant: Option<AssistantSettings>,
    /// The apps on this PC that dotori acts on without asking. They stay with this PC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) desktop: Option<crate::desktop_apps::DesktopSettings>,
    /// The rules the owner wants the assistant to always keep, in the owner's own words, shared
    /// by every PC.
    #[serde(
        default,
        deserialize_with = "crate::instructions::from_json",
        skip_serializing_if = "String::is_empty"
    )]
    pub(crate) instructions: String,
}

/// What the owner calls the assistant and how its character is dressed. Without a character the
/// windows show dotori's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssistantSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) character: Option<Character>,
}

/// Refuses a name for the assistant or a PC longer than `longest` characters or holding a
/// control character, in words for the owner.
pub(crate) fn checked_name(typed: &str, longest: usize) -> Result<(), String> {
    if typed.chars().count() > longest {
        return Err((words().settings.name_too_long)(longest));
    }
    if typed.chars().any(char::is_control) {
        return Err(String::from(words().settings.name_control));
    }
    Ok(())
}

/// The name the assistant goes by when the owner gives none.
pub(crate) const ASSISTANT_NAME: &str = "Dotori";
/// The longest name the assistant may be given, in characters.
pub(crate) const ASSISTANT_NAME_LONGEST: usize = 20;

/// The most characters this PC's name takes.
pub(crate) const PC_NAME_LONGEST: usize = 20;

/// What the windows of every PC call this one. It stays with this PC and is not shared.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PcSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
}

impl AssistantSettings {
    /// The name the owner gave, or `dotori`.
    pub(crate) fn name_of(assistant: Option<&Self>) -> String {
        assistant
            .and_then(|assistant| assistant.name.as_deref())
            .map(|name| {
                name.chars()
                    .filter(|c| !c.is_control())
                    .take(ASSISTANT_NAME_LONGEST)
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| ASSISTANT_NAME.to_owned())
    }
}

/// How the windows look: a theme from DESIGN.md by name, and `light`, `dark` or `system` to follow
/// the system's look. Missing or unknown values keep the defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WindowSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) look: Option<String>,
}

/// Whether the owner's other PCs may reach this one, and whether a browser may. With the part,
/// this PC listens for the other PCs on every address at the usual port, unless it is `off`. With
/// `web`, browsers get dotori's page at that port.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PeerSettings {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) off: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) web: bool,
}

/// One server of a connector that relays several under one sign-in, by the name its tools carry
/// after the connector's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RelayPart {
    pub(crate) name: String,
    pub(crate) url: String,
}

/// An MCP server made elsewhere that dotori relays, reached at `url`, started as `command`, or
/// made of `parts`, each its own server under one sign-in.
/// When the owner gave it a token, `token_name` is where the vault keeps it: a name made for this
/// connector alone, so two connectors that once had the same name never share it. When the
/// owner signed in to it, `login` is where the vault keeps that OAuth login, and `client_id` is a
/// client the owner registered for dotori with a server that takes no other, `client_secret_name`
/// is where the vault keeps that client's secret, and `scope` is what to ask the sign-in for.
/// `ask` says which calls to its tools wait for the owner's OK.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RelaySettings {
    pub(crate) name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) parts: Vec<RelayPart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) args: Vec<String>,
    #[serde(default, skip_serializing_if = "Ask::never")]
    pub(crate) ask: Ask,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) token_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) login: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) client_secret_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) scope: Option<String>,
}

/// Which calls to a connector's tools wait for the owner's OK: none, those that change things,
/// or every one. Under `Auto` a judge reads each call that changes things and stops the ones that
/// could do harm. A connector's own word that a tool only reads counts only under `Auto` and
/// `Changes`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Ask {
    Auto,
    #[default]
    Never,
    Changes,
    Every,
}

impl Ask {
    /// The choices in the order the settings window shows them.
    pub(crate) const ALL: [Self; 4] = [Self::Auto, Self::Never, Self::Changes, Self::Every];

    /// Whether nothing stands before a call.
    pub(crate) fn never(&self) -> bool {
        *self == Self::Never
    }

    /// The id a window on another device names this choice by.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Never => "never",
            Self::Changes => "changes",
            Self::Every => "every",
        }
    }

    /// The choice in the owner's words.
    pub(crate) fn word(self) -> &'static str {
        let said = &words().settings;
        match self {
            Self::Auto => said.connector_ask_auto,
            Self::Never => said.connector_ask_never,
            Self::Changes => said.connector_ask_changes,
            Self::Every => said.connector_ask_every,
        }
    }
}

impl RelaySettings {
    /// The servers this connector relays and the name each goes by: its own name, or for a
    /// connector with parts the connector's and the part's joined.
    pub(crate) fn servers(&self) -> Vec<(String, Option<&str>)> {
        if self.parts.is_empty() {
            vec![(self.name.clone(), self.url.as_deref())]
        } else {
            self.parts
                .iter()
                .map(|part| {
                    (
                        format!("{}_{}", self.name, part.name),
                        Some(part.url.as_str()),
                    )
                })
                .collect()
        }
    }

    /// Whether every PC the owner links shares this connector. One started as a program, or
    /// reached at an address on this PC, means something only here, so it stays here.
    pub(crate) fn shared(&self) -> bool {
        self.command.is_none() && self.addresses().iter().all(|address| !on_this_pc(address))
    }

    /// Where the vault keeps what this connector holds: its token, its login and its client's
    /// secret.
    pub(crate) fn vault_names(&self) -> impl Iterator<Item = &str> {
        [
            self.token_name.as_deref(),
            self.login.as_deref(),
            self.client_secret_name.as_deref(),
        ]
        .into_iter()
        .flatten()
    }

    /// Every address this connector's one sign-in covers.
    pub(crate) fn addresses(&self) -> Vec<&str> {
        self.servers()
            .into_iter()
            .filter_map(|(_, url)| url)
            .collect()
    }

    /// The environment variable a server started as a command gets its token in.
    pub(crate) fn variable(&self) -> String {
        format!("{}_TOKEN", self.name.to_ascii_uppercase().replace('-', "_"))
    }
}

fn on_this_pc(address: &str) -> bool {
    let Some(host) = dotori_mcp::fetch::Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
    else {
        return true;
    };
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| {
            let ip = ip.to_canonical();
            ip.is_loopback() || ip.is_unspecified()
        })
}

/// The Telegram channel: the owner's numeric user id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TelegramSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) owner: Option<i64>,
}

/// The Discord channel: the owner's Discord user id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiscordSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) owner: Option<String>,
}

/// Which tools wait for the owner's OK, and which a judge reads first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    tools: Vec<String>,
    changes: Vec<String>,
    every: Vec<String>,
    judged_tools: Vec<String>,
    judged: Vec<String>,
}

impl Asked {
    /// Makes `tool` always wait for the owner, whatever the settings say.
    pub(crate) fn always(&mut self, tool: &str) {
        if !self.tools.iter().any(|asked| asked == tool) {
            self.tools.push(tool.to_owned());
        }
    }

    /// Makes a judge read every call to `tool` that does not wait for the owner.
    pub(crate) fn judge(&mut self, tool: &str) {
        if !self.judged_tools.iter().any(|judged| judged == tool) {
            self.judged_tools.push(tool.to_owned());
        }
    }

    /// Whether a judge reads a call to `tool` before it runs: a tool it always reads, and one
    /// that does more than read on a server left to it.
    pub(crate) fn judges(&self, tool: &str, only_reads: bool) -> bool {
        self.judged_tools.iter().any(|judged| judged == tool)
            || !only_reads
                && self
                    .judged
                    .iter()
                    .any(|server| tool.starts_with(server.as_str()))
    }

    /// Adds a server prefix under `ask` to this policy (`Ask::Never` leaves it unguarded;
    /// script connector callers clamp `Ask::Never` before calling).
    pub(crate) fn add_prefix(&mut self, ask: Ask, prefix: String) {
        let list = match ask {
            Ask::Auto => &mut self.judged,
            Ask::Changes => &mut self.changes,
            Ask::Every => &mut self.every,
            Ask::Never => return,
        };
        if !list.iter().any(|existing| existing == &prefix) {
            list.push(prefix);
        }
    }

    /// Combines two policies conservatively so tools are never temporarily unguarded during swaps.
    pub(crate) fn union(&self, other: &Self) -> Self {
        let merge = |a: &[String], b: &[String]| {
            let mut out = a.to_vec();
            for item in b {
                if !out.contains(item) {
                    out.push(item.clone());
                }
            }
            out
        };
        Self {
            tools: merge(&self.tools, &other.tools),
            changes: merge(&self.changes, &other.changes),
            every: merge(&self.every, &other.every),
            judged_tools: merge(&self.judged_tools, &other.judged_tools),
            judged: merge(&self.judged, &other.judged),
        }
    }

    /// Whether a call to `tool` waits for the owner. A server that asks about changes lets
    /// through the tools that `only_reads`; a server that asks every time and a tool that always
    /// waits let none through.
    pub(crate) fn needs(&self, tool: &str, only_reads: bool) -> bool {
        let of = |servers: &[String]| {
            servers
                .iter()
                .any(|server| tool.starts_with(server.as_str()))
        };
        self.tools.iter().any(|asked| asked == tool)
            || of(&self.every)
            || !only_reads && of(&self.changes)
    }
}

/// How memory is searched. Without embeddings it matches words only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MemorySettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) embeddings: Option<EmbeddingSettings>,
}

/// An embedding API in the OpenAI `/embeddings` shape, such as OpenAI's or a local Ollama.
/// Every recorded message is sent to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmbeddingSettings {
    pub(crate) base_url: String,
    pub(crate) model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) dimensions: Option<u32>,
}

/// One way to run a sub-session. The main session names it by `id`, a UUIDv7 this PC gave it
/// when it was registered, which stays as the label changes and tells it apart from every other
/// PC's providers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProviderSettings {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) kind: RunnerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) command: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) model: Option<String>,
    /// The name of the account folder under the dotori home's `accounts` that this provider
    /// signs in with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) account: Option<String>,
    /// Whether this runner skips tool permission prompts during sub-sessions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) skip_permissions: bool,
}

/// What runs sub-sessions. `providers` are the ones the owner registered.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SubSessionSettings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) providers: Vec<ProviderSettings>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RunnerKind {
    ClaudeCode,
    Codex,
    #[serde(rename = "opencode")]
    OpenCode,
    Pi,
    Gemini,
    Antigravity,
}

impl RunnerKind {
    /// Every kind by name from A to Z, the order the settings window offers them in.
    pub(crate) const ALL: [Self; 6] = [
        Self::Antigravity,
        Self::ClaudeCode,
        Self::Codex,
        Self::Gemini,
        Self::OpenCode,
        Self::Pi,
    ];

    /// The word the settings keep the kind under.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Pi => "pi",
            Self::Gemini => "gemini",
            Self::Antigravity => "antigravity",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        let words = &words().settings;
        match self {
            Self::ClaudeCode => words.claude_code,
            Self::Codex => words.codex,
            Self::OpenCode => words.opencode,
            Self::Pi => words.pi,
            Self::Gemini => words.gemini,
            Self::Antigravity => words.antigravity,
        }
    }

    /// What it runs, in one line.
    pub(crate) fn about(self) -> &'static str {
        let words = &words().settings;
        match self {
            Self::ClaudeCode => words.runner_about_claude,
            Self::Codex => words.runner_about_codex,
            Self::OpenCode => words.runner_about_opencode,
            Self::Pi => words.runner_about_pi,
            Self::Gemini => words.runner_about_gemini,
            Self::Antigravity => words.runner_about_antigravity,
        }
    }

    pub(crate) fn default_label(self) -> String {
        self.name().to_owned()
    }

    /// The coding agent this kind of provider runs.
    pub(crate) fn agent(self) -> CodingAgent {
        match self {
            Self::ClaudeCode => CodingAgent::ClaudeCode,
            Self::Codex => CodingAgent::Codex,
            Self::OpenCode => CodingAgent::OpenCode,
            Self::Pi => CodingAgent::Pi,
            Self::Gemini => CodingAgent::Gemini,
            Self::Antigravity => CodingAgent::Antigravity,
        }
    }

    /// Whether dotori signs this agent in and keeps accounts of it. The others sign in with their
    /// own tools.
    pub(crate) fn has_accounts(self) -> bool {
        matches!(self, Self::ClaudeCode | Self::Codex)
    }

    /// Whether this agent asks for permission during a sub-session, so the owner may opt to skip
    /// those prompts. Pi never asks.
    pub(crate) fn asks_permissions(self) -> bool {
        self != Self::Pi
    }
}

impl SubSessionSettings {
    /// The providers the owner registered. Without one, no sub-session can run.
    pub(crate) fn effective(&self) -> Vec<ProviderSettings> {
        self.providers.clone()
    }
}

/// Which browser the browser tools drive. Without a path a Chrome or Edge already on this computer
/// is used, and dotori downloads its own Chrome for Testing when neither is there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrowserSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) path: Option<PathBuf>,
}

/// Slack is on when this part is kept and names the owner. The owner is a Slack user
/// id, such as `U012AB3CD`, and nobody else is heard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SlackSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) owner: Option<String>,
}

/// The models dotori talks to. `model` replies in the conversation. `summary_model` does the
/// work behind it, such as summaries, memory and site skills: Claude Haiku on Anthropic, and the
/// same model as the chat on the others, while it names none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum ModelSettings {
    Anthropic {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_tokens: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_window: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_context_window: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_model: Option<String>,
    },
    Openai {
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base_url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_tokens: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_window: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_context_window: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_model: Option<String>,
    },
    OpenaiCompatible {
        base_url: String,
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_tokens: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_window: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_context_window: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary_model: Option<String>,
    },
}

impl ModelSettings {
    pub(crate) fn provider(&self) -> Provider {
        match self {
            Self::Anthropic { .. } => Provider::Anthropic,
            Self::Openai { .. } => Provider::Openai,
            Self::OpenaiCompatible { .. } => Provider::OpenaiCompatible,
        }
    }

    /// The id of the model that replies in the conversation.
    pub(crate) fn chat_model(&self) -> &str {
        match self {
            Self::Anthropic { model, .. } => model.as_deref().unwrap_or(DEFAULT_MODEL),
            Self::Openai { model, .. } | Self::OpenaiCompatible { model, .. } => model,
        }
    }

    /// The id of the model that does the work behind the conversation.
    pub(crate) fn summary_model(&self) -> &str {
        match self {
            Self::Anthropic { summary_model, .. } => {
                summary_model.as_deref().unwrap_or(DEFAULT_SUMMARY_MODEL)
            }
            Self::Openai { summary_model, .. } | Self::OpenaiCompatible { summary_model, .. } => {
                summary_model.as_deref().unwrap_or(self.chat_model())
            }
        }
    }

    /// The context window set for the chat model, in tokens.
    pub(crate) fn context_window(&self) -> Option<u32> {
        match self {
            Self::Anthropic { context_window, .. }
            | Self::Openai { context_window, .. }
            | Self::OpenaiCompatible { context_window, .. } => *context_window,
        }
    }

    /// The context window set for the summary model, in tokens.
    pub(crate) fn summary_context_window(&self) -> Option<u32> {
        match self {
            Self::Anthropic {
                summary_context_window,
                ..
            }
            | Self::Openai {
                summary_context_window,
                ..
            }
            | Self::OpenaiCompatible {
                summary_context_window,
                ..
            } => *summary_context_window,
        }
    }
}

/// Who serves the main session's model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Provider {
    #[default]
    Anthropic,
    Openai,
    OpenaiCompatible,
}

impl Provider {
    /// Every provider, in the order the settings window offers them.
    pub(crate) const ALL: [Self; 3] = [Self::Anthropic, Self::Openai, Self::OpenaiCompatible];

    /// Where this provider sits in [`Self::ALL`].
    pub(crate) fn place(self) -> usize {
        Self::ALL
            .iter()
            .position(|provider| *provider == self)
            .unwrap_or_default()
    }

    /// The name its API key is kept under in the vault.
    pub(crate) fn key_name(self) -> &'static str {
        match self {
            Self::Anthropic => ANTHROPIC_KEY,
            Self::Openai => OPENAI_KEY,
            Self::OpenaiCompatible => MODEL_KEY,
        }
    }

    /// How its API keys start, or `None` when a server may do without one.
    pub(crate) fn key_example(self) -> Option<&'static str> {
        match self {
            Self::Anthropic => Some("sk-ant-…"),
            Self::Openai => Some("sk-…"),
            Self::OpenaiCompatible => None,
        }
    }

    /// Whether the user names the address, which the other providers know.
    pub(crate) fn needs_address(self) -> bool {
        self == Self::OpenaiCompatible
    }

    /// Whether its models can be listed only with a key.
    pub(crate) fn needs_key(self) -> bool {
        self != Self::OpenaiCompatible
    }

    /// Whether dotori knows its models and picks one when the settings name none.
    pub(crate) fn knows_models(self) -> bool {
        self == Self::Anthropic
    }
}

impl Default for ModelSettings {
    fn default() -> Self {
        Self::Anthropic {
            model: None,
            base_url: None,
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        }
    }
}

impl Settings {
    /// The `peers` part while it lets the others reach this PC.
    pub(crate) fn reachable(&self) -> Option<&PeerSettings> {
        self.peers.as_ref().filter(|peers| !peers.off)
    }

    /// Whether browsers may open dotori's page on this PC.
    pub(crate) fn opens_to_browsers(&self) -> bool {
        self.peers.as_ref().is_some_and(|peers| peers.web)
    }
}

/// The model memory search runs on this PC for `language`.
pub(crate) fn local_model(language: Language) -> LocalModel {
    match language {
        Language::Korean => LocalModel::Korean,
        Language::English => LocalModel::English,
    }
}

/// A new provider's id.
pub(crate) fn new_provider_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

pub(crate) mod choices;
mod configs;
pub(crate) mod devices;
mod drafts;
mod forms;
pub(crate) mod messenger;
pub(crate) mod pages;
pub(crate) mod served;
mod store;

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
