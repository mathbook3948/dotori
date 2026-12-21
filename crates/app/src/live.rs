//! What the running daemon takes from the settings and the vault while it runs, so a change
//! in the settings window, or one another PC sent, applies without starting dotori again. The
//! model changes for the next reply, and a changed chat channel swaps into its slot under the
//! running main session. The language and the name are taken before the model is built, so the
//! model's instructions speak the language just chosen. A PC that joined another finishes first
//! run once the settings and the key it took from there make a model, and only then offers to run
//! the main session.

use std::collections::hash_map::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;
use std::path::Path;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::RwLock;
use std::time::Duration;

use dotori_connectors::channel::discord::DISCORD;
use dotori_connectors::channel::slack::SLACK;
use dotori_connectors::channel::telegram::TELEGRAM;
use dotori_connectors::peer::lease::Keeper;
use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::llm::CheckError;
use dotori_core::llm::Meter;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;
use dotori_core::sub_session::SubSessionRunner;
use dotori_memory::Memory;
use dotori_secret::Secret;
use tokio::time;

use crate::channel_slots::ChannelSlots;
use crate::confirm;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::handoff::HandedOff;
use crate::home::Home;
use crate::language;
use crate::main_session::MAIN_JOB;
use crate::memory_search;
use crate::pc_store::PcStore;
use crate::settings::Asked;
use crate::settings::DISCORD_KEY;
use crate::settings::SLACK_APP_KEY;
use crate::settings::SLACK_BOT_KEY;
use crate::settings::Settings;
use crate::settings::TELEGRAM_KEY;
use crate::vault;
use crate::vault::Vault;
use crate::window::identity;
use crate::window::identity::Identity;

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// A model that can be swapped while the session runs. A request already sent finishes on the
/// model it started with.
pub(crate) struct LiveModel {
    now: RwLock<Arc<dyn Model>>,
}

impl LiveModel {
    pub(crate) fn new(model: Arc<dyn Model>) -> Arc<Self> {
        measure(&model);
        Arc::new(Self {
            now: RwLock::new(model),
        })
    }

    fn now(&self) -> Arc<dyn Model> {
        Arc::clone(&self.now.read().expect("unpoisoned"))
    }

    fn swap(&self, model: Arc<dyn Model>) {
        measure(&model);
        *self.now.write().expect("unpoisoned") = model;
    }
}

fn measure(model: &Arc<dyn Model>) {
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let model = Arc::clone(model);
        runtime.spawn(async move { model.measure().await });
    }
}

impl Model for LiveModel {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        let model = self.now();
        Box::pin(async move { model.complete(request).await })
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let model = self.now();
        Box::pin(async move { model.summarize(request).await })
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let model = self.now();
        Box::pin(async move { model.task(request).await })
    }

    fn room(&self) -> Room {
        self.now().room()
    }

    fn cache(&self) -> Option<Duration> {
        self.now().cache()
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        let model = self.now();
        Box::pin(async move { model.check().await })
    }

    fn measure(&self) -> BoxFuture<'_, ()> {
        let model = self.now();
        Box::pin(async move { model.measure().await })
    }
}

struct Unbuilt(String);

/// A model that answers every call with `detail`, for settings that make none yet.
pub(crate) fn unbuilt(detail: String) -> Arc<dyn Model> {
    Arc::new(Unbuilt(detail))
}

impl Model for Unbuilt {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        let detail = self.0.clone();
        Box::pin(async move { Err(ModelError::other(detail)) })
    }

    fn summarize(&self, _: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let detail = self.0.clone();
        Box::pin(async move { Err(ModelError::other(detail)) })
    }
}

pub(crate) type BuildSubSessions =
    Box<dyn Fn(&Settings) -> Arc<dyn SubSessionRunner> + Send + Sync>;

/// What a look at the settings and the vault found: the count of changes of each.
pub(crate) type Looked = (Option<i64>, Option<i64>);

/// Looks at the settings and the vault. Take it before reading either, so a change made after it
/// shows as different.
pub(crate) fn looked(path: &Path, vault: &Vault) -> Looked {
    (crate::settings::changes(path), vault.changes().ok())
}

/// What the daemon follows.
pub(crate) struct Followed {
    pub(crate) home: Home,
    pub(crate) vault: Arc<Vault>,
    pub(crate) main: Arc<LiveModel>,
    pub(crate) sub_sessions: Arc<HandedOff>,
    pub(crate) build_sub_sessions: BuildSubSessions,
    pub(crate) slots: Arc<ChannelSlots>,
    pub(crate) relayed_at: Option<Looked>,
    pub(crate) reload: Option<Arc<dyn Fn(Settings) + Send + Sync>>,
    pub(crate) memory: Option<Arc<Memory>>,
    pub(crate) keeper: Arc<OnceLock<Arc<Keeper>>>,
    /// Where the model counts the tokens of its calls.
    pub(crate) meter: Option<Arc<dyn Meter>>,
}

