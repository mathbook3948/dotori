//! MCP servers made elsewhere, relayed through dotori's own server so every session sees one
//! server. A server is reached over Streamable HTTP or started as a command that speaks over its
//! standard input and output. Its tools appear as `<server>__<tool>`.
//!
//! dotori speaks the stateless revision first and falls back to the `initialize` handshake of an
//! older revision when the server does not know it.

mod asking;

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;

use base64::Engine as _;
use dotori_core::clock::now_ms;
use dotori_core::tool::ToolName;
use dotori_secret::Secret;
use reqwest::header::ACCEPT;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::process::Child;
use tokio::process::ChildStdin;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio::time;

use crate::Tool;
use crate::ToolFuture;
use crate::oauth;
use crate::oauth::Credential;
use crate::oauth::RefreshFailed;
use crate::oauth::Store;

/// The stateless revision, asked for first.
pub const MODERN: &str = "2026-07-28";
/// The handshake revisions dotori still speaks, newest first.
pub const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";
const METHOD: &str = "mcp-method";
const NAME: &str = "mcp-name";
const CONNECT_WAIT: Duration = Duration::from_secs(15);
const PROBE_WAIT: Duration = Duration::from_secs(5);
const CALL_WAIT: Duration = Duration::from_secs(120);
const LINE: u64 = 16 * 1024 * 1024;
const PAGES: usize = 20;
const RETRIES: usize = 8;
const HEADER_MISMATCH: i64 = -32020;
const MISSING_CAPABILITY: i64 = -32021;
const UNSUPPORTED_VERSION: i64 = -32022;
const NO_METHOD: i64 = -32601;
const NEEDS_LOGIN: &str = "needs a login";
const ANSWER: ToolName = ToolName::own("answer_question");
const TASK_WAIT: Duration = Duration::from_secs(10 * 60);
const TASK_POLL: Duration = Duration::from_secs(2);
const TASK_POLL_FASTEST: Duration = Duration::from_millis(500);
const TASK_POLL_SLOWEST: Duration = Duration::from_secs(30);
const TASKS: &str = "io.modelcontextprotocol/tasks";

/// How dotori proves who it is to an HTTP server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Auth {
    None,
    /// A token the owner pasted, sent as it is.
    Token(Secret<String>),
    /// An OAuth login kept under a name, refreshed when it runs out.
    Login(Login),
}

/// An OAuth login kept in `logins` under `name`. Two are the same when they name the same
/// login, so a refreshed token does not count as a changed server.
#[derive(Clone)]
pub struct Login {
    pub name: String,
    pub logins: Arc<dyn Store>,
}

impl PartialEq for Login {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Login {}

static ONE_REFRESH_AT_A_TIME: Mutex<()> = Mutex::const_new(());

impl Login {
    fn kept(&self) -> Option<Credential> {
        self.logins
            .read(&self.name)
            .and_then(|text| Credential::read(text.expose()))
    }

    async fn bearer(&self, refresh_now: bool) -> Option<String> {
        let kept = self.kept()?;
        if !(refresh_now || kept.due(now_ms()))
            || kept.refresh_token.is_none()
            || !self.logins.refreshes()
        {
            return Some(kept.access_token.into_inner());
        }
        let _one_at_a_time = ONE_REFRESH_AT_A_TIME.lock().await;
        let latest = self.kept()?;
        if latest.access_token != kept.access_token {
            return Some(latest.access_token.into_inner());
        }
        match oauth::refresh(&latest, now_ms()).await {
            Ok(fresh) => {
                if let Err(error) = self.logins.write(&self.name, &fresh.text()) {
                    eprintln!(
                        "dotori: the refreshed login {} was not kept: {error}",
                        self.name
                    );
                }
                Some(fresh.access_token.into_inner())
            }
            Err(RefreshFailed::Refused(_)) => {
                self.kept().map(|kept| kept.access_token.into_inner())
            }
            Err(RefreshFailed::Unreached(_)) => Some(latest.access_token.into_inner()),
        }
    }
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Login")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// How a relayed server is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// `icon` is where the server's own icon is, as the server named it when it connected, if
    /// it named one that can be shown: an `https` address or an inline `data:image`.
    Connected {
        tools: usize,
        icon: Option<String>,
    },
    /// The server wants the owner to sign in, or to sign in again with more permission.
    NeedsLogin,
    Failed(Trouble),
}

/// What kept a server from connecting, in the kinds the owner is told about. What exactly went
/// wrong goes to the log, not to the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Its address could not be reached, or its program could not start or stopped.
    Unreached,
    /// It turned dotori away with this HTTP status, not asking for a login.
    Refused(u16),
    /// It did not answer in time.
    Late,
    /// It speaks only versions of MCP dotori does not.
    Unspoken,
    /// It answered, but not as MCP asks.
    Other,
}

impl Trouble {
    /// Whether trying again later may connect with nothing changed, as when the server was down
    /// or busy.
    pub fn may_pass(self) -> bool {
        match self {
            Self::Unreached | Self::Late | Self::Other => true,
            Self::Refused(status) => status == 408 || status == 429 || status >= 500,
            Self::Unspoken => false,
        }
    }
}

/// Why a server did not connect: what the owner is told, and the details for the log.
#[derive(Clone, Debug)]
pub struct Unconnected {
    pub trouble: Option<Trouble>,
    pub why: String,
}

impl Unconnected {
    fn because(trouble: Trouble, why: impl Into<String>) -> Self {
        Self {
            trouble: Some(trouble),
            why: why.into(),
        }
    }

    fn needs_login(why: impl Into<String>) -> Self {
        Self {
            trouble: None,
            why: why.into(),
        }
    }
}

impl From<String> for Unconnected {
    fn from(why: String) -> Self {
        Self::because(Trouble::Other, why)
    }
}

impl From<&str> for Unconnected {
    fn from(why: &str) -> Self {
        Self::because(Trouble::Other, why)
    }
}

/// How each relayed server is doing, shared by the set that connects them and by every
/// connection, so a login a server turns away while a tool runs is seen by whoever keeps the
/// states in a file.
#[derive(Clone, Debug, Default)]
pub struct States(Arc<Board>);

#[derive(Debug)]
struct Board {
    list: std::sync::Mutex<Vec<(String, State)>>,
    changed: watch::Sender<()>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            list: std::sync::Mutex::default(),
            changed: watch::channel(()).0,
        }
    }
}

