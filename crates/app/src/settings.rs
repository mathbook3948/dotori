use std::collections::BTreeMap;
use std::fmt;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_connectors::channel::card::Cards;
use dotori_connectors::channel::discord::DiscordChannel;
use dotori_connectors::channel::discord::DiscordConfig;
use dotori_connectors::channel::slack::SlackChannel;
use dotori_connectors::channel::slack::SlackConfig;
use dotori_connectors::channel::telegram::TelegramChannel;
use dotori_connectors::channel::telegram::TelegramConfig;
use dotori_connectors::llm::DEFAULT_SYSTEM;
use dotori_connectors::llm::FALLBACK_LANGUAGE;
use dotori_connectors::llm::anthropic::Anthropic;
use dotori_connectors::llm::anthropic::AnthropicConfig;
use dotori_connectors::llm::anthropic::DEFAULT_MAX_TOKENS;
use dotori_connectors::llm::anthropic::DEFAULT_MODEL;
use dotori_connectors::llm::anthropic::DEFAULT_SUMMARY_MODEL;
use dotori_connectors::llm::openai::OpenAi;
use dotori_connectors::llm::openai::OpenAiConfig;
use dotori_connectors::llm::openai_compatible::OpenAiCompatible;
use dotori_connectors::llm::openai_compatible::OpenAiCompatibleConfig;
use dotori_core::llm::Model;
use dotori_mcp::oauth::Store;
use dotori_mcp::relay::Auth;
use dotori_mcp::relay::GivenToken;
use dotori_mcp::relay::Login;
use dotori_mcp::relay::Reach;
use dotori_mcp::relay::RelayConfig;
use dotori_memory::Embedding;
use dotori_memory::EmbeddingConfig;
use dotori_memory::LocalModel;
use dotori_secret::Secret;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::TransactionBehavior;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;

use crate::character::Character;
use crate::language::Language;
use crate::split_model::Split;
use crate::words::words;
use dotori_connectors::versioned;
use dotori_connectors::versioned::bump;
use dotori_connectors::versioned::immediate;

const VERSION: i64 = 1;
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS parts (\
    name TEXT PRIMARY KEY, \
    value TEXT NOT NULL\
);\
CREATE TABLE IF NOT EXISTS part_times (\
    name TEXT PRIMARY KEY, \
    changed_ms INTEGER NOT NULL\
);\
CREATE TABLE IF NOT EXISTS meta (\
    key TEXT PRIMARY KEY, \
    value INTEGER NOT NULL\
);";

/// The time a part gets when it is given its first value without the owner choosing it against
/// another PC's, such as the system's language or the value the part has by default. Any later
/// change comes after it.
pub(crate) const UNCHOSEN_MS: i64 = 1;
const LANGUAGE: &str = "language";
const CONNECTORS: &str = "mcp";
const CONNECTOR_TIME: &str = "connector:";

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
    Other(String),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingKey { what, .. } => {
                write!(f, "give your {what} in the settings window")
            }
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

/// Whether the owner's other PCs may reach this one. With the part, this PC listens on every
/// address at the usual port, unless it is `off`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PeerSettings {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) off: bool,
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
/// is where the vault keeps that client's secret, and `scope` is what to ask the sign-in for. When
/// it `ask`s, every call to its tools waits for the owner's OK.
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) ask: bool,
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

/// Which tools wait for the owner's OK.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    tools: Vec<String>,
    servers: Vec<String>,
}

impl Asked {
    /// Makes `tool` always wait for the owner, whatever the settings say.
    pub(crate) fn always(&mut self, tool: &str) {
        if !self.tools.iter().any(|asked| asked == tool) {
            self.tools.push(tool.to_owned());
        }
    }

    /// Whether a call to `tool` waits for the owner. A server that asks lets through the tools
    /// that `only_reads`, but a tool that always waits does so all the same.
    pub(crate) fn needs(&self, tool: &str, only_reads: bool) -> bool {
        self.tools.iter().any(|asked| asked == tool)
            || !only_reads
                && self
                    .servers
                    .iter()
                    .any(|server| tool.starts_with(server.as_str()))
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
}

impl RunnerKind {
    pub(crate) fn default_label(self) -> String {
        let words = &words().settings;
        match self {
            Self::ClaudeCode => words.claude_code.to_owned(),
            Self::Codex => words.codex.to_owned(),
            Self::OpenCode => words.opencode.to_owned(),
            Self::Pi => words.pi.to_owned(),
        }
    }