/// Applies the settings and the vault at once, then looks at them every second and applies
/// what changed, until the daemon stops. A key or token the vault received counts, such as one
/// another PC sent. The MCP servers are relayed again for every look that differs from
/// `relayed_at`, the look taken before the servers were first relayed.
pub(crate) async fn follow(followed: Followed) {
    let path = followed.home.settings();
    let mut seen = None;
    let mut prints: Vec<(&str, u64)> = Vec::new();
    loop {
        let now = {
            let path = path.clone();
            let vault = Arc::clone(&followed.vault);
            tokio::task::spawn_blocking(move || looked(&path, &vault))
                .await
                .ok()
        };
        if now.is_some() && now != seen {
            let reload = now != followed.relayed_at;
            seen = now;
            take_settings(&followed.home);
            match Settings::load(&path) {
                Ok(settings) => {
                    apply(&followed, &settings, reload);
                    prints = fill(&followed, &settings, &prints);
                }
                Err(error) => eprintln!(
                    "dotori: the changed settings do not read, so the last ones stay: {error}"
                ),
            }
        }
        time::sleep(LOOK_EVERY).await;
    }
}

/// Takes the language and the assistant's name from the settings, for the windows' words, the
/// cards and the tray of this process.
pub(crate) fn take_settings(home: &Home) {
    language::choose(language::saved(&home.settings()));
    identity::choose(Identity::read(&home.settings()));
}

fn apply(followed: &Followed, settings: &Settings, reload: bool) {
    let built = |made: Result<Arc<dyn Model>, crate::settings::ModelError>| {
        made.unwrap_or_else(|error| {
            eprintln!("dotori: the settings do not make a model: {error}");
            unbuilt(error.to_string())
        })
    };
    let made = settings.counted_model(
        &followed.home,
        vault::lookup(&followed.vault),
        followed.meter.clone(),
    );
    let joining = still_joining(&followed.home, made.is_ok());
    if let Some(keeper) = followed.keeper.get() {
        keeper.want(MAIN_JOB, !joining);
    }
    followed.main.swap(built(made));
    followed
        .sub_sessions
        .swap((followed.build_sub_sessions)(settings));
    if let Some(memory) = &followed.memory {
        memory.use_embedding(memory_search::search_embedding(
            settings,
            &followed.vault,
            &followed.home,
        ));
    }
    if let Some(reload_servers) = &followed.reload
        && reload
    {
        reload_servers(settings.clone());
    }
}

fn still_joining(home: &Home, built: bool) -> bool {
    let store = PcStore::new(home);
    if first_run::read(&store) != FirstRun::Joined {
        return false;
    }
    if !built {
        return true;
    }
    if let Err(error) = first_run::write(&store, FirstRun::Done) {
        eprintln!("dotori: first run is not kept as done: {error}");
    }
    false
}

/// The calls that wait for the owner: those of the servers the settings make ask, and the ones
/// that always do.
pub(crate) fn asked(settings: &Settings) -> Asked {
    let mut asked = settings.asked();
    for tool in confirm::ALWAYS {
        asked.always(tool);
    }
    asked
}

fn fill<'a>(
    followed: &Followed,
    settings: &Settings,
    before: &[(&'a str, u64)],
) -> Vec<(&'a str, u64)> {
    let now = channels_of(settings, &followed.vault);
    let changed: Vec<&str> = now
        .iter()
        .filter(|print| !before.contains(print))
        .map(|(kind, _)| *kind)
        .collect();
    if !changed.is_empty() {
        let (chats, off) = settings.channels(vault::lookup(&followed.vault));
        for problem in off {
            eprintln!("dotori: {problem}");
        }
        followed.slots.fill(&chats, &changed);
    }
    now
}

fn channels_of(settings: &Settings, vault: &Vault) -> Vec<(&'static str, u64)> {
    let lookup = vault::lookup(vault);
    let print = |shown: String, keys: Vec<&str>| {
        let mut hasher = DefaultHasher::new();
        shown.hash(&mut hasher);
        for key in keys {
            lookup(key).as_ref().map(Secret::expose).hash(&mut hasher);
        }
        hasher.finish()
    };
    vec![
        (
            SLACK,
            print(
                format!("{:?}", settings.slack),
                vec![SLACK_APP_KEY, SLACK_BOT_KEY],
            ),
        ),
        (
            TELEGRAM,
            print(format!("{:?}", settings.telegram), vec![TELEGRAM_KEY]),
        ),
        (
            DISCORD,
            print(format!("{:?}", settings.discord), vec![DISCORD_KEY]),
        ),
    ]
}

#[cfg(test)]
#[path = "live.test.rs"]
mod tests;