impl States {
    /// How each server is doing, in no set order.
    pub fn get(&self) -> Vec<(String, State)> {
        self.0
            .list
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// A receiver that is told whenever a state changes.
    pub fn subscribe(&self) -> watch::Receiver<()> {
        self.0.changed.subscribe()
    }

    fn change(&self, edit: impl FnOnce(&mut Vec<(String, State)>) -> bool) {
        let changed = edit(
            &mut self
                .0
                .list
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        if changed {
            self.0.changed.send_replace(());
        }
    }

    fn keep_only(&self, names: &[String]) {
        self.change(|list| {
            let before = list.len();
            list.retain(|(name, _)| names.contains(name));
            list.len() != before
        });
    }

    fn set(&self, name: &str, state: State) {
        self.change(|list| {
            if let Some(at) = list.iter().position(|(kept, _)| kept == name) {
                if list[at].1 == state {
                    return false;
                }
                list[at].1 = state;
            } else {
                list.push((name.to_owned(), state));
            }
            true
        });
    }

    fn turn_away(&self, name: &str) {
        self.change(|list| {
            match list
                .iter_mut()
                .find(|(kept, state)| kept == name && matches!(state, State::Connected { .. }))
            {
                Some((_, state)) => {
                    *state = State::NeedsLogin;
                    true
                }
                None => false,
            }
        });
    }
}

/// How to reach one MCP server made elsewhere. A server started as a command is given `token`,
/// the one secret it reads, by its variable's name and value, and inherits none of the variables
/// in `hidden_env`, such as every other secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    Http {
        url: String,
        auth: Auth,
    },
    Command {
        program: String,
        args: Vec<String>,
        token: Option<GivenToken>,
        hidden_env: Vec<String>,
    },
}

/// The one secret a server started as a command reads, and the environment variable it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GivenToken {
    pub variable: String,
    pub value: Secret<String>,
}

/// One server to relay. Every tool it lists for the model is relayed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayConfig {
    pub name: String,
    pub reach: Reach,
}

impl Reach {
    fn same_server(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Http { .. }, Self::Http { .. }) => self == other,
            (
                Self::Command {
                    program,
                    args,
                    token,
                    ..
                },
                Self::Command {
                    program: other_program,
                    args: other_args,
                    token: other_token,
                    ..
                },
            ) => program == other_program && args == other_args && token == other_token,
            _ => false,
        }
    }
}

impl RelayConfig {
    fn same_server(&self, other: &Self) -> bool {
        self.name == other.name && self.reach.same_server(&other.reach)
    }
}

/// The servers relayed now. Each update connects only the servers whose setup changed, and a
/// server that stays the same keeps its connection and its tools.
#[derive(Default)]
pub struct RelaySet {
    servers: Vec<Connected>,
    states: States,
    wanted: Vec<RelayConfig>,
    generation: u64,
}

/// Servers to connect again, planned by [`RelaySet::plan_retry`]. It holds no part of the set, so
/// the set can change while they connect.
#[derive(Debug)]
pub struct Retry {
    generation: u64,
    configs: Vec<RelayConfig>,
    states: States,
}

impl Retry {
    /// Connects the planned servers, for [`RelaySet::take_retry`].
    pub async fn run(self) -> Retried {
        Retried {
            generation: self.generation,
            tried: try_all(self.configs, &self.states).await,
        }
    }
}

/// What a [`Retry`] connected.
pub struct Retried {
    generation: u64,
    tried: Vec<Tried>,
}

impl std::fmt::Debug for Retried {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Retried").finish_non_exhaustive()
    }
}

type Tried = (RelayConfig, Result<Connection, Unconnected>);

async fn try_all(configs: Vec<RelayConfig>, states: &States) -> Vec<Tried> {
    futures_util::future::join_all(configs.into_iter().map(|config| async move {
        let result = connect_one(&config, states).await;
        (config, result)
    }))
    .await
}

struct Connected {
    config: RelayConfig,
    tools: Vec<Arc<dyn Tool>>,
}

impl std::fmt::Debug for RelaySet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelaySet").finish_non_exhaustive()
    }
}

impl RelaySet {
    /// Lets go of the servers that must stop before a replacement starts: those no longer in
    /// `configs`, and a command server whose setup changed, which would clash with its own
    /// replacement. A changed HTTP server stays until its replacement answers. Returns whether
    /// any server went.
    pub fn retire(&mut self, configs: &[RelayConfig]) -> bool {
        let before = self.servers.len();
        self.servers.retain(|server| {
            configs.iter().any(|config| {
                config.name == server.config.name
                    && (config.same_server(&server.config)
                        || matches!(
                            (&config.reach, &server.config.reach),
                            (Reach::Http { .. }, Reach::Http { .. })
                        ))
            })
        });
        self.servers.len() != before
    }

    /// Connects the servers in `configs` that are not connected as they are. A server that
    /// cannot be reached in time is named in the returned list; one that was connected before
    /// keeps its old tools.
    pub async fn connect(&mut self, configs: Vec<RelayConfig>) -> Vec<String> {
        self.wanted.clone_from(&configs);
        self.generation += 1;
        self.retire(&configs);
        let unconnected: Vec<RelayConfig> = configs
            .into_iter()
            .filter(|config| {
                !self
                    .servers
                    .iter()
                    .any(|server| server.config.same_server(config))
            })
            .collect();
        let tried = try_all(unconnected, &self.states).await;
        self.take(tried)
    }

    /// Whether a server of the last `connect` failed in a way that may pass by itself.
    pub fn retrying(&self) -> bool {
        self.failing().next().is_some()
    }

    /// Connects again the servers of the last `connect` that failed in a way that may pass by
    /// itself, such as a server that was down. Returns what fails, as `connect` does.
    pub async fn retry(&mut self) -> Vec<String> {
        let Some(retry) = self.plan_retry() else {
            return Vec::new();
        };
        let retried = retry.run().await;
        self.take_retry(retried)
    }

    /// The servers to connect again, as [`retry`](Self::retry) would, for a caller that must not
    /// hold the set while they connect. `None` when none failed in a way that may pass.
    pub fn plan_retry(&self) -> Option<Retry> {
        let failing: Vec<String> = self.failing().collect();
        let configs: Vec<RelayConfig> = self
            .wanted
            .iter()
            .filter(|config| failing.contains(&config.name))
            .cloned()
            .collect();
        (!configs.is_empty()).then(|| Retry {
            generation: self.generation,
            configs,
            states: self.states.clone(),
        })
    }

    /// Takes in what a planned retry connected, unless a `connect` came in between, whose
    /// servers stand. Returns what fails, as `connect` does.
    pub fn take_retry(&mut self, retried: Retried) -> Vec<String> {
        if retried.generation != self.generation {
            return Vec::new();
        }
        self.take(retried.tried)
    }

    fn failing(&self) -> impl Iterator<Item = String> {
        self.states
            .get()
            .into_iter()
            .filter(|(_, state)| matches!(state, State::Failed(trouble) if trouble.may_pass()))
            .map(|(name, _)| name)
    }

