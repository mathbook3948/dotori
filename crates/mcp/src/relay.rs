//! MCP servers made elsewhere, relayed through dotori's own server so every session sees one
//! server. A server is reached over Streamable HTTP or started as a command that speaks over its
//! standard input and output. Its tools appear as `<server>__<tool>`.
//!
//! dotori speaks the stateless revision first and falls back to the `initialize` handshake of an
//! older revision when the server does not know it.

mod asking;
mod calls;
mod link;
mod messages;
mod states;

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Duration;

use dotori_core::clock::now_ms;
use dotori_core::tool::ToolName;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;
use tokio::sync::Mutex;
use tokio::time;

use crate::Tool;
use crate::oauth;
use crate::oauth::Credential;
use crate::oauth::RefreshFailed;
use crate::oauth::Store;
use calls::Answering;
use calls::Relayed;
use link::Link;
use messages::Era;
use messages::Mirrored;
use messages::mirrored;
use messages::only_reads;

pub use messages::shown_icon;
pub use states::State;
pub use states::States;
pub use states::Trouble;
pub use states::Unconnected;

/// The stateless revision, asked for first.
pub const MODERN: &str = "2026-07-28";
/// The handshake revisions dotori still speaks, newest first.
pub const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const CONNECT_WAIT: Duration = Duration::from_secs(15);
const PAGES: usize = 20;
const NEEDS_LOGIN: &str = "needs a login";
const ANSWER: ToolName = ToolName::own("answer_question");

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
        let all = || self.servers.iter().flat_map(|server| &server.tools);
        let mut shared: Vec<ToolName> = Vec::new();
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for tool in all() {
            let name = tool.name();
            if all().filter(|other| other.name() == name).count() == 1 {
                tools.push(Arc::clone(tool));
            } else if !shared.contains(&name) {
                shared.push(name);
            }
        }
        let failed = shared
            .iter()
            .map(|name| format!("{name}: more than one server has it"))
            .collect();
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
}

#[cfg(test)]
#[path = "relay.test.rs"]
mod tests;