    /// Whether dotori signs this agent in and keeps accounts of it. OpenCode and Pi sign in with
    /// their own tools.
    pub(crate) fn has_accounts(self) -> bool {
        matches!(self, Self::ClaudeCode | Self::Codex)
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

    /// Whether the settings name how hard its model thinks.
    pub(crate) fn has_effort(self) -> bool {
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
            effort: None,
            summary_model: None,
        }
    }
}

/// The Slack part of the settings window, each field already trimmed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SlackForm {
    pub(crate) on: bool,
    pub(crate) owner: Option<String>,
}

impl SlackForm {
    pub(crate) fn of(slack: Option<&SlackSettings>) -> Self {
        match slack {
            Some(slack) => Self {
                on: true,
                owner: slack.owner.clone(),
            },
            None => Self::default(),
        }
    }

    /// The Slack part this form asks for, or `None` when Slack is off.
    pub(crate) fn settings(&self) -> Result<Option<SlackSettings>, String> {
        if !self.on {
            return Ok(None);
        }
        let owner = self
            .owner
            .as_deref()
            .map(str::to_ascii_uppercase)
            .ok_or_else(|| {
                let said = &words().settings;
                (said.channel_missing)("Slack", &[said.missing_member_id])
            })?;
        if !(owner.starts_with('U') || owner.starts_with('W'))
            || owner.len() < 3
            || !owner
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Err(String::from(words().settings.slack_owner_shape));
        }
        Ok(Some(SlackSettings { owner: Some(owner) }))
    }
}

/// The Telegram part of the settings window, each field already trimmed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TelegramForm {
    pub(crate) on: bool,
    pub(crate) owner: Option<String>,
}

impl TelegramForm {
    pub(crate) fn of(telegram: Option<&TelegramSettings>) -> Self {
        match telegram {
            Some(telegram) => Self {
                on: true,
                owner: telegram.owner.map(|owner| owner.to_string()),
            },
            None => Self::default(),
        }
    }

    /// The Telegram part this form asks for, or `None` when Telegram is off.
    pub(crate) fn settings(&self) -> Result<Option<TelegramSettings>, String> {
        if !self.on {
            return Ok(None);
        }
        let owner = self
            .owner
            .as_deref()
            .ok_or_else(|| {
                let said = &words().settings;
                (said.channel_missing)("Telegram", &[said.missing_user_id])
            })?
            .parse::<i64>()
            .ok()
            .filter(|owner| *owner > 0)
            .ok_or(words().settings.telegram_owner_shape)?;
        Ok(Some(TelegramSettings { owner: Some(owner) }))
    }
}

/// The Discord part of the settings window, each field already trimmed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DiscordForm {
    pub(crate) on: bool,
    pub(crate) owner: Option<String>,
}

impl DiscordForm {
    pub(crate) fn of(discord: Option<&DiscordSettings>) -> Self {
        match discord {
            Some(discord) => Self {
                on: true,
                owner: discord.owner.clone(),
            },
            None => Self::default(),
        }
    }

    /// The Discord part this form asks for, or `None` when Discord is off.
    pub(crate) fn settings(&self) -> Result<Option<DiscordSettings>, String> {
        if !self.on {
            return Ok(None);
        }
        let owner = self.owner.as_deref().ok_or_else(|| {
            let said = &words().settings;
            (said.channel_missing)("Discord", &[said.missing_user_id])
        })?;
        if !discord_id(owner) {
            return Err(String::from(words().settings.discord_owner_shape));
        }
        Ok(Some(DiscordSettings {
            owner: Some(owner.to_owned()),
        }))
    }
}

fn discord_id(id: &str) -> bool {
    (15..=21).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// What the settings window holds, each field already trimmed. A blank field means the default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) provider: Provider,
    pub(crate) model: Option<String>,
    pub(crate) summary_model: Option<String>,
    pub(crate) base_url: Option<String>,
    pub(crate) max_tokens: Option<u32>,
    pub(crate) context_window: Option<u32>,
    pub(crate) effort: Option<String>,
}