    fn take(&mut self, tried: Vec<Tried>) -> Vec<String> {
        let configs = &self.wanted;
        let order: Vec<String> = configs.iter().map(|config| config.name.clone()).collect();
        let (mut kept, mut old): (Vec<Connected>, Vec<Connected>) =
            std::mem::take(&mut self.servers)
                .into_iter()
                .partition(|server| {
                    configs
                        .iter()
                        .any(|config| config.same_server(&server.config))
                });
        let mut failed = Vec::new();
        self.states.keep_only(&order);
        for (config, result) in tried {
            let state = match &result {
                Ok((tools, _, icon)) => State::Connected {
                    tools: tools
                        .iter()
                        .filter(|tool| {
                            ToolName::relayed(&config.name, ANSWER.as_str())
                                .is_none_or(|answer| tool.name() != answer)
                        })
                        .count(),
                    icon: icon.clone(),
                },
                Err(Unconnected { trouble: None, .. }) => State::NeedsLogin,
                Err(Unconnected {
                    trouble: Some(trouble),
                    ..
                }) => State::Failed(*trouble),
            };
            self.states.set(&config.name, state);
            match result {
                Ok((tools, skipped, _)) => {
                    old.retain(|server| server.config.name != config.name);
                    kept.push(Connected { config, tools });
                    failed.extend(skipped);
                }
                Err(unconnected) => {
                    failed.push(format!("{}: {}", config.name, unconnected.why));
                }
            }
        }
        kept.extend(old);
        kept.sort_by_key(|server| {
            order
                .iter()
                .position(|name| *name == server.config.name)
                .unwrap_or(usize::MAX)
        });
        self.servers = kept;
        failed.extend(self.flat().1);
        failed
    }

    /// How each server in the last `connect` is doing, in no set order.
    pub fn states(&self) -> Vec<(String, State)> {
        self.states.get()
    }

    /// The states, which change after `connect` when a server turns a tool call's login away.
    pub fn watch(&self) -> States {
        self.states.clone()
    }

    /// Refreshes the logins of the connected servers that are about to end, where the store
    /// lets this process refresh them, so the other PCs that share a login get its new token
    /// before they need it, even while nothing here calls the server.
    pub async fn keep_fresh(&self) {
        let mut done: Vec<&str> = Vec::new();
        for server in &self.servers {
            if let Reach::Http {
                auth: Auth::Login(login),
                ..
            } = &server.config.reach
                && !done.contains(&login.name.as_str())
            {
                done.push(&login.name);
                login.bearer(false).await;
            }
        }
    }

    /// The tools of every connected server.
    pub fn tools(&self) -> Vec<Arc<dyn Tool>> {
        self.flat().0
    }

    fn flat(&self) -> (Vec<Arc<dyn Tool>>, Vec<String>) {
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        let mut failed = Vec::new();
        for tool in self.servers.iter().flat_map(|server| &server.tools) {
            if tools.iter().any(|taken| taken.name() == tool.name()) {
                failed.push(format!("{}: another server already has it", tool.name()));
            } else {
                tools.push(Arc::clone(tool));
            }
        }
        (tools, failed)
    }
}

type Connection = (Vec<Arc<dyn Tool>>, Vec<String>, Option<String>);

async fn connect_one(config: &RelayConfig, states: &States) -> Result<Connection, Unconnected> {
    let name = &config.name;
    if ToolName::relayed(name, "x").is_none() {
        return Err(Unconnected::from(String::from(
            "a server's name uses only letters, digits, _ and -",
        )));
    }
    let remote = match time::timeout(
        CONNECT_WAIT,
        Remote::connect(config.clone(), states.clone()),
    )
    .await
    {
        Ok(Ok(remote)) => Arc::new(remote),
        Ok(Err(unconnected)) => return Err(unconnected),
        Err(_) => {
            return Err(Unconnected::because(
                Trouble::Late,
                "did not answer in time",
            ));
        }
    };
    let mut tools: Vec<Arc<dyn Tool>> = remote
        .specs
        .iter()
        .enumerate()
        .map(|(at, _)| {
            Arc::new(Relayed {
                remote: Arc::clone(&remote),
                at,
            }) as Arc<dyn Tool>
        })
        .collect();
    let modern = remote
        .link
        .lock()
        .await
        .as_ref()
        .is_some_and(|link| *link.era() == Era::Modern);
    if modern
        && let Some(answer) = ToolName::relayed(name, ANSWER.as_str())
        && !tools.iter().any(|tool| tool.name() == answer)
    {
        tools.push(Arc::new(Answering {
            remote: Arc::clone(&remote),
            name: answer,
            description: format!(
                "Sends the owner's answers to a question the `{name}` connector asked in the \
                 middle of one of its tools, and gives that tool's result. Use it only with what \
                 the owner said."
            ),
        }));
    }
    let skipped = remote
        .skipped
        .iter()
        .map(|why| format!("{name}: {why}"))
        .collect();
    let icon = remote
        .icon
        .lock()
        .map(|icon| icon.clone())
        .unwrap_or_default();
    Ok((tools, skipped, icon))
}

const ICON_SRC_LONGEST: usize = 352 * 1024;

/// The icon of `info`, a server's `serverInfo`, that a window can show: an `https` address or
/// an inline `data:image` no longer than `ICON_SRC_LONGEST`, preferring one that scales, then
/// the largest.
pub fn shown_icon(info: &Value) -> Option<String> {
    let icons = info.get("icons")?.as_array()?;
    icons
        .iter()
        .filter_map(|icon| {
            let src = icon
                .get("src")?
                .as_str()
                .filter(|src| src.len() <= ICON_SRC_LONGEST)?;
            let lower = src.to_ascii_lowercase();
            if !(lower.starts_with("https://") || lower.starts_with("data:image/")) {
                return None;
            }
            let sizes: Vec<&str> = icon
                .get("sizes")
                .and_then(Value::as_array)
                .map(|sizes| sizes.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let scales = sizes.contains(&"any")
                || icon.get("mimeType").and_then(Value::as_str) == Some("image/svg+xml")
                || lower.starts_with("data:image/svg+xml");
            let side = sizes
                .iter()
                .filter_map(|size| size.split_once(['x', 'X'])?.0.parse::<u32>().ok())
                .max()
                .unwrap_or(0);
            Some(((scales, side), src.to_owned()))
        })
        .rev()
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, src)| src)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Era {
    /// The stateless revision: no handshake, every request carries its own `_meta`.
    Modern,
    /// A handshake revision, by the version the server answered `initialize` with.
    Legacy(String),
}

impl Era {
    fn version(&self) -> &str {
        match self {
            Self::Modern => MODERN,
            Self::Legacy(version) => version,
        }
    }
}

#[derive(Debug)]
enum Failure {
    /// The request never reached the server, so sending it again does no harm.
    Unsent(String),
    /// An HTTP status other than success, with the JSON-RPC message in its body and the
    /// server's `WWW-Authenticate` challenge, if any.
    Status {
        status: u16,
        body: Option<Value>,
        challenge: Option<Box<oauth::Challenge>>,
    },
    /// A JSON-RPC error.
    Rpc {
        code: i64,
        message: String,
        data: Value,
    },
    /// No answer in time; the server was told to stop.
    Late,
    Other(String),
}

impl Failure {
    fn say(&self, method: &str) -> String {
        match self {
            Self::Unsent(why) => format!("not delivered: {why}"),
            Self::Status { .. } if self.wants_login() => {
                let more = self
                    .challenge()
                    .is_some_and(|asked| asked.error.as_deref() == Some("insufficient_scope"));
                if more {
                    format!("{method}: the server {NEEDS_LOGIN} with more permission")
                } else {
                    format!("{method}: the server {NEEDS_LOGIN}")
                }
            }
            Self::Status { status, body, .. } => match body.as_ref().and_then(rpc_error) {
                Some((_, message, _)) => format!("answered {status} to {method}: {message}"),
                None => format!("answered {status} to {method}"),
            },
            Self::Rpc { message, .. } => format!("{method} failed: {message}"),
            Self::Late => format!("gave no answer to {method} in time"),
            Self::Other(why) => why.clone(),
        }
    }

