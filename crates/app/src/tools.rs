//! The MCP server process. The daemon starts it as a child, hands it the daemon's channel as the
//! first line of its input, reads its address from the first line it prints, and stops it by
//! closing its input.

use std::fmt;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::agent::McpAddress;
use dotori_connectors::agent::McpServer;
use dotori_connectors::tool::mcp::McpTools;
use dotori_core::BoxFuture;
use dotori_core::lock::locked;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::Tool;
use dotori_mcp::browser::Browser;
use dotori_mcp::browser::BrowserConfig;
use dotori_mcp::browser::FILL_LOGIN;
use dotori_mcp::browser::ScreenshotTool;
use dotori_mcp::browser::owner_wait;
use dotori_mcp::daemon_channel::Ask;
use dotori_mcp::daemon_channel::Listed;
use dotori_mcp::daemon_channel::OnAnotherPc;
use dotori_mcp::daemon_channel::ThroughDaemon;
use dotori_mcp::daemon_channel::ask;
use dotori_mcp::fetch::WebFetch;
use dotori_mcp::intranet::OwnerNamed;
use dotori_mcp::memory::MemorySearch;
use dotori_mcp::relay::RelaySet;
use dotori_mcp::screen::Screen;
use dotori_mcp::server::PATH;
use dotori_mcp::server::Server;
use dotori_mcp::server::Tools;
use dotori_mcp::skills::ReadSkill;
use dotori_secret::Secret;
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
use tokio::time;
use uuid::Uuid;

use crate::accounts::VaultAccounts;
use crate::browser_route::InTab;
use crate::connector_states;
use crate::document::DocumentTool;
use crate::door;
use crate::door::Door;
use crate::door::Name;
use crate::home::Home;
use crate::keychain;
use crate::live;
use crate::live::Looked;
use crate::owner_words::OwnerWords;
use crate::pc_store::PcStore;
use crate::pc_store::Relayer;
use crate::peers;
use crate::relay_retries::Retries;
use crate::screen_relay::BrowserScreen;
use crate::settings::Settings;
use crate::vault;
use crate::vault::Vault;

const START_WAIT: Duration = Duration::from_secs(30);
const RELAY_LOOK: Duration = Duration::from_secs(1);
/// How often the relays look for logins about to end. Well under the time before the end that
/// a login is refreshed, so the PC that refreshes is never late.
pub(crate) const FRESH_LOOK: Duration = Duration::from_secs(30);
const LIST_WAIT: Duration = Duration::from_secs(5);
const A_RUN: &str = "listing";

/// Where the MCP server listens, as its first line of output: the tools every session and coding
/// agent shares, whose browser tools go through the daemon, and on a port and token of their own,
/// which only the daemon reads here, the browser tools as this PC's browser runs them, and the
/// browser's screen. Only the daemon that started the server hears it, so these live exactly as
/// long as the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listening {
    pub(crate) port: u16,
    pub(crate) token: Secret<String>,
    pub(crate) owner_port: u16,
    pub(crate) owner_token: Secret<String>,
    pub(crate) screen: Door,
}

/// Whether this PC holds `job` now, as the daemon said. Before it said, this PC alone does
/// everything.
pub(crate) fn holds_job(store: &PcStore, job: &str) -> bool {
    store.job(job).ok().flatten().unwrap_or(true)
}

/// What the daemon tells the MCP server on the first line of its input.
#[derive(Serialize, Deserialize)]
struct Given {
    daemon: Door,
    keys: Vec<keychain::Handed>,
}