impl Form {
    pub(crate) fn of(settings: &ModelSettings) -> Self {
        match settings.clone() {
            ModelSettings::Anthropic {
                model,
                base_url,
                max_tokens,
                context_window,
                effort,
                summary_model,
            } => Self {
                provider: Provider::Anthropic,
                model,
                summary_model,
                base_url,
                max_tokens,
                context_window,
                effort,
            },
            ModelSettings::Openai {
                model,
                base_url,
                max_tokens,
                context_window,
                summary_model,
            } => Self {
                provider: Provider::Openai,
                model: Some(model),
                summary_model,
                base_url,
                max_tokens,
                context_window,
                effort: None,
            },
            ModelSettings::OpenaiCompatible {
                base_url,
                model,
                max_tokens,
                context_window,
                summary_model,
            } => Self {
                provider: Provider::OpenaiCompatible,
                model: Some(model),
                summary_model,
                base_url: Some(base_url),
                max_tokens,
                context_window,
                effort: None,
            },
        }
    }

    /// Whether the reply limit, or the one Anthropic applies when none is named, is larger than
    /// the context window.
    pub(crate) fn reply_exceeds_window(&self) -> bool {
        let reply = self
            .max_tokens
            .or((self.provider == Provider::Anthropic).then_some(DEFAULT_MAX_TOKENS));
        matches!((reply, self.context_window), (Some(reply), Some(window)) if reply > window)
    }

    /// The settings this form describes. A reply limit equal to the one Anthropic applies anyway
    /// is not kept.
    pub(crate) fn settings(self) -> Result<ModelSettings, String> {
        match self.provider {
            Provider::Anthropic => Ok(ModelSettings::Anthropic {
                model: self.model,
                base_url: self.base_url,
                max_tokens: self
                    .max_tokens
                    .filter(|tokens| *tokens != DEFAULT_MAX_TOKENS),
                context_window: self.context_window,
                effort: self.effort,
                summary_model: self.summary_model,
            }),
            Provider::Openai => match self.model {
                Some(model) => Ok(ModelSettings::Openai {
                    model,
                    base_url: self.base_url,
                    max_tokens: self.max_tokens,
                    context_window: self.context_window,
                    summary_model: self.summary_model,
                }),
                None => Err(String::from(words().settings.openai_needs_model)),
            },
            Provider::OpenaiCompatible => match (self.base_url, self.model) {
                (Some(base_url), Some(model)) => Ok(ModelSettings::OpenaiCompatible {
                    base_url,
                    model,
                    max_tokens: self.max_tokens,
                    context_window: self.context_window,
                    summary_model: self.summary_model,
                }),
                _ => Err(String::from(words().settings.openai_needs_address)),
            },
        }
    }
}

impl Settings {
    /// The `peers` part while it lets the others reach this PC.
    pub(crate) fn reachable(&self) -> Option<&PeerSettings> {
        self.peers.as_ref().filter(|peers| !peers.off)
    }

    /// The settings kept at `path`. Without the file, every default.
    pub(crate) fn load(path: &Path) -> Result<Self, String> {
        Ok(Self::load_timed(path)?.0)
    }

    /// The settings kept at `path` with the time each part last changed, in milliseconds since
    /// the Unix epoch, both read as of one moment. A part never changed has no time.
    pub(crate) fn load_timed(path: &Path) -> Result<(Self, BTreeMap<String, i64>), String> {
        if !path.exists() {
            return Ok((Self::default(), BTreeMap::new()));
        }
        with(path, Use::Reading, |connection| {
            let snapshot = connection
                .unchecked_transaction()
                .map_err(|error| error.to_string())?;
            read_timed(&snapshot)
        })
    }

    /// Takes parts from another PC into the settings at `path`, deciding and keeping them in one
    /// write that keeps every other writer out, so a change saved here meanwhile is never lost.
    /// `choose` gets the settings with each part's time as they stand and changes the parts it
    /// takes, naming each with the time the other PC changed it. It may also change the times of
    /// the connectors it takes, which are kept as it leaves them. Says whether any was taken.
    pub(crate) fn take_parts(
        path: &Path,
        choose: impl FnOnce(&mut Self, &mut BTreeMap<String, i64>) -> Vec<(&'static str, i64)>,
    ) -> Result<bool, String> {
        with(path, Use::Writing, |connection| {
            let held = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|error| error.to_string())?;
            let (mut settings, before) = read_timed(&held)?;
            let mut times = before.clone();
            let taken = choose(&mut settings, &mut times);
            let fresh = settings.parts()?;
            let mut changed = 0;
            for (name, time) in &taken {
                changed += put(&held, name, fresh.get(*name), Changed::At(*time))
                    .map_err(|error| error.to_string())?;
            }
            for (key, time) in &times {
                if connector_of_time(key).is_some() && before.get(key) != Some(time) {
                    changed += keep_time(&held, key, *time).map_err(|error| error.to_string())?;
                }
            }
            if changed == 0 {
                return Ok(false);
            }
            bump(&held)
                .and_then(|()| held.commit())
                .map_err(|error| error.to_string())?;
            Ok(true)
        })
    }

