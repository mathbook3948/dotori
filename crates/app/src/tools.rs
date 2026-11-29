//! The MCP server process. The daemon starts it as a child, reads its address from the first
//! line it prints, and stops it by closing its input.

use std::env;
use std::fmt;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::sub_session::cli::McpAddress;
use dotori_connectors::sub_session::cli::McpServer;
use dotori_connectors::tool::mcp::McpTools;
use dotori_core::BoxFuture;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::Tool;
use dotori_mcp::browser::Browser;
use dotori_mcp::browser::BrowserConfig;
use dotori_mcp::browser::Logins;
use dotori_mcp::fetch::WebFetch;
use dotori_mcp::memory::Embedding;
use dotori_mcp::memory::Memory;
use dotori_mcp::memory::MemoryConfig;
use dotori_mcp::relay::RelaySet;
use dotori_mcp::screen::Screen;
use dotori_mcp::server::PATH;
use dotori_mcp::server::Server;
use serde::Deserialize;
use serde::Serialize;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::process::Child;
use tokio::process::Command;
use tokio::sync::Mutex;
use tokio::sync::RwLock;
use tokio::time;

use crate::accounts::VaultAccounts;
use crate::door;
use crate::door::Door;
use crate::home::Home;
use crate::language;
use crate::live;
use crate::live::Looked;
use crate::settings::Settings;
use crate::vault;
use crate::vault::Vault;
use crate::window::stamp;

const START_WAIT: Duration = Duration::from_secs(30);
const RELAY_LOOK: Duration = Duration::from_secs(1);
const LIST_WAIT: Duration = Duration::from_secs(5);

/// Where the MCP server listens, as its first line of output: the tools every session and coding
/// agent shares, and on a port and token of their own, which only the daemon reads here, the
/// browser tools for the main session alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listening {
    pub(crate) port: u16,
    pub(crate) token: String,
    pub(crate) owner_port: u16,
    pub(crate) owner_token: String,
}

/// `dotori mcp`: serves the shared tools until its input closes.
/// Whether this PC holds `job` now, as the daemon wrote. Without the file, this PC alone does
/// everything.
pub(crate) fn holds_job(jobs: &std::path::Path, job: &str) -> bool {
    std::fs::read_to_string(jobs)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|jobs| jobs.get(job).and_then(serde_json::Value::as_bool))
        .unwrap_or(true)
}

fn search_embedding(settings: &Settings, vault: &Vault, home: &Home) -> Option<Embedding> {
    settings
        .search_embedding(vault::lookup(vault), language::current(), home.models())
        .map(Some)
        .unwrap_or_else(|error| {
            eprintln!("dotori: memory search matches words only: {error}");
            None
        })
}

async fn follow_embedding(memory: Arc<Memory>, home: Home, vault: Arc<Vault>) {
    let path = home.settings();
    let mut seen = None;
    loop {
        time::sleep(Duration::from_secs(1)).await;
        let now = {
            let path = path.clone();
            let vault = Arc::clone(&vault);
            tokio::task::spawn_blocking(move || (stamp(&path), vault.changes().ok()))
                .await
                .ok()
        };
        if now.is_none() || now == seen {
            continue;
        }
        seen = now;
        let (home, vault) = (home.clone(), Arc::clone(&vault));
        let embedding = tokio::task::spawn_blocking(move || {
            let settings = match Settings::load(&home.settings()) {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!(
                        "dotori: the changed settings do not read, so memory search keeps its embedding: {error}"
                    );
                    return None;
                }
            };
            language::choose(language::saved(&home.settings()));
            Some(search_embedding(&settings, &vault, &home))
        })
        .await
        .ok()
        .flatten();
        if let Some(embedding) = embedding {
            memory.use_embedding(embedding);
        }
    }
}