/// `dotori mcp`: serves the shared tools until its input closes.
pub(crate) async fn serve(home: Home) -> Result<(), String> {
    crate::daemon::keep_to_itself();
    dotori_reach::install(dotori_reach::Reach::here(Some(home.private())));
    let mut input = BufReader::new(tokio::io::stdin());
    let mut first = String::new();
    input
        .read_line(&mut first)
        .await
        .map_err(|error| error.to_string())?;
    let Given { daemon, keys } = serde_json::from_str(first.trim())
        .map_err(|error| format!("the daemon gave no channel: {error}"))?;
    keychain::hold(keys);
    let vault = Arc::new(Vault::new(&home));
    let store = PcStore::new(&home);
    let relayed_at = live::looked(&home.settings(), &vault);
    let settings = Settings::load(&home.settings())?;
    let chosen = settings.browser.clone().unwrap_or_default();
    let named: Arc<dyn OwnerNamed> = Arc::new(OwnerWords::new(home.record()));
    let (screen, asks) = Screen::new();
    let browser = Browser::with_screen(
        BrowserConfig {
            executable: chosen.path,
            downloads: home.chrome(),
            profiles: home.browser(),
            hidden_env: vault::secret_names(&settings, &vault),
            closed_port: Some(peers::port()),
            copied: Some(Arc::new(store.clone())),
            accounts: Some(Arc::new(VaultAccounts {
                vault: Arc::clone(&vault),
            })),
            named: Some(Arc::clone(&named)),
            skills: Some(home.skill_files()),
            trail: Some(Arc::new(store.clone())),
            work: Some(home.work()),
        },
        Arc::clone(&screen),
        asks,
    );
    let (screen_door, shown) =
        dotori_link::door::open(Name::BrowserScreen).map_err(|error| error.to_string())?;
    tokio::spawn(screen.serve(shown.admit().map_err(|error| error.to_string())?));
    let mut base: Vec<Arc<dyn Tool>> = vec![Arc::new(
        WebFetch::new()?
            .with_skills(home.skill_files())
            .with_downloads(home.work())
            .with_named(named)
            .with_browser(),
    )];
    let browsing: Vec<Arc<dyn Tool>> = browser.tools().into_iter().map(Arc::from).collect();
    base.extend(browsing.iter().map(|tool| {
        Arc::new(ThroughDaemon {
            tool: Arc::clone(tool),
            channel: daemon.clone(),
            only_in_runs: false,
        }) as Arc<dyn Tool>
    }));
    let owner_tools: Vec<Arc<dyn Tool>> =
        browser.owner_tools().into_iter().map(Arc::from).collect();
    base.extend(
        owner_tools
            .iter()
            .filter(|tool| tool.name() == FILL_LOGIN)
            .map(|tool| {
                Arc::new(ThroughDaemon {
                    tool: Arc::clone(tool),
                    channel: daemon.clone(),
                    only_in_runs: true,
                }) as Arc<dyn Tool>
            }),
    );
    base.push(Arc::new(MemorySearch::new(daemon.clone())));
    base.push(Arc::new(ReadSkill::new(home.skill_files())));
    base.push(Arc::new(DocumentTool::new(&home)));
    base.push(Arc::new(ScreenshotTool::new(
        Arc::clone(&browser),
        home.work(),
    )));
    let owner_base: Vec<Arc<dyn Tool>> = owner_tools.into_iter().chain(browsing).collect();
    let hidden = vault::secret_names(&settings, &vault);
    let mut connected = RelaySet::default();
    for problem in connect_relays(&mut connected, &settings, &vault, &store, &hidden).await {
        eprintln!("dotori: an MCP server is left out: {problem}");
    }
    connector_states::write(&store, Relayer::McpServer, &connected.states());
    let _states_follower =
        connector_states::follow(store.clone(), Relayer::McpServer, connected.watch());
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
        screen: screen_door,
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
        daemon,
        elsewhere: Vec::new(),
        connected,
        seen: Some(relayed_at),
    }));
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
    vault: &Arc<Vault>,
    store: &PcStore,
    hidden: &[String],
) -> Vec<String> {
    let key = vault::lookup(vault);
    let logins = vault::connector_logins(vault, store);
    let (shared, wrong) = settings.relays(&key, false, hidden, &logins);
    let failed = connected.connect(shared).await;
    wrong.into_iter().chain(failed).collect()
}

fn together(base: &[Arc<dyn Tool>], relays: &RelaySet) -> Vec<Arc<dyn Tool>> {
    let mut tools = base.to_vec();
    tools.extend(relays.tools());
    tools
}

async fn listed_elsewhere(daemon: &Door) -> Option<Vec<Listed>> {
    let asked = ask(daemon, "dotori", Ask::Connectors);
    let listed = time::timeout(LIST_WAIT, asked).await.ok()?.ok()?;
    serde_json::from_str(&listed).ok()
}