    /// Changes the settings at `path` as `change` says and keeps the part `name`, reading and
    /// keeping it in one write that keeps every other writer out, so a change another process
    /// saved meanwhile is never lost. Gives what `change` gave.
    pub(crate) fn change_part<T>(
        path: &Path,
        name: &str,
        change: impl FnOnce(&mut Self) -> T,
    ) -> Result<T, String> {
        with(path, Use::Writing, |connection| {
            let held = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|error| error.to_string())?;
            let (mut settings, _) = read_timed(&held)?;
            let changed = change(&mut settings);
            let fresh = settings.parts()?;
            if put(&held, name, fresh.get(name), Changed::Here)
                .map_err(|error| error.to_string())?
                > 0
            {
                bump(&held).map_err(|error| error.to_string())?;
            }
            held.commit().map_err(|error| error.to_string())?;
            Ok(changed)
        })
    }

    /// Keeps every part of these settings at `path`, in place of what was there.
    #[cfg(test)]
    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let fresh = self.parts()?;
        write(path, |connection| {
            let mut names: Vec<String> = connection
                .prepare("SELECT name FROM parts")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            names.extend(fresh.keys().cloned());
            names.sort();
            names.dedup();
            let mut changed = 0;
            for name in &names {
                changed += put(connection, name, fresh.get(name), Changed::Here)?;
            }
            Ok(changed)
        })
    }

    /// Keeps only the parts named in `parts` from these settings at `path`, leaving the others
    /// as they are. A part these settings leave out is taken away. Each part that changes is
    /// kept with the time it changed, in the same write as its value.
    pub(crate) fn save_parts(&self, path: &Path, parts: &[&str]) -> Result<(), String> {
        let fresh = self.parts()?;
        write(path, |connection| {
            let mut changed = 0;
            for name in parts {
                changed += put(connection, name, fresh.get(*name), Changed::Here)?;
            }
            Ok(changed)
        })
    }

    fn parts(&self) -> Result<Map<String, Value>, String> {
        match serde_json::to_value(self).map_err(|error| error.to_string())? {
            Value::Object(parts) => Ok(parts),
            _ => Err(String::from("the settings are not made of parts")),
        }
    }

    /// Builds the main session's model, reading keys through `key`. While the summary model is
    /// not the chat model, the work behind the conversation goes to a second model.
    pub(crate) fn model(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Arc<dyn Model>, ModelError> {
        let system = self.named(DEFAULT_SYSTEM);
        let chat = self.model_named(self.model.chat_model(), &system, &key)?;
        if self.model.summary_model() == self.model.chat_model() {
            return Ok(chat);
        }
        let summary = self.model_named(self.model.summary_model(), &system, &key)?;
        Ok(Arc::new(Split::new(chat, summary)))
    }

    fn named(&self, system: &str) -> String {
        let name = AssistantSettings::name_of(self.assistant.as_ref());
        let language = crate::language::current().english_name();
        system
            .replacen("You are dotori,", &format!("You are {name},"), 1)
            .replacen(
                FALLBACK_LANGUAGE,
                &format!("When nothing shows it, write in {language}."),
                1,
            )
    }

    fn model_named(
        &self,
        id: &str,
        system: &str,
        key: &impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Arc<dyn Model>, ModelError> {
        match &self.model {
            ModelSettings::Anthropic {
                base_url,
                max_tokens,
                context_window,
                effort,
                ..
            } => {
                let api_key = key(ANTHROPIC_KEY).ok_or_else(|| ModelError::MissingKey {
                    name: ANTHROPIC_KEY.to_owned(),
                    what: "Anthropic API key",
                })?;
                let mut config = AnthropicConfig::new(api_key);
                id.clone_into(&mut config.model);
                if let Some(base_url) = base_url {
                    config.base_url.clone_from(base_url);
                }
                if let Some(max_tokens) = max_tokens {
                    config.max_tokens = *max_tokens;
                }
                config.context_window = *context_window;
                config.effort.clone_from(effort);
                config.system = system.to_owned();
                Ok(Arc::new(
                    Anthropic::new(config).map_err(|error| ModelError::Other(error.to_string()))?,
                ))
            }
            ModelSettings::Openai {
                base_url,
                max_tokens,
                context_window,
                ..
            } => {
                let api_key = key(OPENAI_KEY).ok_or_else(|| ModelError::MissingKey {
                    name: OPENAI_KEY.to_owned(),
                    what: "OpenAI API key",
                })?;
                let mut config = OpenAiConfig::new(api_key, id.to_owned());
                if let Some(base_url) = base_url {
                    config.base_url.clone_from(base_url);
                }
                config.max_tokens = *max_tokens;
                config.context_window = *context_window;
                config.system = system.to_owned();
                Ok(Arc::new(
                    OpenAi::new(config).map_err(|error| ModelError::Other(error.to_string()))?,
                ))
            }
            ModelSettings::OpenaiCompatible {
                base_url,
                max_tokens,
                context_window,
                ..
            } => {
                let mut config = OpenAiCompatibleConfig::new(base_url.clone(), id.to_owned());
                config.api_key = key(MODEL_KEY);
                config.max_tokens = *max_tokens;
                config.context_window = *context_window;
                config.system = system.to_owned();
                Ok(Arc::new(
                    OpenAiCompatible::new(config)
                        .map_err(|error| ModelError::Other(error.to_string()))?,
                ))
            }
        }
    }
}

impl Settings {
    /// The embedding API memory search uses, reading its key through `key`.
    pub(crate) fn embedding(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Option<EmbeddingConfig>, String> {
        let Some(chosen) = self
            .memory
            .as_ref()
            .and_then(|memory| memory.embeddings.as_ref())
        else {
            return Ok(None);
        };
        Ok(Some(EmbeddingConfig {
            base_url: chosen.base_url.clone(),
            model: chosen.model.clone(),
            api_key: key(EMBEDDING_KEY),
            dimensions: chosen.dimensions,
        }))
    }

    /// What memory search embeds with: the embedding API the settings name, or else the model
    /// for `language` on this PC, kept in `models`.
    pub(crate) fn search_embedding(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
        language: Language,
        models: PathBuf,
    ) -> Result<Embedding, String> {
        Ok(match self.embedding(key)? {
            Some(config) => Embedding::Api(config),
            None => Embedding::Local {
                model: local_model(language),
                models,
            },
        })
    }

    /// The names the tokens of the servers only the main session reaches go by, in the vault
    /// and as variables, which coding agents must not see.
    pub(crate) fn guarded_secrets(&self) -> Vec<String> {
        token_names(self.mcp.iter().filter(|server| server.ask))
    }

    /// Every name a secret is kept under for these settings, used now or not.
    pub(crate) fn secret_names(&self) -> Vec<String> {
        let mut names = [
            MODEL_KEY,
            EMBEDDING_KEY,
            ANTHROPIC_KEY,
            OPENAI_KEY,
            SLACK_APP_KEY,
            SLACK_BOT_KEY,
            TELEGRAM_KEY,
            DISCORD_KEY,
        ]
        .map(str::to_owned)
        .to_vec();
        names.extend(token_names(&self.mcp));
        names.sort();
        names.dedup();
        names
    }

    /// The names the settings read a key under now. The sub-session model reads the main
    /// session's key, so it adds none.
    pub(crate) fn used_secrets(&self) -> Vec<String> {
        let mut names = vec![self.model.provider().key_name()];
        if self
            .memory
            .as_ref()
            .is_some_and(|memory| memory.embeddings.is_some())
        {
            names.push(EMBEDDING_KEY);
        }
        if self.slack.is_some() {
            names.extend([SLACK_APP_KEY, SLACK_BOT_KEY]);
        }
        if self.telegram.is_some() {
            names.push(TELEGRAM_KEY);
        }
        if self.discord.is_some() {
            names.push(DISCORD_KEY);
        }
        let mut names: Vec<String> = names.into_iter().map(str::to_owned).collect();
        names.extend(
            self.mcp
                .iter()
                .filter_map(|server| server.token_name.clone()),
        );
        names.sort();
        names.dedup();
        names
    }

    /// The relayed tools the owner must allow before each call: every tool of a server that
    /// asks.
    pub(crate) fn asked(&self) -> Asked {
        Asked {
            tools: Vec::new(),
            servers: self
                .mcp
                .iter()
                .filter(|server| server.ask)
                .flat_map(|server| server.servers())
                .map(|(name, _)| format!("{name}__"))
                .collect(),
        }
    }

    /// The external MCP servers to relay, reading tokens through `key`. `guarded` picks the
    /// servers with tools that wait for the owner, which only the daemon relays, so only the
    /// main session reaches them; otherwise the rest, which the shared MCP server relays.
    /// A server started as a command inherits none of the variables in `hidden` and gets only
    /// its own token. An HTTP server the owner signed in to reads its login from `logins`.
    pub(crate) fn relays(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
        guarded: bool,
        hidden: &[String],
        logins: &Arc<dyn Store>,
    ) -> (Vec<RelayConfig>, Vec<String>) {
        let mut chosen = Vec::new();
        let mut wrong = Vec::new();
        let mut named = Vec::new();
        for server in &self.mcp {
            let ways = usize::from(server.url.is_some())
                + usize::from(server.command.is_some())
                + usize::from(!server.parts.is_empty());
            if ways != 1 {
                if server.ask == guarded {
                    wrong.push(format!(
                        "{}: give either `url`, `command` or `parts`",
                        server.name
                    ));
                }
                continue;
            }
            let token = server
                .token_name
                .as_deref()
                .and_then(&key)
                .map(|value| GivenToken {
                    variable: server.variable(),
                    value,
                });
            for (name, url) in server.servers() {
                if named.contains(&name) {
                    if server.ask == guarded {
                        wrong.push(format!("{name}: another MCP server already has this name"));
                    }
                    continue;
                }
                named.push(name.clone());
                if server.ask != guarded {
                    continue;
                }
                let reach = match (url, &server.command) {
                    (Some(url), None) => Reach::Http {
                        url: url.to_owned(),
                        auth: match (&server.login, token.clone()) {
                            (Some(login), _) => Auth::Login(Login {
                                name: login.clone(),
                                logins: Arc::clone(logins),
                            }),
                            (_, Some(given)) => Auth::Token(given.value),
                            _ => Auth::None,
                        },
                    },
                    (None, Some(command)) => Reach::Command {
                        program: command.clone(),
                        args: server.args.clone(),
                        token: token.clone(),
                        hidden_env: hidden.to_vec(),
                    },
                    _ => continue,
                };
                chosen.push(RelayConfig { name, reach });
            }
        }
        (chosen, wrong)
    }

    /// The channels besides the app, reading tokens through `key`.
    pub(crate) fn channels(
        &self,
        key: impl Fn(&str) -> Option<Secret<String>>,
    ) -> (Vec<Arc<dyn Cards>>, Vec<String>) {
        let mut channels = Vec::new();
        let mut off = Vec::new();
        for (name, built) in [
            ("Slack", self.slack_channel(&key)),
            ("Telegram", self.telegram_channel(&key)),
            ("Discord", self.discord_channel(&key)),
        ] {
            match built {
                Ok(built) => channels.extend(built),
                Err(error) => off.push(format!("{name} is off: {error}")),
            }
        }
        (channels, off)
    }

    fn telegram_channel(
        &self,
        key: &impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Vec<Arc<dyn Cards>>, String> {
        let Some(telegram) = &self.telegram else {
            return Ok(Vec::new());
        };
        let owner = telegram
            .owner
            .ok_or("give your Telegram user id in the settings window")?;
        let token =
            key(TELEGRAM_KEY).ok_or("give the Telegram bot token in the settings window")?;
        let channel = TelegramChannel::new(TelegramConfig::new(token, owner))
            .map_err(|error| error.detail)?;
        Ok(vec![Arc::new(channel)])
    }

    fn discord_channel(
        &self,
        key: &impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Vec<Arc<dyn Cards>>, String> {
        let Some(discord) = &self.discord else {
            return Ok(Vec::new());
        };
        let owner = discord
            .owner
            .as_deref()
            .map(str::trim)
            .filter(|owner| discord_id(owner))
            .ok_or("give your Discord user id in the settings window")?;
        let token = key(DISCORD_KEY).ok_or("give the Discord bot token in the settings window")?;
        let channel =
            DiscordChannel::new(DiscordConfig::new(token, owner)).map_err(|error| error.detail)?;
        Ok(vec![Arc::new(channel)])
    }

    fn slack_channel(
        &self,
        key: &impl Fn(&str) -> Option<Secret<String>>,
    ) -> Result<Vec<Arc<dyn Cards>>, String> {
        let Some(slack) = &self.slack else {
            return Ok(Vec::new());
        };
        let owner = slack
            .owner
            .clone()
            .filter(|owner| !owner.trim().is_empty())
            .ok_or("give your Slack user id in the settings window")?;
        let token = |name: &str, what: &str| {
            key(name).ok_or_else(|| format!("give the Slack {what} in the settings window"))
        };
        let config = SlackConfig::new(
            token(SLACK_APP_KEY, "app token")?,
            token(SLACK_BOT_KEY, "bot token")?,
            owner.trim(),
        );
        let channel = SlackChannel::new(config).map_err(|error| error.detail)?;
        Ok(vec![Arc::new(channel)])
    }
}

fn token_names<'a>(servers: impl IntoIterator<Item = &'a RelaySettings>) -> Vec<String> {
    servers
        .into_iter()
        .flat_map(|server| {
            std::iter::once(server.variable()).chain(server.vault_names().map(str::to_owned))
        })
        .collect()
}

/// The model memory search runs on this PC for `language`.
pub(crate) fn local_model(language: Language) -> LocalModel {
    match language {
        Language::Korean => LocalModel::Korean,
        Language::English => LocalModel::English,
    }
}

/// Keeps at `path` the settings `parts` describes, each part as the JSON it is kept as.
#[cfg(test)]
pub(crate) fn kept_at(path: &Path, parts: Value) {
    serde_json::from_value::<Settings>(parts)
        .expect("settings")
        .save(path)
        .expect("saved");
}

/// A number that changes whenever the settings at `path` change, 0 before any were kept, or
/// `None` while they cannot be read. It is cheap enough to look at every second, because it reads
/// on the connection this process keeps open for reading the file.
pub(crate) fn changes(path: &Path) -> Option<i64> {
    if !path.exists() {
        return Some(0);
    }
    with(path, Use::Reading, |connection| {
        versioned::changes(connection).map_err(|error| error.to_string())
    })
    .ok()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Use {
    Reading,
    Writing,
}

struct Opened {
    connection: Connection,
    file: Option<FileId>,
}

#[cfg(unix)]
type FileId = (u64, u64);

#[cfg(not(unix))]
type FileId = ();

#[cfg(unix)]
fn file_id(path: &Path) -> Option<FileId> {
    let found = std::fs::metadata(path).ok()?;
    Some((found.dev(), found.ino()))
}

#[cfg(not(unix))]
fn file_id(path: &Path) -> Option<FileId> {
    path.exists().then_some(())
}

type Held = Arc<Mutex<Option<Opened>>>;

static HELD: Mutex<BTreeMap<(PathBuf, Use), Held>> = Mutex::new(BTreeMap::new());

fn with<T>(
    path: &Path,
    purpose: Use,
    work: impl FnOnce(&mut Connection) -> Result<T, String>,
) -> Result<T, String> {
    let held = Arc::clone(
        HELD.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry((path.to_owned(), purpose))
            .or_default(),
    );
    let mut connection = held.lock().unwrap_or_else(|poisoned| {
        held.clear_poison();
        let mut connection = poisoned.into_inner();
        *connection = None;
        connection
    });
    let file = file_id(path);
    if file.is_none()
        || connection
            .as_ref()
            .is_some_and(|opened| opened.file != file)
    {
        *connection = None;
    }
    if connection.is_none() {
        let opened = open(path)?;
        *connection = Some(Opened {
            connection: opened,
            file: file.or_else(|| file_id(path)),
        });
    }
    let done = work(&mut connection.as_mut().expect("opened").connection);
    if done.is_err() {
        *connection = None;
    }
    done.map_err(|error| format!("{}: {error}", path.display()))
}

fn open(path: &Path) -> Result<Connection, String> {
    versioned::open(path, "", SCHEMA, VERSION)
}

/// A new provider's id.
pub(crate) fn new_provider_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn read_timed(connection: &Connection) -> Result<(Settings, BTreeMap<String, i64>), String> {
    let rows: Vec<(String, String)> = connection
        .prepare("SELECT name, value FROM parts")
        .and_then(|mut found| {
            found
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(|error| error.to_string())?;
    let times: BTreeMap<String, i64> = connection
        .prepare("SELECT name, changed_ms FROM part_times")
        .and_then(|mut found| {
            found
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .map_err(|error| error.to_string())?;
    let mut parts = Map::new();
    for (name, value) in rows {
        let value = serde_json::from_str(&value).map_err(|error| format!("{name}: {error}"))?;
        parts.insert(name, value);
    }
    let parts = without_old_sub_sessions(parts);
    let settings =
        serde_json::from_value(Value::Object(parts)).map_err(|error| error.to_string())?;
    Ok((settings, times))
}

fn without_old_sub_sessions(mut parts: Map<String, Value>) -> Map<String, Value> {
    let Some(sessions) = parts.get_mut("sub_sessions").and_then(Value::as_object_mut) else {
        return parts;
    };
    sessions.remove("default");
    let Some(providers) = sessions.get_mut("providers").and_then(Value::as_array_mut) else {
        return parts;
    };
    providers.retain(|provider| provider.get("kind").and_then(Value::as_str) != Some("llm"));
    parts
}

fn write(
    path: &Path,
    work: impl FnOnce(&Connection) -> rusqlite::Result<usize>,
) -> Result<(), String> {
    with(path, Use::Writing, |connection| {
        immediate(connection, |connection| {
            if work(connection)? > 0 {
                bump(connection)?;
            }
            Ok(())
        })
        .map_err(|error| error.to_string())
    })
}

fn put(
    connection: &Connection,
    name: &str,
    value: Option<&Value>,
    changed: Changed,
) -> rusqlite::Result<usize> {
    let old: Option<String> = connection
        .query_row("SELECT value FROM parts WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()?;
    let had = old.is_some();
    let count = match value {
        Some(value) => connection.execute(
            "INSERT INTO parts (name, value) VALUES (?1, ?2) \
             ON CONFLICT (name) DO UPDATE SET value = excluded.value \
             WHERE parts.value != excluded.value",
            params![name, value.to_string()],
        )?,
        None => connection.execute("DELETE FROM parts WHERE name = ?1", [name])?,
    };
    if count == 0 {
        return Ok(0);
    }
    let before: i64 = connection
        .query_row(
            "SELECT changed_ms FROM part_times WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let time = match changed {
        Changed::At(time) => time,
        Changed::Here if name == LANGUAGE && value.is_none() => before,
        Changed::Here if !had && unchosen(name, value) => before.max(UNCHOSEN_MS),
        Changed::Here => now_ms().max(before.saturating_add(1)),
    };
    if time != before {
        keep_time(connection, name, time)?;
    }
    if name == CONNECTORS && changed == Changed::Here {
        stamp_connectors(connection, old.as_deref(), value)?;
    }
    Ok(count)
}

fn keep_time(connection: &Connection, key: &str, time: i64) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO part_times (name, changed_ms) VALUES (?1, ?2) \
         ON CONFLICT (name) DO UPDATE SET changed_ms = excluded.changed_ms",
        params![key, time],
    )
}

fn stamp_connectors(
    connection: &Connection,
    old: Option<&str>,
    new: Option<&Value>,
) -> rusqlite::Result<()> {
    let listed = |value: Option<Value>| -> BTreeMap<String, RelaySettings> {
        value
            .and_then(|value| serde_json::from_value::<Vec<RelaySettings>>(value).ok())
            .unwrap_or_default()
            .into_iter()
            .map(|connector| (connector.name.clone(), connector))
            .collect()
    };
    let old = listed(old.and_then(|old| serde_json::from_str(old).ok()));
    let new = listed(new.cloned());
    let names: std::collections::BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    for name in names {
        let (before, after) = (old.get(name), new.get(name));
        if before == after || !before.into_iter().chain(after).any(RelaySettings::shared) {
            continue;
        }
        let key = connector_time(name);
        let stamped: i64 = connection
            .query_row(
                "SELECT changed_ms FROM part_times WHERE name = ?1",
                [&key],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or(0);
        keep_time(connection, &key, now_ms().max(stamped.saturating_add(1)))?;
    }
    Ok(())
}

fn unchosen(name: &str, value: Option<&Value>) -> bool {
    name == LANGUAGE
        || Settings::default()
            .parts()
            .is_ok_and(|defaults| defaults.get(name) == value)
}

/// The time now, in milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
