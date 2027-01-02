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
use dotori_connectors::channel::earlier::HeardBefore;
use dotori_connectors::channel::slack::SLACK;
use dotori_connectors::channel::telegram::TELEGRAM;
use dotori_connectors::peer::lease::Keeper;
use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::llm::CheckError;
use dotori_core::llm::Failure;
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
use crate::confirm::Asking;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::fleet::Fleet;
use crate::handoff::HandedOff;
use crate::home::Home;
use crate::identity;
use crate::identity::Identity;
use crate::language;
use crate::main_session::MAIN_JOB;
use crate::memory_search;
use crate::pc_store::PcStore;
use crate::peers;
use crate::settings::Asked;
use crate::settings::DISCORD_KEY;
use crate::settings::SLACK_APP_KEY;
use crate::settings::SLACK_BOT_KEY;
use crate::settings::Settings;
use crate::settings::TELEGRAM_KEY;
use crate::vault;
use crate::vault::Vault;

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
        *self.now.write().expect("unpoisoned") = Arc::clone(&model);
        measure(&model);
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

    fn restarts_when_dropped(&self) -> bool {
        self.now().restarts_when_dropped()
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

struct Unbuilt(ModelError);

/// A model that answers every call with why the settings make none yet.
pub(crate) fn unbuilt(error: &crate::settings::ModelError) -> Arc<dyn Model> {
    let failure = match error {
        crate::settings::ModelError::NoAgent(_) => Failure::NoAgent,
        _ => Failure::Other,
    };
    Arc::new(Unbuilt(ModelError {
        failure,
        detail: error.to_string(),
    }))
}

impl Model for Unbuilt {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        let error = self.0.clone();
        Box::pin(async move { Err(error) })
    }

    fn summarize(&self, _: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let error = self.0.clone();
        Box::pin(async move { Err(error) })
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

#[derive(Default)]
struct Looks {
    applied: Option<Looked>,
    unread: Option<Looked>,
}

impl Looks {
    fn differs(&self, now: Looked) -> bool {
        self.applied != Some(now)
    }

    fn took(&mut self, now: Looked, read: bool) -> bool {
        if read {
            self.applied = Some(now);
            self.unread = None;
            return false;
        }
        let told = self.unread == Some(now);
        self.unread = Some(now);
        !told
    }
}

/// What the daemon follows.
pub(crate) struct Followed {
    pub(crate) home: Home,
    pub(crate) vault: Arc<Vault>,
    pub(crate) main: Arc<LiveModel>,
    pub(crate) sub_sessions: Arc<HandedOff>,
    pub(crate) build_sub_sessions: BuildSubSessions,
    pub(crate) slots: Arc<ChannelSlots>,
    /// What was heard on the chat channels before.
    pub(crate) before: Arc<dyn HeardBefore>,
    pub(crate) relayed_at: Option<Looked>,
    pub(crate) reload: Option<Arc<dyn Fn(Settings) + Send + Sync>>,
    pub(crate) memory: Option<Arc<Memory>>,
    pub(crate) keeper: Arc<OnceLock<Arc<Keeper>>>,
    /// What the linked PCs told of themselves, and where this PC tells whether it can carry the
    /// main session.
    pub(crate) fleet: Arc<Fleet>,
    /// Where the model counts the tokens of its calls.
    pub(crate) meter: Option<Arc<dyn Meter>>,
    /// Where the cards that name this PC show.
    pub(crate) asking: Option<Arc<Asking>>,
}

/// Applies the settings and the vault at once, then looks at them every second and applies
/// what changed, until the daemon stops. A key or token the vault received counts, such as one
/// another PC sent. The MCP servers are relayed again for every look that differs from
/// `relayed_at`, the look taken before the servers were first relayed.
pub(crate) async fn follow(followed: Followed) {
    let path = followed.home.settings();
    let mut looks = Looks::default();
    let mut prints: Vec<(&str, u64)> = Vec::new();
    let mut standing = None;
    loop {
        let now = {
            let path = path.clone();
            let vault = Arc::clone(&followed.vault);
            tokio::task::spawn_blocking(move || looked(&path, &vault))
                .await
                .ok()
        };
        if let Some(now) = now.filter(|now| looks.differs(*now)) {
            let reload = Some(now) != followed.relayed_at;
            take_settings(&followed.home);
            let read = Settings::load(&path);
            if looks.took(now, read.is_ok())
                && let Err(error) = &read
            {
                eprintln!(
                    "dotori: the changed settings do not read, so the last ones stay: {error}"
                );
            }
            if let Ok(settings) = read {
                standing = Some(apply(&followed, &settings, reload));
                prints = fill(&followed, &settings, &prints);
            }
        }
        if let Some(standing) = standing.as_mut().filter(|standing| standing.joining) {
            standing.joining = still_joining(&followed.home, standing.built);
        }
        if let Some(standing) = standing {
            claim_main(&followed, standing);
        }
        time::sleep(LOOK_EVERY).await;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Standing {
    joining: bool,
    built: bool,
}

impl Standing {
    fn claims(self, another_carries: bool) -> bool {
        !self.joining && (self.built || !another_carries)
    }

    fn unfit(self) -> &'static str {
        if self.joining { "joining" } else { "no_model" }
    }
}

fn claim_main(followed: &Followed, standing: Standing) {
    let Some(keeper) = followed.keeper.get() else {
        return;
    };
    if standing.claims(followed.fleet.another_carries()) {
        keeper.want(MAIN_JOB, true);
    } else {
        keeper.give_up(MAIN_JOB, standing.unfit());
    }
}

/// Takes the language and the assistant's name from the settings, for the windows' words, the
/// cards and the tray of this process.
pub(crate) fn take_settings(home: &Home) {
    language::choose(language::saved(&home.settings()));
    identity::choose(Identity::read(&home.settings()));
}

fn apply(followed: &Followed, settings: &Settings, reload: bool) -> Standing {
    let built = |made: Result<Arc<dyn Model>, crate::settings::ModelError>| {
        made.unwrap_or_else(|error| {
            eprintln!("dotori: the settings do not make a model: {error}");
            unbuilt(&error)
        })
    };
    let made = settings.counted_model(
        &followed.home,
        vault::lookup(&followed.vault),
        followed.meter.clone(),
    );
    let standing = Standing {
        joining: still_joining(&followed.home, made.is_ok()),
        built: made.is_ok(),
    };
    followed.fleet.set_carries(standing.built);
    if let Some(asking) = &followed.asking {
        asking.on_pc(peers::name(settings));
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
    standing
}

fn still_joining(home: &Home, built: bool) -> bool {
    let store = PcStore::new(home);
    if first_run::read(&store) != FirstRun::Joined {
        return false;
    }
    if !built || store.refilling() {
        return true;
    }
    if let Err(error) = first_run::write(&store, FirstRun::Done) {
        eprintln!("dotori: first run is not kept as done: {error}");
    }
    false
}

/// The calls that wait for the owner: those of the servers the settings make ask, commands and
/// file changes when the settings make them ask, and the ones that always do. A judge reads the
/// commands and file changes that do not wait, and what the servers left to it change.
pub(crate) fn asked(settings: &Settings) -> Asked {
    let mut asked = settings.asked();
    for tool in confirm::ALWAYS {
        asked.always(tool);
    }
    for tool in confirm::COMMANDS {
        if settings.commands_ask {
            asked.always(tool);
        } else {
            asked.judge(tool);
        }
    }
    asked
}

/// What the connector that has the tool `tool` is now, in the settings at `settings` or as a
/// script: where it goes and what it signs in with, but not which of its calls wait for the owner.
/// It gives nothing for a tool no connector has, and nothing known when it cannot be read.
pub(crate) fn connector_of(
    settings: &Path,
    scripts: &crate::script_connectors::ScriptConnectors,
    tool: &str,
) -> Option<String> {
    let (first, _) = tool.split_once("__")?;
    let has = |server: &crate::settings::RelaySettings| {
        server
            .servers()
            .iter()
            .any(|(name, _)| tool.starts_with(&format!("{name}__")))
    };
    let known = Settings::load(settings).ok().and_then(|settings| {
        match settings.mcp.into_iter().find(has) {
            Some(server) => serde_json::to_string(&crate::settings::RelaySettings {
                ask: crate::settings::Ask::default(),
                ..server
            })
            .ok(),
            None => scripts.read_file_checked(first).ok().flatten(),
        }
    });
    Some(known.unwrap_or_default())
}

/// Combines an active MCP `Asked` policy with the clamped ask policy of every non-colliding
/// script connector in `listing`.
pub(crate) fn asked_from_listing(
    mcp_asked: &Asked,
    mcp: &[crate::settings::RelaySettings],
    listing: &crate::script_connectors::Listing,
) -> Asked {
    let mut asked = mcp_asked.clone();
    for item in &listing.connectors {
        if crate::connector_add::taken_by_mcp(mcp, &item.name) {
            continue;
        }
        let clamped = crate::script_connectors::clamp_ask(item.ask);
        asked.add_prefix(clamped, format!("{}__", item.name));
    }
    asked
}

/// Combines `asked(settings)` with the clamped ask policy of every non-colliding script connector.
pub(crate) fn asked_with_scripts(
    settings: &Settings,
    connectors: &crate::script_connectors::ScriptConnectors,
) -> Result<Asked, String> {
    let listing = connectors.list()?;
    Ok(asked_from_listing(
        &self::asked(settings),
        &settings.mcp,
        &listing,
    ))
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
        let (chats, off) = settings.channels(vault::lookup(&followed.vault), &followed.before);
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