    fn unconnected(&self, method: &str) -> Unconnected {
        let why = self.say(method);
        if self.wants_login() {
            return Unconnected::needs_login(why);
        }
        let trouble = match self {
            Self::Unsent(_) => Trouble::Unreached,
            Self::Status { status, .. } => Trouble::Refused(*status),
            Self::Late => Trouble::Late,
            Self::Rpc { .. } | Self::Other(_) => Trouble::Other,
        };
        Unconnected::because(trouble, why)
    }

    fn challenge(&self) -> Option<&oauth::Challenge> {
        match self {
            Self::Status { challenge, .. } => challenge.as_deref(),
            _ => None,
        }
    }

    fn wants_login(&self) -> bool {
        match self {
            Self::Status { status: 401, .. } => true,
            Self::Status { status: 403, .. } => self
                .challenge()
                .is_some_and(|asked| asked.error.as_deref() == Some("insufficient_scope")),
            _ => false,
        }
    }

    fn modern(&self) -> Option<(i64, Value)> {
        let (code, data) = match self {
            Self::Rpc { code, data, .. } => (*code, data.clone()),
            Self::Status {
                body: Some(body), ..
            } => {
                let (code, _, data) = rpc_error(body)?;
                (code, data)
            }
            _ => return None,
        };
        [HEADER_MISMATCH, MISSING_CAPABILITY, UNSUPPORTED_VERSION]
            .contains(&code)
            .then_some((code, data))
    }
}

fn rpc_error(message: &Value) -> Option<(i64, String, Value)> {
    let error = message.get("error")?;
    Some((
        error.get("code").and_then(Value::as_i64).unwrap_or(0),
        error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("an error")
            .to_owned(),
        error.get("data").cloned().unwrap_or(Value::Null),
    ))
}

fn meta(params: Value) -> Value {
    let mut params = match params {
        Value::Object(params) => params,
        _ => serde_json::Map::new(),
    };
    let mut meta = match params.remove("_meta") {
        Some(Value::Object(meta)) => meta,
        _ => serde_json::Map::new(),
    };
    meta.insert(
        String::from("io.modelcontextprotocol/protocolVersion"),
        json!(MODERN),
    );
    meta.insert(
        String::from("io.modelcontextprotocol/clientCapabilities"),
        json!({
            "elicitation": { "form": {}, "url": {} },
            "extensions": { TASKS: {} },
        }),
    );
    meta.insert(
        String::from("io.modelcontextprotocol/clientInfo"),
        json!({ "name": "dotori", "version": env!("CARGO_PKG_VERSION") }),
    );
    params.insert(String::from("_meta"), Value::Object(meta));
    Value::Object(params)
}

/// A header value as the stateless revision sends it: plain when it is safe ASCII, otherwise
/// in the Base64 sentinel.
pub(crate) fn header_value(value: &str) -> String {
    let plain = !value.is_empty()
        && value.bytes().all(|byte| (0x20..0x7f).contains(&byte))
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && !(value.starts_with("=?base64?") && value.ends_with("?="));
    if plain {
        value.to_owned()
    } else {
        format!(
            "=?base64?{}?=",
            base64::engine::general_purpose::STANDARD.encode(value)
        )
    }
}

/// One header a tool asks its arguments to be mirrored into: the header's name and the path of
/// property names from the arguments' root to the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mirrored {
    pub(crate) header: String,
    pub(crate) path: Vec<String>,
}

/// The headers `x-mcp-header` asks for in an input schema, or why the tool is invalid.
pub(crate) fn mirrored(schema: &Value) -> Result<Vec<Mirrored>, String> {
    fn reachable(
        schema: &Value,
        path: &mut Vec<String>,
        found: &mut Vec<(Value, Vec<String>, Value)>,
    ) {
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            return;
        };
        for (key, property) in properties {
            path.push(key.clone());
            if let Some(header) = property.get("x-mcp-header") {
                found.push((header.clone(), path.clone(), property.clone()));
            }
            reachable(property, path, found);
            path.pop();
        }
    }
    fn everywhere(value: &Value) -> usize {
        match value {
            Value::Object(map) => map
                .iter()
                .map(|(key, inner)| usize::from(key == "x-mcp-header") + everywhere(inner))
                .sum(),
            Value::Array(items) => items.iter().map(everywhere).sum(),
            _ => 0,
        }
    }
    let mut found = Vec::new();
    reachable(schema, &mut Vec::new(), &mut found);
    if found.len() != everywhere(schema) {
        return Err(String::from(
            "x-mcp-header sits where only a chain of properties may hold it",
        ));
    }
    let mut taken: Vec<String> = Vec::new();
    let mut headers = Vec::new();
    for (header, path, property) in found {
        let Some(header) = header.as_str() else {
            return Err(String::from("x-mcp-header is not a string"));
        };
        let token = !header.is_empty()
            && header
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c));
        if !token {
            return Err(format!("x-mcp-header `{header}` is not a header name"));
        }
        if !matches!(
            property.get("type").and_then(Value::as_str),
            Some("string" | "integer" | "boolean")
        ) {
            return Err(format!(
                "x-mcp-header `{header}` is on a value that is not a string, integer or boolean"
            ));
        }
        let lower = header.to_ascii_lowercase();
        if taken.contains(&lower) {
            return Err(format!("x-mcp-header `{header}` is given twice"));
        }
        taken.push(lower);
        headers.push(Mirrored {
            header: format!("Mcp-Param-{header}"),
            path,
        });
    }
    Ok(headers)
}

fn mirrored_value(arguments: &Value, path: &[String]) -> Option<String> {
    let value = path
        .iter()
        .try_fold(arguments, |value, key| value.get(key))?;
    match value {
        Value::String(text) => Some(header_value(text)),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) if number.is_i64() || number.is_u64() => Some(number.to_string()),
        _ => None,
    }
}

/// What the model sees of a tool's result.
pub(crate) fn result_text(result: &Value) -> String {
    let mut parts: Vec<String> = result
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| blocks.iter().filter_map(block_text).collect())
        .unwrap_or_default();
    let said_in_text = result
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|blocks| {
            blocks
                .iter()
                .any(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        });
    if !said_in_text && let Some(structured) = result.get("structuredContent") {
        parts.push(structured.to_string());
    }
    parts.join("\n")
}