struct Relays {
    home: Home,
    vault: Arc<Vault>,
    base: Vec<Arc<dyn Tool>>,
    shared: Tools,
    daemon: Door,
    elsewhere: Vec<Listed>,
    connected: RelaySet,
    seen: Option<Looked>,
}

impl Relays {
    async fn show(&self) {
        let mut tools = together(&self.base, &self.connected);
        let elsewhere: Vec<Arc<dyn Tool>> = self
            .elsewhere
            .iter()
            .filter(|listed| tools.iter().all(|tool| tool.name() != listed.name))
            .filter_map(|listed| OnAnotherPc::new(listed.clone(), self.daemon.clone()))
            .map(|tool| Arc::new(tool) as Arc<dyn Tool>)
            .collect();
        tools.extend(elsewhere);
        self.shared.replace(tools).await;
    }
}

async fn watch_relays(mut relays: Relays) {
    let mut retries = Retries::default();
    let mut fresh_looked = Instant::now();
    loop {
        time::sleep(RELAY_LOOK).await;
        if fresh_looked.elapsed() >= FRESH_LOOK {
            fresh_looked = Instant::now();
            relays.connected.keep_fresh().await;
        }
        if let Some(elsewhere) = listed_elsewhere(&relays.daemon).await
            && elsewhere != relays.elsewhere
        {
            relays.elsewhere = elsewhere;
            relays.show().await;
        }
        let now = live::looked(&relays.home.settings(), &relays.vault);
        if relays.seen.as_ref() == Some(&now) {
            if retries.due(relays.connected.retrying(), Instant::now()) {
                relays.connected.retry().await;
                connector_states::write(
                    &PcStore::new(&relays.home),
                    Relayer::McpServer,
                    &relays.connected.states(),
                );
                relays.show().await;
            }
            continue;
        }
        let Ok(settings) = Settings::load(&relays.home.settings()) else {
            continue;
        };
        relays.seen = Some(now);
        let hidden = vault::secret_names(&settings, &relays.vault);
        let key = vault::lookup(&relays.vault);
        let logins = vault::connector_logins(&relays.vault, &PcStore::new(&relays.home));
        let (wanted, wrong) = settings.relays(&key, false, &hidden, &logins);
        if relays.connected.retire(&wanted) {
            relays.show().await;
        }
        let failed = relays.connected.connect(wanted).await;
        connector_states::write(
            &PcStore::new(&relays.home),
            Relayer::McpServer,
            &relays.connected.states(),
        );
        for problem in wrong.into_iter().chain(failed) {
            eprintln!("dotori: an MCP server is left out: {problem}");
        }
        relays.show().await;
    }
}

/// The shared tools of a `dotori mcp` child. A child that died is started again before the next
/// call, so a crash costs one restart rather than every later call.
pub(crate) struct SharedTools {
    specs: std::sync::Mutex<Vec<ToolSpec>>,
    run_specs: std::sync::Mutex<Vec<ToolSpec>>,
    owner_specs: std::sync::Mutex<Vec<ToolSpec>>,
    running: Mutex<Running>,
    daemon: Door,
}

struct Running {
    child: Child,
    screen: Door,
    tools: Arc<McpTools>,
    owner: Arc<McpTools>,
    address: McpAddress,
}

/// The browser tools of the `dotori mcp` child as the browser here runs them, reached on the
/// child's second port with a token no coding agent is given.
pub(crate) struct OwnerTools {
    shared: Arc<SharedTools>,
}

impl Toolbox for OwnerTools {
    fn specs(&self) -> Vec<ToolSpec> {
        locked(&self.shared.owner_specs).clone()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let owner = self.shared.current().await.map_err(ToolError::new)?.2;
            owner.run(call).await
        })
    }
}

impl InTab for OwnerTools {
    fn run_in(&self, tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let owner = self.shared.current().await.map_err(ToolError::new)?.2;
            owner.run_at(&tab, call).await
        })
    }
}

impl fmt::Debug for SharedTools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedTools").finish_non_exhaustive()
    }
}

