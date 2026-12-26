//! Where each message from another PC goes: the part it is for, or the main session when no
//! part takes it.

use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Decision;
use dotori_connectors::peer::copies::Copies;
use dotori_connectors::peer::hub::Heard;
use dotori_memory::Memory;
use tokio::sync::mpsc;
use tokio::time;

use crate::browser_route::BrowserRoute;
use crate::confirm;
use crate::delegated::Delegated;
use crate::desktop::Desktops;
use crate::fleet::Fleet;
use crate::forms;
use crate::forms::Forms;
use crate::handoff;
use crate::handoff::HandedOff;
use crate::handoff::Handoff;
use crate::logins;
use crate::main_session;
use crate::main_session::Linked;
use crate::main_session::Route;
use crate::notices::seats::Seats;
use crate::pc_store::PcStore;
use crate::permits::Permits;
use crate::replication::Replication;
use crate::routines;
use crate::routines::Routines;
use crate::screen_relay::ScreenRelay;
use crate::script_connectors;
use crate::script_connectors::ScriptConnectors;
use crate::settings_copies::SettingsCopies;
use crate::skills;
use crate::skills::Skills;
use crate::topics;
use crate::topics::Topics;
use crate::usage;
use crate::usage::Usage;
use crate::vault;
use crate::vault::Vault;

const FLUSH_EVERY: Duration = Duration::from_secs(2);

/// The parts that take messages from other PCs, in the order they are asked.
pub(super) struct Hearers {
    pub(super) linked: Linked,
    pub(super) app: Arc<AppChannel>,
    pub(super) fleet: Arc<Fleet>,
    pub(super) desktops: Arc<Desktops>,
    pub(super) sub_sessions: Arc<HandedOff>,
    pub(super) permits: Arc<Permits>,
    pub(super) decisions: mpsc::UnboundedSender<(Decision, bool)>,
    pub(super) forms: Arc<Forms>,
    pub(super) handoff: Arc<Handoff>,
    pub(super) delegated: Arc<Delegated>,
    pub(super) settings_copies: Arc<SettingsCopies>,
    pub(super) vault: Arc<Vault>,
    pub(super) replication: Option<Arc<Replication>>,
    pub(super) browser: Arc<BrowserRoute>,
    pub(super) screen: Arc<ScreenRelay>,
    pub(super) store: PcStore,
    pub(super) seats: Arc<Seats>,
    pub(super) routines: Arc<Routines>,
    pub(super) skills: Arc<Skills>,
    pub(super) script_connectors: Arc<ScriptConnectors>,
    pub(super) topics: Arc<Topics>,
    pub(super) usage: Arc<Usage>,
    pub(super) copies: Arc<Copies>,
    pub(super) words: mpsc::UnboundedSender<Heard>,
}

impl Hearers {
    /// Hands each message to the first part that takes it, and the rest to the main session.
    pub(super) async fn hear(self, mut heard: mpsc::UnboundedReceiver<Heard>) {
        while let Some(heard) = heard.recv().await {
            self.linked.keeper.hear(&heard);
            main_session::hear_link(&self.linked, &self.app, &heard);
            if self.delegated.hear(&heard)
                || self.fleet.hear(&heard)
                || self.desktops.hear(&heard)
                || self.sub_sessions.hear(&heard)
                || self.permits.hear(&heard)
            {
                continue;
            }
            if let Some(decision) = confirm::heard(&heard) {
                let _ = self.decisions.send((decision, true));
                continue;
            }
            if let Some(filled) = forms::heard(&heard) {
                if self.linked.runs_main() {
                    self.forms.fill(filled);
                }
                continue;
            }
            if let Some((spec, outcome, session)) = handoff::heard(&heard.message) {
                let handoff = Arc::clone(&self.handoff);
                tokio::spawn(async move { handoff.show(spec, outcome, session).await });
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
            if self.browser.hear(&heard) || self.screen.hear(&heard) {
                continue;
            }
            if logins::hear(&self.linked, &self.store, &heard) {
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