fn block_text(block: &Value) -> Option<String> {
    let text = |key: &str| block.get(key).and_then(Value::as_str);
    let size = |data: Option<&str>| data.map_or(0, |data| data.len() / 4 * 3);
    Some(match text("type")? {
        "text" => text("text")?.to_owned(),
        kind @ ("image" | "audio") => format!(
            "[{kind}: {}, about {} bytes]",
            text("mimeType").unwrap_or("unknown type"),
            size(text("data"))
        ),
        "resource_link" => {
            let named = text("title").or(text("name")).unwrap_or_default();
            let about = text("description")
                .map(|about| format!(": {about}"))
                .unwrap_or_default();
            format!("[link {named} {}{about}]", text("uri").unwrap_or_default())
        }
        "resource" => {
            let resource = block.get("resource")?;
            let field = |key: &str| resource.get(key).and_then(Value::as_str);
            match field("text") {
                Some(inner) => format!("[{}]\n{inner}", field("uri").unwrap_or_default()),
                None => format!(
                    "[{}: {}, about {} bytes]",
                    field("uri").unwrap_or_default(),
                    field("mimeType").unwrap_or("unknown type"),
                    size(field("blob"))
                ),
            }
        }
        other => format!("[{other} content]"),
    })
}

fn only_reads(tool: &Value) -> bool {
    let Some(annotations) = tool.get("annotations") else {
        return false;
    };
    annotations.get("readOnlyHint") == Some(&Value::Bool(true))
        && matches!(
            annotations.get("destructiveHint"),
            None | Some(Value::Bool(false))
        )
}

struct Spec {
    name: ToolName,
    remote_name: String,
    description: String,
    schema: Value,
    headers: Vec<Mirrored>,
    only_reads: bool,
}

struct Remote {
    config: RelayConfig,
    states: States,
    link: Mutex<Option<Link>>,
    next: AtomicU64,
    specs: Vec<Spec>,
    skipped: Vec<String>,
    pending: asking::Pending,
    icon: std::sync::Mutex<Option<String>>,
}

enum Link {
    Http {
        client: reqwest::Client,
        session_id: Option<Secret<String>>,
        era: Era,
    },
    Command {
        _child: Box<Child>,
        input: Arc<Mutex<ChildStdin>>,
        waiting: Waiting,
        era: Era,
    },
}

impl Link {
    fn era(&self) -> &Era {
        match self {
            Self::Http { era, .. } | Self::Command { era, .. } => era,
        }
    }

    fn set_era(&mut self, now: Era) {
        match self {
            Self::Http {
                era, session_id, ..
            } => {
                *era = now;
                *session_id = None;
            }
            Self::Command { era, .. } => *era = now,
        }
    }
}

type Waiting = Arc<std::sync::Mutex<Option<HashMap<u64, oneshot::Sender<Value>>>>>;

fn answer_to_server(message: &Value) -> Option<Value> {
    let id = message.get("id")?;
    let method = message.get("method").and_then(Value::as_str)?;
    Some(if method == "ping" {
        json!({ "jsonrpc": "2.0", "id": id, "result": {} })
    } else {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": NO_METHOD, "message": format!("dotori does not answer `{method}`") },
        })
    })
}

impl Remote {
    async fn connect(config: RelayConfig, states: States) -> Result<Self, Unconnected> {
        let mut remote = Self {
            config,
            states,
            link: Mutex::new(None),
            next: AtomicU64::new(1),
            specs: Vec::new(),
            skipped: Vec::new(),
            pending: asking::Pending::default(),
            icon: std::sync::Mutex::new(None),
        };
        let (wants_login, listed) = tokio::join!(remote.wants_unused_login(), remote.listed());
        if wants_login {
            return Err(Unconnected::needs_login(format!(
                "the server {NEEDS_LOGIN}"
            )));
        }
        let listed = listed?;
        let over_http = matches!(remote.config.reach, Reach::Http { .. });
        for tool in listed {
            let Some(remote_name) = tool.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(name) = ToolName::relayed(&remote.config.name, remote_name) else {
                continue;
            };
            let for_the_model = tool
                .pointer("/_meta/ui/visibility")
                .and_then(Value::as_array)
                .is_none_or(|seen_by| seen_by.iter().any(|who| who == "model"));
            if !for_the_model {
                continue;
            }
            let schema = tool
                .get("inputSchema")
                .filter(|schema| schema.is_object())
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object" }));
            let headers = if over_http {
                match mirrored(&schema) {
                    Ok(headers) => headers,
                    Err(why) => {
                        remote
                            .skipped
                            .push(format!("{remote_name} is left out: {why}"));
                        continue;
                    }
                }
            } else {
                Vec::new()
            };
            let description = tool
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default();
            remote.specs.push(Spec {
                name,
                remote_name: remote_name.to_owned(),
                description: format!(
                    "{description} (from {}, relayed by dotori)",
                    remote.config.name
                ),
                schema,
                headers,
                only_reads: only_reads(&tool),
            });
        }
        Ok(remote)
    }

    async fn listed(&self) -> Result<Vec<Value>, Unconnected> {
        self.open().await?;
        let mut listed = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..PAGES {
            let params = match &cursor {
                Some(cursor) => json!({ "cursor": cursor }),
                None => json!({}),
            };
            let page = self
                .request("tools/list", params, Vec::new())
                .await
                .map_err(|failure| failure.unconnected("tools/list"))?;
            listed.extend(
                page.get("tools")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            );
            cursor = page
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if cursor.is_none() {
                break;
            }
        }
        Ok(listed)
    }

    async fn wants_unused_login(&self) -> bool {
        let Reach::Http { url, auth } = &self.config.reach else {
            return false;
        };
        let unused = match auth {
            Auth::None => true,
            Auth::Token(_) => false,
            Auth::Login(login) => login.kept().is_none(),
        };
        unused && oauth::publishes_login(url).await
    }