pub(crate) async fn serve(home: Home) -> Result<(), String> {
    crate::daemon::keep_to_itself();
    let vault = Arc::new(Vault::new(&home.root));
    let relayed_at = live::looked(&home.settings(), &vault);
    let settings = Settings::load(&home.settings())?;
    let chosen = settings.browser.clone().unwrap_or_default();
    let (screen, asks) = Screen::new();
    let browser = Browser::with_screen(
        BrowserConfig {
            executable: chosen.path,
            downloads: home.chrome(),
            profile: home.browser(),
            hidden_env: vault::secret_names(&settings, &vault),
            logins: Some(Logins {
                out: home.logins_out(),
                into: home.logins_in(),
            }),
            accounts: Some(Arc::new(VaultAccounts {
                vault: Arc::clone(&vault),
            })),
        },
        Arc::clone(&screen),
        asks,
    );
    {
        let jobs = home.jobs();
        tokio::spawn(
            Arc::clone(&browser)
                .share_logins(move || holds_job(&jobs, "browser") && holds_job(&jobs, "linked")),
        );
    }
    let shown = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| error.to_string())?;
    let screen_door = Door {
        port: shown
            .local_addr()
            .map_err(|error| error.to_string())?
            .port(),
        token: door::token()?,
    };
    screen_door.write(&home.screen())?;
    tokio::spawn(screen.serve(shown, screen_door.token));
    let mut base: Vec<Arc<dyn Tool>> = vec![Arc::new(WebFetch::new()?)];
    base.extend(browser.tools().into_iter().map(Arc::from));
    language::choose(language::saved(&home.settings()));
    let embedding = search_embedding(&settings, &vault, &home);
    let memory = Memory::new(MemoryConfig {
        record: home.record(),
        index: home.search_index(),
        dictionaries: home.dictionaries(),
        embedding,
        jobs: Some(home.jobs()),
    });
    base.extend(memory.tools().into_iter().map(Arc::from));
    tokio::spawn(follow_embedding(
        Arc::clone(&memory),
        home.clone(),
        Arc::clone(&vault),
    ));
    let owner_base: Vec<Arc<dyn Tool>> = browser.owner_tools().into_iter().map(Arc::from).collect();
    let hidden = vault::secret_names(&settings, &vault);
    let mut connected = RelaySet::default();
    for problem in connect_relays(&mut connected, &settings, &vault, &hidden).await {
        eprintln!("dotori: an MCP server is left out: {problem}");
    }
    let token = door::token()?;
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| error.to_string())?;
    let port = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let owner_token = door::token()?;
    let owner_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| error.to_string())?;
    let owner_port = owner_listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();
    let shared = Server::new(token.clone(), together(&base, &connected));
    let shared_tools = shared.tools();
    let owner = Server::new(owner_token.clone(), owner_base);
    let line = serde_json::to_string(&Listening {
        port,
        token: token.clone(),
        owner_port,
        owner_token: owner_token.clone(),
    })
    .map_err(|error| error.to_string())?;
    let mut out = tokio::io::stdout();
    out.write_all(format!("{line}\n").as_bytes())
        .await
        .map_err(|error| error.to_string())?;
    out.flush().await.map_err(|error| error.to_string())?;
    tokio::spawn(watch_relays(Relays {
        home: home.clone(),
        vault: Arc::clone(&vault),
        base,
        shared: shared_tools,
        connected,
        seen: Some(relayed_at),
    }));
    let mut input = tokio::io::stdin();
    let mut sink = Vec::new();
    tokio::select! {
        () = shared.serve(listener) => {}
        () = owner.serve(owner_listener) => {}
        _ = input.read_to_end(&mut sink) => {}
    }
    Ok(())
}

async fn connect_relays(
    connected: &mut RelaySet,
    settings: &Settings,
    vault: &Vault,
    hidden: &[String],
) -> Vec<String> {
    let key = vault::lookup(vault);
    let (shared, wrong) = settings.relays(&key, false, hidden);
    let failed = connected.connect(shared).await;
    wrong.into_iter().chain(failed).collect()
}

fn together(base: &[Arc<dyn Tool>], relays: &RelaySet) -> Vec<Arc<dyn Tool>> {
    let mut tools = base.to_vec();
    tools.extend(relays.tools());
    tools
}

struct Relays {
    home: Home,
    vault: Arc<Vault>,
    base: Vec<Arc<dyn Tool>>,
    shared: Arc<RwLock<Vec<Arc<dyn Tool>>>>,
    connected: RelaySet,
    seen: Option<Looked>,
}

async fn watch_relays(mut relays: Relays) {
    loop {
        time::sleep(RELAY_LOOK).await;
        let now = live::looked(&relays.home.settings(), &relays.vault);
        if relays.seen.as_ref() == Some(&now) {
            continue;
        }
        let Ok(settings) = Settings::load(&relays.home.settings()) else {
            continue;
        };
        relays.seen = Some(now);
        let hidden = vault::secret_names(&settings, &relays.vault);
        let key = vault::lookup(&relays.vault);
        let (wanted, wrong) = settings.relays(&key, false, &hidden);
        if relays.connected.retire(&wanted) {
            *relays.shared.write().await = together(&relays.base, &relays.connected);
        }
        let failed = relays.connected.connect(wanted).await;
        for problem in wrong.into_iter().chain(failed) {
            eprintln!("dotori: an MCP server is left out: {problem}");
        }
        *relays.shared.write().await = together(&relays.base, &relays.connected);
    }
}

/// The shared tools of a `dotori mcp` child. A child that died is started again before the next
/// call, so a crash costs one restart rather than every later call.
pub(crate) struct SharedTools {
    specs: std::sync::Mutex<Vec<ToolSpec>>,
    owner_specs: std::sync::Mutex<Vec<ToolSpec>>,
    running: Mutex<Running>,
}

struct Running {
    child: Child,
    tools: Arc<McpTools>,
    owner: Arc<McpTools>,
    address: McpAddress,
}

