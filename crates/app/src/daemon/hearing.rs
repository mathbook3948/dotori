//! Where each message from another PC goes: the part it is for, or the main session when no
//! part takes it.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Decision;
use dotori_connectors::channel::app::Filled;
use dotori_connectors::peer::copies::Copies;
use dotori_connectors::peer::hub::Heard;
use dotori_memory::Memory;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time;

use crate::browser_route::BrowserRoute;
use crate::browsers::Browsers;
use crate::confirm;
use crate::delegated::Delegated;
use crate::desktop::Desktops;
use crate::file_relay::FileRelay;
use crate::fleet::Fleet;
use crate::forms;
use crate::handoff;
use crate::handoff::Handoff;
use crate::main_session;
use crate::main_session::Linked;
use crate::main_session::Route;
use crate::notices::seats::Seats;
use crate::pc_store::PcStore;
use crate::pc_tools::PcTools;
use crate::permits::Permits;
use crate::refill::Refill;
use crate::replication::Replication;
use crate::routines;
use crate::routines::Routines;
use crate::screen_relay::ScreenRelay;
use crate::script_connectors;
use crate::script_connectors::ScriptConnectors;
use crate::settings_copies::SettingsCopies;
use crate::site_browsers;
use crate::skills;
use crate::skills::Skills;
use crate::topics;
use crate::topics::Topics;
use crate::usage;
use crate::usage::Usage;
use crate::vault;
use crate::vault::Vault;

const FLUSH_EVERY: Duration = Duration::from_secs(2);

/// How far the messages of the other PCs were handled. Leases are heard ahead of the rest, so
/// what a PC sent before it gave the main session up may still wait to be stored here.
pub(super) struct Caught {
    came: AtomicU64,
    handled: watch::Receiver<u64>,
}

impl Caught {
    /// Starts the count, and gives the end that whoever handles the messages counts on.
    pub(super) fn new() -> (Self, watch::Sender<u64>) {
        let (counts, handled) = watch::channel(0);
        let came = AtomicU64::new(0);
        (Self { came, handled }, counts)
    }

    pub(super) fn came(&self) {
        self.came.fetch_add(1, Ordering::SeqCst);
    }

    /// Waits until every message that came before this call is handled, or nothing handles them
    /// any more.
    pub(super) async fn up(&self) {
        let came = self.came.load(Ordering::SeqCst);
        let _ = self
            .handled
            .clone()
            .wait_for(|handled| *handled >= came)
            .await;
    }
}

/// Whether `heard` says that its PC gave a job up. It is heard in its turn and not ahead like
/// the other words about leases, so all the PC sent before it is handled first.
pub(super) fn gives_up(heard: &Heard) -> bool {
    heard.message.get("kind").and_then(Value::as_str) == Some("released")
}

/// The parts that take messages from other PCs, in the order they are asked.
pub(super) struct Hearers {
    pub(super) linked: Linked,
    pub(super) app: Arc<AppChannel>,
    pub(super) fleet: Arc<Fleet>,
    pub(super) desktops: Arc<Desktops>,
    pub(super) pc_tools: Arc<PcTools>,
    pub(super) permits: Arc<Permits>,
    pub(super) decisions: mpsc::UnboundedSender<(Decision, bool)>,
    pub(super) fills: mpsc::UnboundedSender<(Filled, bool)>,
    pub(super) handoff: Arc<Handoff>,
    pub(super) delegated: Arc<Delegated>,
    pub(super) refill: Arc<Refill>,
    pub(super) settings_copies: Arc<SettingsCopies>,
    pub(super) vault: Arc<Vault>,
    pub(super) replication: Option<Arc<Replication>>,
    pub(super) browser: Arc<BrowserRoute>,
    pub(super) browsers: Arc<Browsers>,
    pub(super) screen: Arc<ScreenRelay>,
    pub(super) files: Arc<FileRelay>,
    pub(super) store: PcStore,
    pub(super) seats: Arc<Seats>,
    pub(super) routines: Arc<Routines>,
    pub(super) skills: Arc<Skills>,
    pub(super) script_connectors: Arc<ScriptConnectors>,
    pub(super) topics: Arc<Topics>,
    pub(super) usage: Arc<Usage>,
    pub(super) copies: Arc<Copies>,
    pub(super) words: mpsc::UnboundedSender<Heard>,
    pub(super) handled: watch::Sender<u64>,
}