    async fn open(&self) -> Result<(), Unconnected> {
        let link = match &self.config.reach {
            Reach::Http { .. } => Link::Http {
                client: reqwest::Client::builder()
                    .timeout(CALL_WAIT)
                    .build()
                    .map_err(|error| error.to_string())?,
                session_id: None,
                era: Era::Modern,
            },
            Reach::Command {
                program,
                args,
                token,
                hidden_env,
            } => {
                let mut command = Command::from(dotori_native::command(program));
                for hidden in hidden_env {
                    command.env_remove(hidden);
                }
                if let Some(given) = token {
                    command.env(&given.variable, given.value.expose());
                }
                let mut child = dotori_native::spawn_async(
                    command
                        .args(args)
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null())
                        .kill_on_drop(true),
                )
                .map_err(|error| {
                    Unconnected::because(
                        Trouble::Unreached,
                        format!("cannot start {program}: {error}"),
                    )
                })?;
                let input = Arc::new(Mutex::new(
                    child.stdin.take().ok_or("the server has no input")?,
                ));
                let output = child.stdout.take().ok_or("the server has no output")?;
                let waiting: Waiting = Arc::new(std::sync::Mutex::new(Some(HashMap::new())));
                tokio::spawn(read_lines(output, Arc::clone(&waiting), Arc::clone(&input)));
                Link::Command {
                    _child: Box::new(child),
                    input,
                    waiting,
                    era: Era::Modern,
                }
            }
        };
        *self.link.lock().await = Some(link);
        let discovered = self
            .exchange("server/discover", json!({}), Vec::new(), PROBE_WAIT)
            .await;
        match discovered {
            Ok(result) => {
                self.named_icon(&result);
                let versions: Vec<&str> = result
                    .get("supportedVersions")
                    .and_then(Value::as_array)
                    .map(|versions| versions.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                if versions.contains(&MODERN) {
                    return Ok(());
                }
                if !versions.is_empty() && !versions.iter().any(|v| LEGACY.contains(v)) {
                    return Err(Unconnected::because(
                        Trouble::Unspoken,
                        format!("speaks only {}, which dotori does not", versions.join(", ")),
                    ));
                }
            }
            Err(failure @ Failure::Unsent(_)) => {
                return Err(failure.unconnected("server/discover"));
            }
            Err(failure) if failure.wants_login() => {
                return Err(failure.unconnected("server/discover"));
            }
            Err(failure) => match failure.modern() {
                Some((UNSUPPORTED_VERSION, data)) => {
                    let supported: Vec<&str> = data
                        .get("supported")
                        .and_then(Value::as_array)
                        .map(|versions| versions.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    if !supported.iter().any(|v| LEGACY.contains(v)) {
                        return Err(Unconnected::because(
                            Trouble::Unspoken,
                            format!(
                                "speaks only {}, which dotori does not",
                                supported.join(", ")
                            ),
                        ));
                    }
                }
                Some(_) => return Err(failure.unconnected("server/discover")),
                None => {}
            },
        }
        self.handshake().await
    }

    async fn handshake(&self) -> Result<(), Unconnected> {
        if let Some(link) = self.link.lock().await.as_mut() {
            link.set_era(Era::Legacy(String::from(LEGACY[0])));
        }
        let reply = self
            .exchange(
                "initialize",
                json!({
                    "protocolVersion": LEGACY[0],
                    "capabilities": {},
                    "clientInfo": { "name": "dotori", "version": env!("CARGO_PKG_VERSION") },
                }),
                Vec::new(),
                CALL_WAIT,
            )
            .await
            .map_err(|failure| failure.unconnected("initialize"))?;
        self.named_icon(&reply);
        let agreed = reply
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or(LEGACY[0]);
        if !LEGACY.contains(&agreed) {
            return Err(Unconnected::because(
                Trouble::Unspoken,
                format!("speaks only {agreed}, which dotori does not"),
            ));
        }
        if let Some(Link::Http { era, .. } | Link::Command { era, .. }) =
            self.link.lock().await.as_mut()
        {
            *era = Era::Legacy(agreed.to_owned());
        }
        self.notify("notifications/initialized", json!({}))
            .await
            .map_err(Unconnected::from)
    }

    fn named_icon(&self, reply: &Value) {
        if let Ok(mut icon) = self.icon.lock() {
            *icon = reply.get("serverInfo").and_then(shown_icon);
        }
    }

    async fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        let mut link = self.link.lock().await;
        let link = link.as_mut().ok_or("not connected")?;
        let params = if *link.era() == Era::Modern {
            meta(params)
        } else {
            params
        };
        let message = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        match link {
            Link::Http {
                client,
                session_id,
                era,
            } => {
                let bearer = match &self.config.reach {
                    Reach::Http {
                        auth: Auth::Token(token),
                        ..
                    } => Some(token.expose().clone()),
                    _ => self
                        .login()
                        .and_then(Login::kept)
                        .map(|kept| kept.access_token.expose().clone()),
                };
                let request = self.post(
                    client,
                    session_id.as_ref(),
                    era,
                    method,
                    &message,
                    bearer.as_deref(),
                )?;
                request.send().await.map_err(|error| error.to_string())?;
                Ok(())
            }
            Link::Command { input, .. } => input
                .lock()
                .await
                .write_all(format!("{message}\n").as_bytes())
                .await
                .map_err(|error| error.to_string()),
        }
    }

    fn post(
        &self,
        client: &reqwest::Client,
        session_id: Option<&Secret<String>>,
        era: &Era,
        method: &str,
        message: &Value,
        bearer: Option<&str>,
    ) -> Result<reqwest::RequestBuilder, String> {
        let Reach::Http { url, .. } = &self.config.reach else {
            return Err(String::from("not an HTTP server"));
        };
        let mut request = client
            .post(url)
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .header(PROTOCOL, era.version())
            .body(message.to_string());
        if let Some(bearer) = bearer {
            request = request.bearer_auth(bearer);
        }
        if let Some(session_id) = session_id {
            request = request.header(SESSION, session_id.expose());
        }
        if *era == Era::Modern && !method.is_empty() {
            request = request.header(METHOD, header_value(method));
        }
        Ok(request)
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
        headers: Vec<(String, String)>,
    ) -> Result<Value, Failure> {
        let mut params = params;
        for _ in 0..RETRIES {
            let result = self
                .exchange(method, params.clone(), headers.clone(), CALL_WAIT)
                .await?;
            match result.get("resultType").and_then(Value::as_str) {
                None | Some("complete") => return Ok(result),
                Some("input_required") if result.get("inputRequests").is_none() => {
                    let Some(state) = result.get("requestState").cloned() else {
                        return Err(Failure::Other(format!(
                            "{method}: the server asked again with nothing to send"
                        )));
                    };
                    if let Some(params) = params.as_object_mut() {
                        params.insert(String::from("requestState"), state);
                    }
                }
                Some("input_required" | "task") if method == "tools/call" => return Ok(result),
                Some("input_required") => {
                    return Err(Failure::Other(format!(
                        "{method}: the server asks the owner for input, which dotori gives only \
                         to a tool call"
                    )));
                }
                Some(other) => {
                    return Err(Failure::Other(format!(
                        "{method}: the server answered with an unknown result `{other}`"
                    )));
                }
            }
        }
        Err(Failure::Other(format!(
            "{method}: the server kept asking to be asked again"
        )))
    }

    async fn exchange(
        &self,
        method: &str,
        params: Value,
        headers: Vec<(String, String)>,
        wait: Duration,
    ) -> Result<Value, Failure> {
        let first = self
            .exchange_as(method, params.clone(), headers.clone(), wait, false)
            .await;
        let last = match first {
            Err(Failure::Status { status: 401, .. }) if self.refreshable() => {
                self.exchange_as(method, params, headers, wait, true).await
            }
            other => other,
        };
        if let Err(failure) = &last
            && failure.wants_login()
        {
            self.states.turn_away(&self.config.name);
        }
        last
    }

    fn login(&self) -> Option<&Login> {
        match &self.config.reach {
            Reach::Http {
                auth: Auth::Login(login),
                ..
            } => Some(login),
            _ => None,
        }
    }

    fn refreshable(&self) -> bool {
        self.login()
            .and_then(Login::kept)
            .is_some_and(|kept| kept.refresh_token.is_some())
    }

    async fn bearer(&self, refresh_now: bool) -> Option<String> {
        let Reach::Http { auth, .. } = &self.config.reach else {
            return None;
        };
        match auth {
            Auth::None => None,
            Auth::Token(token) => Some(token.expose().clone()),
            Auth::Login(login) => login.bearer(refresh_now).await,
        }
    }

