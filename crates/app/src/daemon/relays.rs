//! Keeping the MCP relays connected: fresh looks, retries and reloads when settings change.

use std::sync::Arc;
use std::time::Instant;

use dotori_mcp::Tool;
use dotori_mcp::relay::RelaySet;
use tokio::time;

use crate::confirm::Asking;
use crate::confirm::Guarded;
use crate::connector_states;
use crate::live;
use crate::pc_store::PcStore;
use crate::pc_store::Relayer;
use crate::relay_retries;
use crate::relay_retries::Retries;
use crate::settings::Settings;
use crate::vault;
use crate::vault::Vault;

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

/// What to do when the settings change: reconnect the relays they ask for and swap their tools in.
pub(super) fn reloader(
    vault: Arc<Vault>,
    guarded: Arc<Guarded>,
    asking: Arc<Asking>,
    own: Arc<Vec<Arc<dyn Tool>>>,
    connected: Arc<tokio::sync::Mutex<RelaySet>>,
    store: PcStore,
) -> Arc<dyn Fn(Settings) + Send + Sync> {
    Arc::new(move |settings: Settings| {
        let store = store.clone();
        let vault = Arc::clone(&vault);
        let guarded = Arc::clone(&guarded);
        let asking = Arc::clone(&asking);
        let own = Arc::clone(&own);
        let connected = Arc::clone(&connected);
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
            let asked = live::asked(&settings);
            guarding(relayed);
            asking.set_asked(asked);
        });
    })
}