impl Hearers {
    /// Hands each message to the first part that takes it, and the rest to the main session.
    pub(super) async fn hear(self, mut heard: mpsc::UnboundedReceiver<Heard>) {
        let mut handled = 0;
        loop {
            self.handled.send_replace(handled);
            let Some(heard) = heard.recv().await else {
                return;
            };
            handled += 1;
            if gives_up(&heard) {
                self.linked.keeper.hear(&heard);
            }
            main_session::hear_link(&self.linked, &self.app, &heard);
            if self.refill.hear(&self.linked.hub, &heard) {
                continue;
            }
            if self.delegated.hear(&heard)
                || self.fleet.hear(&heard)
                || self.desktops.hear(&heard)
                || self.pc_tools.hear(&heard)
                || self.permits.hear(&heard)
            {
                continue;
            }
            if let Some(decision) = confirm::heard(&heard) {
                let _ = self.decisions.send((decision, true));
                continue;
            }
            if let Some(filled) = forms::heard(&heard) {
                let _ = self.fills.send((filled, true));
                continue;
            }
            if let Some((spec, reply)) = handoff::heard(&heard.message) {
                let handoff = Arc::clone(&self.handoff);
                tokio::spawn(async move { handoff.show(spec, reply).await });
                continue;
            }
            self.settings_copies.hear(&self.linked, &heard);
            vault::hear(&self.vault, &self.linked, &heard);
            if self
                .replication
                .as_ref()
                .is_some_and(|replication| replication.hear(&heard))
            {
                continue;
            }
            if self.browsers.hear(&heard)
                || self.browser.hear(&heard)
                || self.screen.hear(&heard)
                || self.files.hear(&heard)
            {
                continue;
            }
            if site_browsers::hear(&self.linked, &self.store, &heard) {
                continue;
            }
            if self.seats.hear(&heard) {
                continue;
            }
            if routines::hear(&self.routines, &self.linked.hub, &heard) {
                continue;
            }
            if skills::hear(&self.skills, &self.linked.hub, &heard) {
                continue;
            }
            if script_connectors::replication::hear(
                &self.script_connectors,
                &self.linked.hub,
                &heard,
            ) {
                continue;
            }
            if topics::hear(&self.topics, &self.app, &self.linked.hub, &heard) {
                continue;
            }
            if usage::hear(&self.usage, &self.linked.hub, &heard) {
                continue;
            }
            if self.copies.hear(&heard).await {
                continue;
            }
            let _ = self.words.send(heard);
        }
    }
}

/// Hands the messages no part took to the main session.
pub(super) async fn pass_on(
    mut words: mpsc::UnboundedReceiver<Heard>,
    linked: Linked,
    route: Arc<Route>,
    app: Arc<AppChannel>,
) {
    while let Some(heard) = words.recv().await {
        main_session::hear(&linked, &app, &route, &heard).await;
    }
}

/// Sends what the route holds for other PCs every so often.
pub(super) async fn flush_every(route: Arc<Route>) {
    let mut every = time::interval(FLUSH_EVERY);
    loop {
        every.tick().await;
        route.flush().await;
    }
}

/// Drops from memory what another PC forgot, each time one does.
pub(super) async fn drop_forgotten(copies: Arc<Copies>, memory: Arc<Memory>) {
    loop {
        copies.forgotten_elsewhere().await;
        let memory = Arc::clone(&memory);
        match tokio::task::spawn_blocking(move || memory.drop_forgotten()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!(
                "dotori: memory keeps what another PC forgot until the next search: {error}"
            ),
            Err(error) => eprintln!("dotori: {error}"),
        }
    }
}

#[cfg(test)]
#[path = "hearing.test.rs"]
mod tests;