/// The browser tools of the `dotori mcp` child that only the main session gets, reached on the
/// child's second port with a token no coding agent is given.
pub(crate) struct OwnerTools {
    shared: Arc<SharedTools>,
}

impl Toolbox for OwnerTools {
    fn specs(&self) -> Vec<ToolSpec> {
        self.shared
            .owner_specs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<String, ToolError>> {
        Box::pin(async move {
            let owner = self
                .shared
                .current()
                .await
                .map_err(|detail| ToolError { detail })?
                .2;
            owner.run(call).await
        })
    }
}

impl fmt::Debug for SharedTools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedTools").finish_non_exhaustive()
    }
}

impl SharedTools {
    pub(crate) async fn start() -> Result<Self, String> {
        let running = launch().await?;
        Ok(Self {
            specs: std::sync::Mutex::new(running.tools.specs()),
            owner_specs: std::sync::Mutex::new(running.owner.specs()),
            running: Mutex::new(running),
        })
    }

    /// Reads the tools the server lists now, which change when a connector is added or removed.
    /// It never starts a stopped server again, and it never waits behind a call that is doing
    /// so: the next real call starts it.
    pub(crate) async fn refresh(&self) -> Result<(), String> {
        let (tools, owner) = {
            let mut running = self
                .running
                .try_lock()
                .map_err(|_| String::from("the tool server is busy"))?;
            if !matches!(running.child.try_wait(), Ok(None)) {
                return Err(String::from("the tool server stopped"));
            }
            (Arc::clone(&running.tools), Arc::clone(&running.owner))
        };
        let listed = async { Ok::<_, String>((tools.listed().await?, owner.listed().await?)) };
        let (specs, owner_specs) = time::timeout(LIST_WAIT, listed)
            .await
            .map_err(|_| String::from("the tool server did not list its tools in time"))??;
        *self
            .specs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = specs;
        *self
            .owner_specs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = owner_specs;
        Ok(())
    }

    /// The tools only the main session gets.
    pub(crate) fn owner(self: &Arc<Self>) -> Arc<dyn Toolbox> {
        Arc::new(OwnerTools {
            shared: Arc::clone(self),
        })
    }

    async fn current(&self) -> Result<(Arc<McpTools>, McpAddress, Arc<McpTools>), String> {
        let mut running = self.running.lock().await;
        if !matches!(running.child.try_wait(), Ok(None)) {
            *running = launch().await.map_err(|error| {
                format!("the tool server stopped and did not start again: {error}")
            })?;
        }
        Ok((
            Arc::clone(&running.tools),
            running.address.clone(),
            Arc::clone(&running.owner),
        ))
    }

    async fn call(&self, call: ToolCall) -> Result<String, ToolError> {
        let (tools, _, _) = self
            .current()
            .await
            .map_err(|detail| ToolError { detail })?;
        tools.run(call).await
    }
}

impl McpServer for SharedTools {
    fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>> {
        Box::pin(async { self.current().await.map(|(_, address, _)| address) })
    }
}

impl Toolbox for SharedTools {
    fn specs(&self) -> Vec<ToolSpec> {
        self.specs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<String, ToolError>> {
        Box::pin(self.call(call))
    }
}

async fn launch() -> Result<Running, String> {
    if cfg!(test) {
        return Err(String::from("tests never start the MCP server"));
    }
    let exe = env::current_exe().map_err(|error| error.to_string())?;
    let mut child = Command::new(exe)
        .arg("mcp")
        .env("MIMALLOC_PURGE_DELAY", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start the MCP server: {error}"))?;
    let stdout = child.stdout.take().ok_or("the MCP server has no output")?;
    let mut reader = BufReader::new(stdout);
    let mut first = String::new();
    let read = time::timeout(START_WAIT, reader.read_line(&mut first))
        .await
        .map_err(|_| String::from("the MCP server did not start in time"))?
        .map_err(|error| error.to_string())?;
    if read == 0 {
        return Err(String::from("the MCP server ended at once"));
    }
    tokio::spawn(async move {
        let _ = tokio::io::copy(&mut reader, &mut tokio::io::sink()).await;
    });
    let listening: Listening = serde_json::from_str(first.trim())
        .map_err(|error| format!("the MCP server said `{}`: {error}", first.trim()))?;
    let url = format!("http://127.0.0.1:{}{PATH}", listening.port);
    let address = McpAddress {
        url: url.clone(),
        token: listening.token.clone(),
    };
    let tools = McpTools::connect(url, listening.token).await?;
    let owner = McpTools::connect(
        format!("http://127.0.0.1:{}{PATH}", listening.owner_port),
        listening.owner_token,
    )
    .await?;
    Ok(Running {
        child,
        tools: Arc::new(tools),
        owner: Arc::new(owner),
        address,
    })
}

#[cfg(all(test, unix))]
#[path = "tools.test.rs"]
mod tests;