    async fn exchange_as(
        &self,
        method: &str,
        params: Value,
        headers: Vec<(String, String)>,
        wait: Duration,
        refresh_now: bool,
    ) -> Result<Value, Failure> {
        let bearer = self.bearer(refresh_now).await;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut link = self.link.lock().await;
        let Some(open) = link.as_mut() else {
            return Err(Failure::Unsent(String::from("not connected")));
        };
        let modern = *open.era() == Era::Modern;
        let params = if modern { meta(params) } else { params };
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = match open {
            Link::Http {
                client,
                session_id,
                era,
            } => {
                let mut request = self
                    .post(
                        client,
                        session_id.as_ref(),
                        era,
                        method,
                        &message,
                        bearer.as_deref(),
                    )
                    .map_err(Failure::Other)?;
                for (name, value) in &headers {
                    request = request.header(name.as_str(), value.as_str());
                }
                let had_session = session_id.is_some();
                let client = client.clone();
                let session_id = session_id.clone();
                let era = era.clone();
                drop(link);
                let response = request.send().await.map_err(|error| {
                    if error.is_connect() {
                        Failure::Unsent(error.to_string())
                    } else {
                        Failure::Other(error.to_string())
                    }
                })?;
                let status = response.status();
                let challenge = response
                    .headers()
                    .get(reqwest::header::WWW_AUTHENTICATE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(oauth::challenge)
                    .map(Box::new);
                if !modern
                    && let Some(given) = response
                        .headers()
                        .get(SESSION)
                        .and_then(|value| value.to_str().ok())
                    && let Some(Link::Http { session_id, .. }) = self.link.lock().await.as_mut()
                {
                    *session_id = Some(Secret::from(given));
                }
                if status == reqwest::StatusCode::NOT_FOUND && had_session {
                    return Err(Failure::Unsent(String::from(
                        "the server forgot this session",
                    )));
                }
                let kind = response
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                let found = if kind.starts_with("text/event-stream") {
                    let answer = |request: Value| {
                        let bearer = bearer.clone();
                        let client = client.clone();
                        let session_id = session_id.clone();
                        let era = era.clone();
                        async move {
                            if let Ok(post) = self.post(
                                &client,
                                session_id.as_ref(),
                                &era,
                                "",
                                &request,
                                bearer.as_deref(),
                            ) {
                                let _ = post.send().await;
                            }
                        }
                    };
                    read_events(response, id, answer).await
                } else {
                    let text = response
                        .text()
                        .await
                        .map_err(|error| Failure::Other(error.to_string()))?;
                    serde_json::from_str(&text).ok()
                };
                if !status.is_success() {
                    return Err(Failure::Status {
                        status: status.as_u16(),
                        body: found,
                        challenge,
                    });
                }
                found.ok_or_else(|| Failure::Other(format!("gave no answer to {method}")))?
            }
            Link::Command { input, waiting, .. } => {
                let (tx, rx) = oneshot::channel();
                match waiting.lock().expect("unpoisoned").as_mut() {
                    Some(waiting) => waiting.insert(id, tx),
                    None => return Err(Failure::Unsent(String::from("the server stopped"))),
                };
                let input = Arc::clone(input);
                let waiting = Arc::clone(waiting);
                drop(link);
                if let Err(error) = input
                    .lock()
                    .await
                    .write_all(format!("{message}\n").as_bytes())
                    .await
                {
                    if let Some(waiting) = waiting.lock().expect("unpoisoned").as_mut() {
                        waiting.remove(&id);
                    }
                    return Err(Failure::Unsent(format!("the server stopped: {error}")));
                }
                match time::timeout(wait, rx).await {
                    Ok(Ok(answer)) => answer,
                    Ok(Err(_)) => return Err(Failure::Other(String::from("the server stopped"))),
                    Err(_) => {
                        if let Some(waiting) = waiting.lock().expect("unpoisoned").as_mut() {
                            waiting.remove(&id);
                        }
                        let params = json!({ "requestId": id, "reason": "no answer in time" });
                        let params = if modern { meta(params) } else { params };
                        let cancel = json!({
                            "jsonrpc": "2.0",
                            "method": "notifications/cancelled",
                            "params": params,
                        });
                        let _ = input
                            .lock()
                            .await
                            .write_all(format!("{cancel}\n").as_bytes())
                            .await;
                        return Err(Failure::Late);
                    }
                }
            }
        };
        match rpc_error(&answer) {
            Some((code, message, data)) => Err(Failure::Rpc {
                code,
                message,
                data,
            }),
            None => Ok(answer.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    async fn call(&self, remote_name: &str, arguments: Value) -> Result<String, String> {
        self.call_round(remote_name, &arguments, None).await
    }

    async fn call_round(
        &self,
        remote_name: &str,
        arguments: &Value,
        answered: Option<(Value, Option<Value>)>,
    ) -> Result<String, String> {
        let mirrors = self
            .specs
            .iter()
            .find(|spec| spec.remote_name == remote_name)
            .map_or(&[][..], |spec| &spec.headers[..]);
        let mut params = json!({ "name": remote_name, "arguments": arguments });
        if let Some((responses, state)) = answered {
            params["inputResponses"] = responses;
            if let Some(state) = state {
                params["requestState"] = state;
            }
        }
        let mut headers = Vec::new();
        if self.speaks_modern_http().await {
            headers.push((String::from(NAME), header_value(remote_name)));
            for mirrored in mirrors {
                if let Some(value) = mirrored_value(arguments, &mirrored.path) {
                    headers.push((mirrored.header.clone(), value));
                }
            }
        }
        let first = self
            .request("tools/call", params.clone(), headers.clone())
            .await;
        let result = match first {
            Err(Failure::Unsent(why)) => {
                self.open().await.map_err(|again| {
                    format!("not delivered: {why}; reconnecting failed: {}", again.why)
                })?;
                self.request("tools/call", params, headers)
                    .await
                    .map_err(|failure| failure.say("tools/call"))?
            }
            other => other.map_err(|failure| failure.say("tools/call"))?,
        };
        match result.get("resultType").and_then(Value::as_str) {
            Some("input_required") => {
                let questions = asking::questions(result.get("inputRequests"), &[])?;
                Ok(self.ask_owner(
                    remote_name,
                    arguments,
                    result.get("requestState").cloned(),
                    questions,
                    None,
                ))
            }
            Some("task") => self.follow(remote_name, arguments, result, &[]).await,
            _ => finished(&result),
        }
    }

    async fn speaks_modern_http(&self) -> bool {
        self.link
            .lock()
            .await
            .as_ref()
            .is_some_and(|link| *link.era() == Era::Modern && matches!(link, Link::Http { .. }))
    }

    fn ask_owner(
        &self,
        remote_name: &str,
        arguments: &Value,
        state: Option<Value>,
        questions: Vec<asking::Question>,
        task: Option<String>,
    ) -> String {
        let tool = ToolName::relayed(&self.config.name, remote_name)
            .map(|name| name.to_string())
            .unwrap_or_default();
        let answer_tool = ToolName::relayed(&self.config.name, ANSWER.as_str())
            .map(|name| name.to_string())
            .unwrap_or_default();
        let id = self.pending.put(asking::Asked::new(
            remote_name,
            arguments,
            state,
            questions.clone(),
            task,
        ));
        asking::told(&self.config.name, &tool, &answer_tool, &id, &questions)
    }

    async fn follow(
        &self,
        remote_name: &str,
        arguments: &Value,
        first: Value,
        answered: &[String],
    ) -> Result<String, String> {
        let Some(task_id) = first
            .get("taskId")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Err(String::from(
                "tools/call: the server made a task without an id",
            ));
        };
        let headers = vec![(String::from(NAME), header_value(&task_id))];
        let started = Instant::now();
        let mut task = first;
        loop {
            match task
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("working")
            {
                "completed" => return finished(task.get("result").unwrap_or(&Value::Null)),
                "failed" => {
                    return Err(task
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("the server's task failed")
                        .to_owned());
                }
                "cancelled" => return Err(String::from("the server cancelled the task")),
                "input_required" => {
                    let open = asking::questions(task.get("inputRequests"), answered)?;
                    if !open.is_empty() {
                        return Ok(self.ask_owner(
                            remote_name,
                            arguments,
                            None,
                            open,
                            Some(task_id),
                        ));
                    }
                }
                _ => {}
            }
            if started.elapsed() > TASK_WAIT {
                let _ = self
                    .request(
                        "tasks/cancel",
                        json!({ "taskId": task_id }),
                        headers.clone(),
                    )
                    .await;
                return Err(String::from(
                    "the server's task ran too long, so dotori cancelled it",
                ));
            }
            let every = task
                .get("pollIntervalMs")
                .and_then(Value::as_u64)
                .map_or(TASK_POLL, Duration::from_millis)
                .clamp(TASK_POLL_FASTEST, TASK_POLL_SLOWEST);
            time::sleep(every).await;
            task = self
                .request("tasks/get", json!({ "taskId": task_id }), headers.clone())
                .await
                .map_err(|failure| failure.say("tasks/get"))?;
        }
    }

    async fn answered(&self, arguments: &Value) -> Result<String, String> {
        let id = arguments
            .get("request")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Some(asked) = self.pending.take(id) else {
            return Err(format!(
                "no question `{id}` waits; it was answered already or waited too long"
            ));
        };
        let answers = arguments.get("answers").cloned().unwrap_or(Value::Null);
        let responses = match asking::responses(&asked.questions, &answers) {
            Ok(responses) => responses,
            Err(why) => {
                self.pending.put_back(id, asked);
                return Err(why);
            }
        };
        match &asked.task {
            Some(task_id) => {
                let headers = vec![(String::from(NAME), header_value(task_id))];
                self.request(
                    "tasks/update",
                    json!({ "taskId": task_id, "inputResponses": responses }),
                    headers,
                )
                .await
                .map_err(|failure| failure.say("tasks/update"))?;
                let keys: Vec<String> =
                    asked.questions.iter().map(|(key, _)| key.clone()).collect();
                self.follow(
                    &asked.remote_name,
                    &asked.arguments,
                    json!({ "taskId": task_id, "status": "working" }),
                    &keys,
                )
                .await
            }
            None => {
                self.call_round(
                    &asked.remote_name,
                    &asked.arguments,
                    Some((responses, asked.state.clone())),
                )
                .await
            }
        }
    }
}

fn finished(result: &Value) -> Result<String, String> {
    let text = result_text(result);
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(text);
    }
    Ok(text)
}

async fn read_lines(
    output: tokio::process::ChildStdout,
    waiting: Waiting,
    input: Arc<Mutex<ChildStdin>>,
) {
    let mut lines = BufReader::new(output);
    loop {
        let mut bytes = Vec::new();
        match (&mut lines).take(LINE).read_until(b'\n', &mut bytes).await {
            Ok(0) | Err(_) => {
                waiting.lock().expect("unpoisoned").take();
                return;
            }
            Ok(_) => {}
        }
        let Ok(message) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if message.get("method").is_some() {
            if let Some(answer) = answer_to_server(&message) {
                let _ = input
                    .lock()
                    .await
                    .write_all(format!("{answer}\n").as_bytes())
                    .await;
            }
            continue;
        }
        let Some(id) = message.get("id").and_then(Value::as_u64) else {
            continue;
        };
        if let Some(waiter) = waiting
            .lock()
            .expect("unpoisoned")
            .as_mut()
            .and_then(|waiting| waiting.remove(&id))
        {
            let _ = waiter.send(message);
        }
    }
}

async fn read_events<F, Fut>(mut response: reqwest::Response, id: u64, answer: F) -> Option<Value>
where
    F: Fn(Value) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut pending = String::new();
    loop {
        while let Some(end) = pending.find("\n\n") {
            let event: String = pending.drain(..end + 2).collect();
            if let Some(message) = event_message(&event) {
                if message.get("method").is_some() {
                    if let Some(reply) = answer_to_server(&message) {
                        answer(reply).await;
                    }
                } else if message.get("id").and_then(Value::as_u64) == Some(id) {
                    return Some(message);
                }
            }
        }
        match response.chunk().await {
            Ok(Some(chunk)) => pending.push_str(&String::from_utf8_lossy(&chunk).replace('\r', "")),
            _ => {
                pending.push_str("\n\n");
                return event_message(&pending)
                    .filter(|message| message.get("id").and_then(Value::as_u64) == Some(id));
            }
        }
    }
}

fn event_message(event: &str) -> Option<Value> {
    let data: Vec<&str> = event
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|line| line.strip_prefix(' ').unwrap_or(line))
        .collect();
    if data.is_empty() {
        return None;
    }
    serde_json::from_str(&data.join("\n")).ok()
}

