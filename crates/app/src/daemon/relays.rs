//! Keeping the MCP relays and script connectors connected: fresh looks, retries and reloads when
//! settings, vault grants, or connector files change.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dotori_mcp::Tool;
use dotori_mcp::relay::RelaySet;
use dotori_mcp::routine::Web;
use dotori_mcp::tls::TlsDialer;
use tokio::time;

use crate::confirm::Asking;
use crate::confirm::Guarded;
use crate::connector_add;
use crate::connector_states;
use crate::grants;
use crate::live;
use crate::pc_store::PcStore;
use crate::pc_store::Relayer;
use crate::relay_retries;
use crate::relay_retries::Retries;
use crate::script_connectors::ScriptConnectors;
use crate::script_connectors::tool::ScriptTool;
use crate::settings::Settings;
use crate::vault;
use crate::vault::Vault;

/// Serialized coordinator that reloads approved script connectors into `Guarded` and `Asking`
/// without any unguarded exposure window.
pub(super) struct ScriptReloader {
    pub(super) settings: PathBuf,
    pub(super) vault: Arc<Vault>,
    pub(super) connectors: Arc<ScriptConnectors>,
    pub(super) guarded: Arc<Guarded>,
    pub(super) asking: Arc<Asking>,
    pub(super) web: Arc<dyn Web>,
    pub(super) tls: Arc<dyn TlsDialer>,
    pub(super) lock: tokio::sync::Mutex<()>,
}

impl ScriptReloader {
    pub(super) async fn sync(&self) {
        let _guard = self.lock.lock().await;
        let settings_path = self.settings.clone();
        let vault = Arc::clone(&self.vault);
        let connectors = Arc::clone(&self.connectors);
        let built = tokio::task::spawn_blocking(move || {
            let settings = Settings::load(&settings_path).unwrap_or_default();
            let listing = connectors.list().unwrap_or_default();
            let next_asked = live::asked_with_scripts(&settings, &connectors);
            let mut active = Vec::new();
            for item in listing.connectors {
                if connector_add::taken_by_mcp(&settings.mcp, &item.name) {
                    continue;
                }
                if grants::connector_granted(&vault, &item.grant_key).unwrap_or(false) {
                    active.push(item);
                }
            }
            (active, next_asked)
        })
        .await;
        let Ok((active, next_asked)) = built else {
            return;
        };
        let mut tools: Vec<Arc<dyn Tool>> = Vec::new();
        for item in &active {
            tools.extend(ScriptTool::build_all(
                item,
                Arc::clone(&self.connectors),
                Arc::clone(&self.vault),
                Arc::clone(&self.web),
                Arc::clone(&self.tls),
            ));
        }
        let tightened = self.asking.current_asked().union(&next_asked);
        self.asking.set_asked(tightened);
        self.guarded.swap_scripts(tools);
        self.asking.set_asked(next_asked);
    }

    pub(super) fn watch(self: Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let changes = self.connectors.changes();
            loop {
                changes.notified().await;
                self.sync().await;
            }
        })
    }
}

/// Looks again at the connected relays every so often, so their tools stay fresh.
pub(super) async fn keep_fresh(connected: Arc<tokio::sync::Mutex<RelaySet>>) {
    loop {
        time::sleep(crate::tools::FRESH_LOOK).await;
        connected.lock().await.keep_fresh().await;
    }
}

/// Retries the relays that failed, when each is due, and swaps their tools in.
pub(super) async fn retry(
    connected: Arc<tokio::sync::Mutex<RelaySet>>,
    guarded: Arc<Guarded>,
    own: Arc<Vec<Arc<dyn Tool>>>,
    store: PcStore,
) {
    let mut retries = Retries::default();
    loop {
        time::sleep(relay_retries::LOOK).await;
        let planned = {
            let connected = connected.lock().await;
            if !retries.due(connected.retrying(), Instant::now()) {
                continue;
            }
            connected.plan_retry()
        };
        let Some(planned) = planned else {
            continue;
        };
        let retried = planned.run().await;
        let mut connected = connected.lock().await;
        connected.take_retry(retried);
        connector_states::write(&store, Relayer::Daemon, &connected.states());
        let mut all: Vec<Arc<dyn Tool>> = own.to_vec();
        all.extend(connected.tools());
        guarded.swap(all);
    }
}

/// What to do when the settings or vault change: reconnect the relays they ask for, swap their
/// tools in, and refresh script connectors.
pub(super) fn reloader(
    vault: Arc<Vault>,
    guarded: Arc<Guarded>,
    asking: Arc<Asking>,
    own: Arc<Vec<Arc<dyn Tool>>>,
    connected: Arc<tokio::sync::Mutex<RelaySet>>,
    scripts: Arc<ScriptReloader>,
    store: PcStore,
) -> Arc<dyn Fn(Settings) + Send + Sync> {
    Arc::new(move |settings: Settings| {
        let store = store.clone();
        let vault = Arc::clone(&vault);
        let guarded = Arc::clone(&guarded);
        let asking = Arc::clone(&asking);
        let own = Arc::clone(&own);
        let connected = Arc::clone(&connected);
        let scripts = Arc::clone(&scripts);
        tokio::spawn(async move {
            let mut connected = connected.lock().await;
            let hidden = vault::secret_names(&settings, &vault);
            let logins = vault::connector_logins(&vault, &store);
            let (wanted, wrong) = settings.relays(vault::lookup(&vault), true, &hidden, &logins);
            let guarding = |tools: Vec<Arc<dyn Tool>>| {
                let mut all: Vec<Arc<dyn Tool>> = own.to_vec();
                all.extend(tools);
                guarded.swap(all);
            };
            if connected.retire(&wanted) {
                guarding(connected.tools());
            }
            let failed = connected.connect(wanted).await;
            connector_states::write(&store, Relayer::Daemon, &connected.states());
            for problem in wrong.iter().chain(&failed) {
                eprintln!("dotori: an MCP server is left out: {problem}");
            }
            let relayed = connected.tools();
            let asked = live::asked_with_scripts(&settings, &scripts.connectors);
            let tightened = asking.current_asked().union(&asked);
            asking.set_asked(tightened);
            guarding(relayed);
            asking.set_asked(asked);
            drop(connected);
            scripts.sync().await;
        });
    })
}