impl SharedTools {
    /// Starts `dotori mcp`, which reaches the daemon on `daemon`, and again with it after a crash.
    pub(crate) async fn start(daemon: Door) -> Result<Self, String> {
        let running = launch(&daemon).await?;
        Ok(Self {
            specs: std::sync::Mutex::new(running.tools.specs()),
            run_specs: std::sync::Mutex::new(running.tools.specs()),
            owner_specs: std::sync::Mutex::new(running.owner.specs()),
            running: Mutex::new(running),
            daemon,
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
        let listed = async {
            Ok::<_, String>((
                tools.listed().await?,
                tools.listed_at(A_RUN).await?,
                owner.listed().await?,
            ))
        };
        let (specs, run_specs, owner_specs) = time::timeout(LIST_WAIT, listed)
            .await
            .map_err(|_| String::from("the tool server did not list its tools in time"))??;
        *locked(&self.specs) = specs;
        *locked(&self.run_specs) = run_specs;
        *locked(&self.owner_specs) = owner_specs;
        Ok(())
    }

    /// The browser tools as the browser here runs them.
    pub(crate) fn owner(self: &Arc<Self>) -> Arc<dyn InTab> {
        Arc::new(OwnerTools {
            shared: Arc::clone(self),
        })
    }

    async fn current(&self) -> Result<(Arc<McpTools>, McpAddress, Arc<McpTools>), String> {
        let mut running = self.running.lock().await;
        if !matches!(running.child.try_wait(), Ok(None)) {
            *running = launch(&self.daemon).await.map_err(|error| {
                format!("the tool server stopped and did not start again: {error}")
            })?;
        }
        Ok((
            Arc::clone(&running.tools),
            running.address.clone(),
            Arc::clone(&running.owner),
        ))
    }

    async fn call(&self, call: ToolCall) -> Result<ToolOutput, ToolError> {
        let (tools, _, _) = self.current().await.map_err(ToolError::new)?;
        tools.run(call).await
    }
}

impl BrowserScreen for SharedTools {
    fn door(&self) -> BoxFuture<'_, Option<Door>> {
        Box::pin(async {
            let mut running = self.running.lock().await;
            matches!(running.child.try_wait(), Ok(None)).then(|| running.screen.clone())
        })
    }
}

impl InTab for SharedTools {
    fn run_in(&self, tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let (tools, _, _) = self.current().await.map_err(ToolError::new)?;
            tools.run_at(&tab, call).await
        })
    }
}

impl McpServer for SharedTools {
    fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>> {
        Box::pin(async {
            self.current().await.map(|(_, address, _)| McpAddress {
                url: format!("{}/{}", address.url, Uuid::now_v7().simple()),
                tools: locked(&self.run_specs)
                    .iter()
                    .map(|spec| spec.name.to_string())
                    .collect(),
                ..address
            })
        })
    }
}

impl Toolbox for SharedTools {
    fn specs(&self) -> Vec<ToolSpec> {
        locked(&self.specs).clone()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(self.call(call))
    }
}

async fn launch(daemon: &Door) -> Result<Running, String> {
    if cfg!(test) {
        return Err(String::from("tests never start the MCP server"));
    }
    let same = dotori_native::same_command().map_err(|error| error.to_string())?;
    let mut child = dotori_native::spawn_async(
        Command::from(same)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    )
    .map_err(|error| format!("cannot start the MCP server: {error}"))?;
    let given = Given {
        daemon: daemon.clone(),
        keys: keychain::to_hand(),
    };
    let mut line = serde_json::to_string(&given).map_err(|error| error.to_string())?;
    line.push('\n');
    let input = child.stdin.as_mut().ok_or("the MCP server has no input")?;
    input
        .write_all(line.as_bytes())
        .await
        .map_err(|error| format!("cannot hand the MCP server the daemon's channel: {error}"))?;
    input.flush().await.map_err(|error| error.to_string())?;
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
        tools: Vec::new(),
    };
    let tools = McpTools::connect(url, listening.token).await?;
    let owner = McpTools::connect(
        format!("http://127.0.0.1:{}{PATH}", listening.owner_port),
        listening.owner_token,
    )
    .await?
    .waiting(owner_wait);
    Ok(Running {
        child,
        screen: listening.screen,
        tools: Arc::new(tools),
        owner: Arc::new(owner),
        address,
    })
}

#[cfg(all(test, unix))]
#[path = "tools.test.rs"]
mod tests;