struct Relayed {
    remote: Arc<Remote>,
    at: usize,
}

impl Relayed {
    fn spec(&self) -> &Spec {
        &self.remote.specs[self.at]
    }
}

struct Answering {
    remote: Arc<Remote>,
    name: ToolName,
    description: String,
}

impl Tool for Answering {
    fn name(&self) -> ToolName {
        self.name.clone()
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "request": {
                    "type": "string",
                    "description": "The request id dotori gave when the server asked.",
                },
                "answers": {
                    "type": "object",
                    "description": "For each key the server asked: {\"action\": \"accept\", \"content\": {...}} with the owner's values, or {\"action\": \"decline\"} or {\"action\": \"cancel\"}.",
                    "additionalProperties": { "type": "object" },
                },
            },
            "required": ["request", "answers"],
        })
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move { self.remote.answered(&arguments).await })
    }
}

impl Tool for Relayed {
    fn name(&self) -> ToolName {
        self.spec().name.clone()
    }

    fn description(&self) -> &str {
        &self.spec().description
    }

    fn input_schema(&self) -> Value {
        self.spec().schema.clone()
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(self.remote.call(&self.spec().remote_name, arguments))
    }

    fn only_reads(&self) -> bool {
        self.spec().only_reads
    }
}

#[cfg(test)]
#[path = "relay.test.rs"]
mod tests;
