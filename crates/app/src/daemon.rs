use std::collections::HashMap;
use std::mem;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::Instant;
use std::time::UNIX_EPOCH;

use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::JoinError;
use tokio::task::JoinSet;
use tokio::time;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Decision;
use dotori_connectors::channel::earlier::HeardBefore;
use dotori_connectors::peer::copies::Announced;
use dotori_connectors::peer::copies::Copies;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_connectors::sandbox::Sandbox;
use dotori_connectors::tool::basic::BasicTools;
use dotori_connectors::tool::basic::Commands;
use dotori_core::channel::Channel;
use dotori_core::channel::Inbox;
use dotori_core::conversation::Entry;
use dotori_core::llm::Meter;
use dotori_core::llm::Model;
use dotori_core::record::RecordStore;
use dotori_core::runtime::Agent;
use dotori_core::runtime::AgentConfig;
use dotori_core::runtime::Forgets;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::open_here;
use dotori_core::tool::Toolbox;
use dotori_mcp::Given;
use dotori_mcp::Tool;
use dotori_mcp::daemon_channel::Browse;
use dotori_mcp::daemon_channel::Browser;
use dotori_mcp::relay::RelaySet;
use dotori_mcp::tls::PublicTls;
use dotori_mcp::tls::TlsDialer;
use dotori_memory::Memory;
use dotori_reach::Reach;

use crate::accounts;
use crate::accounts::VaultListing;
use crate::browser_route::BrowserLinks;
use crate::browser_route::BrowserRoute;
use crate::browser_route::InTab;
use crate::browser_route::RunsJob;
use crate::browsers::Browsers;
use crate::channel_slots::ChannelSlots;
use crate::channel_states;
use crate::check_in::Overheard;
use crate::check_in::Talk;
use crate::check_tools::CheckToolbox;
use crate::check_tools::DaemonCheckToolbox;
use crate::confirm::Asking;
use crate::confirm::Book;
use crate::confirm::DecisionChannel;
use crate::confirm::Guarded;
use crate::confirm::Waits;
use crate::connector_states;
use crate::delegated::Delegated;
use crate::desktop::Desktops;
use crate::document;
use crate::door;
use crate::door::Name;
use crate::erased;
use crate::extraction;
use crate::extraction::Activity;
use crate::extraction::Extraction;
use crate::extraction::Timing;
use crate::extraction::Watched;
use crate::file_relay::FileRelay;
use crate::file_relay::Places;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::fleet::Fleet;
use crate::fleet::Listed;
use crate::forget;
use crate::forget::Forget;
use crate::forget::Previewed;
use crate::forms::Forms;
use crate::grants::Leave;
use crate::handoff;
use crate::handoff::HandedOff;
use crate::handoff::Handoff;
use crate::heard_before::Recorded;
use crate::history;
use crate::home::Home;
use crate::identity;
use crate::idle::NoTools;
use crate::instructions::Attach;
use crate::judge::Ground;
use crate::judge::JUDGE_FOR;
use crate::judge::Judge;
use crate::language;
use crate::live;
use crate::live::Followed;
use crate::live::LiveModel;
use crate::lock::Exclusive;
use crate::main_session;
use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;
use crate::main_session::Route;
use crate::main_session::gained;
use crate::main_session::lost;
use crate::main_tools::CardAnswers;
use crate::main_tools::ConnectorTools;
use crate::main_tools::MainModel;
use crate::main_tools::MainTools;
use crate::memory_search;
use crate::notices;
use crate::outbound::Outbound;
use crate::own_work::OwnWork;
use crate::pc_connectors::Source;
use crate::pc_files::WhereMade;
use crate::pc_store::PcStore;
use crate::pc_store::Relayer;
use crate::pc_tools::ForSubSessions;
use crate::pc_tools::OnPcs;
use crate::pc_tools::PcTools;
use crate::pc_tools::Placed;
use crate::peers;
use crate::peers::Links;
use crate::permits::Permits;
use crate::places;
use crate::recall;
use crate::recall::Recall;
use crate::refill;
use crate::refill::After;
use crate::refill::Refill;
use crate::replication::Replication;
use crate::room_cards;
use crate::room_cards::RoomCards;
use crate::room_names;
use crate::room_reading::RoomReading;
use crate::routines;
use crate::routines::Routines;
use crate::routines::RunRecord;
use crate::screen_relay::BrowserScreen;
use crate::screen_relay::ScreenRelay;
use crate::script_connectors;
use crate::script_connectors::ScriptConnectors;
use crate::secrets::ForCommands;
use crate::settings::ModelError;
use crate::settings::Settings;
use crate::settings::pages::Pages;
use crate::settings_copies;
use crate::settings_copies::SettingsCopies;
use crate::silent_ends::SilentEnds;
use crate::site_browsers;
use crate::site_skills;
use crate::site_skills::SiteSkills;
use crate::skill_tools;
use crate::skill_tools::Drafted;
use crate::skill_tools::Shelf;
use crate::skills;
use crate::skills::Skills;
use crate::tools;
use crate::topics;
use crate::topics::TopicChannel;
use crate::topics::TopicTools;
use crate::topics::Topics;
use crate::usage;
use crate::usage::Usage;
use crate::vault;
use crate::vault::Vault;
use crate::worded::drawer::Keeper as Drawer;
use dotori_connectors::channel::app::ScreenDoor;
use dotori_connectors::channel::app::Seeking;
use dotori_mcp::fetch::WebFetch;
use dotori_mcp::routine::Web;

use following::follow_settings;
use sub_sessions::chosen_sub_sessions;

const QUEUE: NonZeroUsize = NonZeroUsize::new(256).expect("non-zero");
const SEEN: NonZeroUsize = NonZeroUsize::new(4096).expect("non-zero");
const SHELL_LIMIT: Duration = Duration::from_secs(110);
const SHELL_PATIENCE: Duration = Duration::from_secs(30);
const TOOL_TIMEOUT: Duration = SHELL_LIMIT
    .saturating_add(JUDGE_FOR)
    .saturating_add(Duration::from_secs(10));
const GATHER_FOR: Duration = Duration::from_millis(1500);
const SETTLE: Duration = Duration::from_secs(1);
const RELEASE_SENT: Duration = Duration::from_millis(300);
const LEARNED_KEPT: Duration = Duration::from_secs(2);
const RECORD_STORED: Duration = Duration::from_secs(5);
const WINDOWS_TOLD: Duration = Duration::from_secs(1);
const WAIT_FOR_SETUP: Duration = Duration::from_secs(2);
const JOB_SEEN_FOR: Duration = Duration::from_secs(30);

fn gather_for() -> Duration {
    set_for_tests("DOTORI_GATHER_MS").unwrap_or(GATHER_FOR)
}

fn shell_patience() -> Duration {
    set_for_tests("DOTORI_SHELL_PATIENCE_MS").unwrap_or(SHELL_PATIENCE)
}

fn set_for_tests(name: &str) -> Option<Duration> {
    std::env::var(name)
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|millis| millis.parse().ok())
        .filter(|millis| *millis <= 60_000)
        .map(Duration::from_millis)
}

/// Runs the agent without a tray, for the end-to-end test, until Ctrl-C or a terminate signal.
#[cfg(debug_assertions)]
pub(crate) async fn run(home: Home) -> Result<(), String> {
    let lock = door::Opener::Daemon.take(&home)?;
    refill::settle(&home)?;
    serve(home, lock, None::<fn()>, || {}, std::future::pending())
        .await
        .map(|_| ())
}

/// Runs the agent, holding `lock` for the home, until Ctrl-C, a terminate signal, `quit`
/// completes or a window asks it to quit, with the app channel open for windows. It calls `ready` once windows can connect.
/// Until first run is done it waits, and calls `onboard` once so a window can walk the owner
/// through it. An install with a model key from before first run was kept counts as done. It links
/// with the other PCs before it waits. A PC that joined another serves at once, without a model
/// until it takes the model and its key from there. It quits by itself once another PC restored a
/// backup, and says that dotori is to start again, as when a window unpacked one here.
pub(crate) async fn serve(
    home: Home,
    lock: Exclusive,
    onboard: Option<impl FnOnce()>,
    ready: impl FnOnce(),
    quit: impl Future<Output = ()>,
) -> Result<After, String> {
    let again = AtomicBool::new(false);
    let store = PcStore::new(&home);
    serve_until(home, lock, onboard, ready, quit, &again).await?;
    let restores = matches!(store.restoring(), Ok(Some(_)));
    Ok(if again.load(Ordering::SeqCst) || restores {
        After::StartsAgain
    } else {
        After::Ends
    })
}

async fn serve_until(
    home: Home,
    lock: Exclusive,
    onboard: Option<impl FnOnce()>,
    ready: impl FnOnce(),
    quit: impl Future<Output = ()>,
    again: &AtomicBool,
) -> Result<(), String> {
    let stop = stop_signal();
    keep_to_itself();
    dotori_connectors::attachment::attachments_in(
        home.work().join(dotori_mcp::downloads::ATTACHMENTS_FOLDER),
    );
    dotori_native::return_freed_memory_at_once();
    let _lock = lock;
    let store = PcStore::new(&home);
    if let Err(error) = store.take_over_shared_browser() {
        eprintln!("dotori: the sites of the browser all PCs shared were not kept: {error}");
    }
    let seen = crate::settings::changes(&home.settings());
    live::take_settings(&home);
    let vault = Arc::new(Vault::new(&home));
    let settings_copies = Arc::new(SettingsCopies::new(home.settings()));
    let settings = Settings::load(&home.settings())?;
    let usage = Usage::of(&home);
    let meter = Some(Arc::new(usage::Counting(Arc::clone(&usage))) as Arc<dyn Meter>);
    let here = peers::name(&settings);
    let links = Links::new()?;
    let peers = peers::start(&home, &settings, &links.handle())
        .await
        .map(|(hub, heard)| {
            let rest = take_shared(
                &links.handle(),
                heard,
                store.clone(),
                Arc::clone(&settings_copies),
                Arc::clone(&vault),
            );
            (hub, rest)
        });
    let (persona, mut told) = tokio::sync::watch::channel(identity::persona());
    let _following = Following(tokio::spawn(follow_settings(
        home.clone(),
        seen,
        peers.as_ref().map(|(hub, _)| Arc::clone(hub)),
        persona,
    )));
    let mut stop = std::pin::pin!(stop);
    let _old = Following(tokio::spawn(refill::drop_old_daily(home.clone())));
    let behind = refill::falls_behind(&home, peers.as_ref().map(|(hub, _)| Arc::clone(hub)), again);
    let mut quit = std::pin::pin!(async {
        tokio::select! {
            () = quit => {}
            () = behind => {}
        }
    });
    let (settings, model) =
        match model_when_set_up(&home, &vault, meter.clone(), onboard, &mut stop, &mut quit).await?
        {
            Keyed::Ready(settings, model) => (*settings, model),
            Keyed::Stopped(stopped) => return stopped,
        };
    match language::settle(&home.settings()) {
        Ok(Some(_)) => live::take_settings(&home),
        Ok(None) => {}
        Err(error) => eprintln!("dotori: the language was not saved: {error}"),
    }
    let secrets = vault::secret_names(&settings, &vault);
    let basic = basic(&home, &secrets, &vault);
    dotori_reach::install(basic.reach.clone());
    let ground = Ground::new(Reach::here(Some(home.private())), home.work());
    let pc_tools = Arc::new(PcTools::new(basic, ground.clone(), here.clone()));
    let routed: Arc<OnceLock<Arc<BrowserRoute>>> = Arc::default();
    let browse: Browser = {
        let routed = Arc::clone(&routed);
        Arc::new(move |browse: Browse| {
            let routed = Arc::clone(&routed);
            Box::pin(async move {
                match routed.get() {
                    Some(route) => route.for_sub_session(browse).await.map(Given::from),
                    None => Err(String::from("dotori is still starting; try again")),
                }
            })
        })
    };
    let connectors = Arc::new(ForSubSessions(Arc::clone(&pc_tools)));
    let (memory, channel) = memory_search::start(
        &home,
        &vault,
        &settings,
        peers.is_some(),
        browse,
        connectors,
    )
    .await?;
    let shared = match tools::SharedTools::start(channel).await {
        Ok(tools) => Some(Arc::new(tools)),
        Err(error) => {
            eprintln!("dotori: no shared tools: {error}");
            None
        }
    };
    let tabbed: Arc<dyn InTab> = match &shared {
        Some(tools) => Arc::clone(tools) as Arc<dyn InTab>,
        None => Arc::new(NoTools),
    };
    let delegated = Arc::new(Delegated::default());
    let handoff = Arc::new(Handoff::new(Arc::clone(&delegated)));
    let fleet = Arc::new(Fleet::default());
    let desktops = Desktops::new(Desktops::helper(), home.work(), home.settings());
    let permits = Arc::new(Permits::default());
    let build_sub_sessions = {
        let home = home.clone();
        let shared = shared.clone();
        let fleet = Arc::clone(&fleet);
        let permits = Arc::clone(&permits);
        let delegated = Arc::clone(&delegated);
        move |settings: &Settings| -> Arc<dyn SubSessionRunner> {
            let providers = settings
                .sub_sessions
                .clone()
                .unwrap_or_default()
                .effective();
            fleet.set_own(providers.iter().map(Listed::of).collect());
            chosen_sub_sessions(
                &home,
                settings,
                shared.clone(),
                permits.clone(),
                Arc::clone(&delegated),
            )
        }
    };
    let records = open_record(&home)?;
    let runs: Arc<dyn RunRecord> = Arc::new(records.clone());
    let returns = records.clone();
    let before = Arc::new(Recorded::new(records.clone(), store.lives_since()));
    let turn = Arc::default();
    let routines = Routines::of(&home);
    let skills = Skills::of(&home);
    let web: Arc<dyn Web> = match WebFetch::new() {
        Ok(web) => Arc::new(web),
        Err(error) => {
            eprintln!("dotori: routine checks cannot reach the web: {error}");
            Arc::new(routines::NoWeb)
        }
    };
    let live_model = LiveModel::new(model);
    let activity = Activity::new();
    let topics = Topics::of(&home);
    let instructions = Arc::new(Attach::new(home.settings(), Arc::clone(&topics)));
    let judge = Arc::new(Judge::new(
        Arc::clone(&live_model) as Arc<dyn Model>,
        Arc::clone(&instructions),
        ground,
    ));
    judge.looks_through(Arc::clone(&pc_tools));
    judge.hands_to(Arc::clone(&fleet));
    let outbound = Arc::new(Outbound::new(Arc::clone(&judge)));
    let own_work = Arc::new(OwnWork::default());
    let silent_ends = Arc::new(SilentEnds::default());
    let recall = Arc::new(Recall::new(
        recall::nearest(Arc::clone(&memory)),
        recall::ready(Arc::clone(&memory)),
    ));
    let model: Arc<dyn Model> = Arc::new(MainModel {
        model: Arc::clone(&live_model) as Arc<dyn Model>,
        turn: Arc::clone(&turn),
        instructions,
        skills: Arc::clone(&skills),
        topics: Arc::clone(&topics),
        recall: Arc::clone(&recall),
        routines: Arc::clone(&routines),
        activity: Arc::clone(&activity),
        fleet: Arc::clone(&fleet),
        heed: desktops.heed(),
        judge: Arc::clone(&judge),
        silent_ends: Arc::clone(&silent_ends),
        outbound: Arc::clone(&outbound),
        own_work: Arc::clone(&own_work),
        pcs: Arc::clone(&pc_tools),
    });
    let site_model = Arc::clone(&live_model) as Arc<dyn Model>;
    let extraction = Extraction::new(
        Arc::clone(&memory),
        Arc::clone(&live_model) as Arc<dyn Model>,
        Arc::clone(&routines),
    );
    let owner: Arc<dyn InTab> = match &shared {
        Some(tools) => tools.owner(),
        None => Arc::new(NoTools),
    };
    let browser = BrowserRoute::new(tabbed, owner);
    browser.bring_files_with(&pc_tools);
    let _ = routed.set(Arc::clone(&browser));
    let (app, door) = AppChannel::bind().map_err(|error| error.to_string())?;
    app.shape(|event| crate::greeting::shown(event).map(crate::worded::outcome::with_came));
    let script_connectors = ScriptConnectors::of(&home);
    let _script_watch = Following(Arc::clone(&script_connectors).watch());
    let mut card_logins = None;
    if let Some(windows) = peers.as_ref().and_then(|(hub, _)| hub.windows()) {
        app.serve_windows(windows);
        let store = PcStore::new(&home);
        app.screen_door(ScreenDoor::new(move || {
            store.door(Name::Screen).ok().flatten()
        }));
        let drawer = Drawer::new(
            Arc::clone(&routines),
            Arc::clone(&memory),
            Arc::clone(&skills),
            Arc::clone(&usage),
            Pages::new(&home).with_script_connectors(Arc::clone(&script_connectors)),
            crate::worded::drawer::IconFolders {
                sites: home.site_icons(),
                connectors: home.connector_icons(),
            },
            home.record(),
        )
        .with_topics(Arc::clone(&topics));
        card_logins = Some(drawer.logins());
        app.keeping(Arc::new(drawer));
    }
    app.on_pc(here.clone());
    let app = Arc::new(app);
    if let Some(logins) = card_logins {
        logins.answer_cards_of(&app);
    }
    tokio::spawn(silent_ends.show(app.working_changes(), Arc::clone(&app)));
    delegated.serve(Arc::clone(&app));
    app.persona(identity::persona());
    let telling = Arc::clone(&app);
    let _telling = Following(tokio::spawn(async move {
        while told.changed().await.is_ok() {
            let persona = told.borrow_and_update().clone();
            telling.persona(persona);
        }
    }));
    let asked = app.quit_asked();
    let mut quit = std::pin::pin!(async move {
        tokio::select! {
            () = quit => {}
            () = asked => {}
        }
    });
    let (rooms, screen_lines) = RoomCards::new(Arc::clone(&app));
    tokio::spawn(room_cards::tap(
        home.clone(),
        Arc::clone(&rooms),
        screen_lines,
    ));
    let slots = Arc::new(ChannelSlots::new()?);
    rooms.connect(&slots.all());
    channel_states::follow(&store, slots.links());
    let relayed_at = live::looked(&home.settings(), &vault);
    let (relay_settings, relayed_at) = match Settings::load(&home.settings()) {
        Ok(fresh) => (fresh, Some(relayed_at)),
        Err(_) => (settings.clone(), None),
    };
    let hidden = vault::secret_names(&relay_settings, &vault);
    let logins = vault::connector_logins(&vault, &store);
    let (wanted, wrong) = relay_settings.relays(vault::lookup(&vault), true, &hidden, &logins);
    let mut connected = RelaySet::keeping_pictures(home.work());
    let failed = connected.connect(wanted).await;
    connector_states::write(&store, Relayer::Daemon, &connected.states());
    let _states_follower =
        connector_states::follow(store.clone(), Relayer::Daemon, connected.watch());
    for problem in wrong.iter().chain(&failed) {
        eprintln!("dotori: an MCP server is left out: {problem}");
    }
    let tls: Arc<dyn TlsDialer> = Arc::new(PublicTls);
    let relayed = connected.tools();
    let initial_mcp_asked = live::asked(&relay_settings);
    let asked = live::asked_with_scripts(&relay_settings, &script_connectors)
        .unwrap_or_else(|_| initial_mcp_asked.clone());
    let forget_copies: Arc<OnceLock<Arc<Copies>>> = Arc::default();
    let forget_agent: Arc<Mutex<Option<Forgets>>> = Arc::default();
    let forget: Arc<dyn Tool> = Arc::new(Forget {
        store: records.clone(),
        memory: Arc::clone(&memory),
        copies: Arc::clone(&forget_copies),
        agent: Arc::clone(&forget_agent),
    });
    erased::follow(
        &memory,
        erased::Holders {
            recall: Arc::clone(&recall),
            store: records.clone(),
            copies: Arc::clone(&forget_copies),
            agent: Arc::clone(&forget_agent),
        },
    );
    let keeper = Arc::new(Shelf {
        skills: Arc::clone(&skills),
        vault: Arc::clone(&vault),
    });
    let mut own: Vec<Arc<dyn Tool>> = vec![Arc::clone(&forget)];
    own.extend(skill_tools::tools(&keeper));
    let own = Arc::new(own);
    let mut guarded_tools: Vec<Arc<dyn Tool>> = own.to_vec();
    guarded_tools.extend(relayed);
    let guarded = Arc::new(Guarded::new(
        guarded_tools,
        Arc::clone(&browser) as Arc<dyn Toolbox>,
    ));
    let asking = Asking::new(
        asked,
        Arc::new(OnPcs {
            tools: Arc::clone(&pc_tools),
            rest: Arc::clone(&guarded) as Arc<dyn Toolbox>,
        }),
        Arc::clone(&app),
        Arc::clone(&rooms),
    );
    asking.judged_by(Arc::clone(&judge));
    asking.on_pc(here.clone());
    asking.works_through(Arc::clone(&pc_tools));
    let asking = Arc::new(asking);
    let script_reloader = Arc::new(relays::ScriptReloader {
        vault: Arc::clone(&vault),
        connectors: Arc::clone(&script_connectors),
        guarded: Arc::clone(&guarded),
        asking: Arc::clone(&asking),
        web: Arc::clone(&web),
        tls: Arc::clone(&tls),
        live_mcp: Mutex::new(relays::LiveMcp {
            asked: initial_mcp_asked,
            relays: relay_settings.mcp.clone(),
        }),
        lock: tokio::sync::Mutex::new(()),
    });
    script_reloader.sync().await;
    let _script_reload_watch = Following(Arc::clone(&script_reloader).watch());
    let sub_sessions = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        build_sub_sessions(&settings),
        Arc::clone(&fleet),
    ));
    sub_sessions.checked_by(Arc::clone(&outbound));
    let checks: Arc<dyn CheckToolbox> = Arc::new(DaemonCheckToolbox {
        asking: Arc::clone(&asking),
        desktops: Arc::clone(&desktops),
        browser: Arc::clone(&browser),
        connectors: Some(Arc::clone(&script_connectors)),
        settings: Some(home.settings()),
    });
    tokio::spawn(memory_screen::take_back_splits(
        app.splits(),
        Arc::clone(&memory),
    ));
    tokio::spawn(memory_screen::erase_offered(
        app.forgets(),
        Arc::clone(&guarded),
        Arc::clone(&memory),
    ));
    if let Some(shared) = &shared {
        let shared = Arc::clone(shared);
        tokio::spawn(async move {
            loop {
                time::sleep(Duration::from_secs(1)).await;
                let _ = shared.refresh().await;
            }
        });
    }
    let connected = Arc::new(tokio::sync::Mutex::new(connected));
    tokio::spawn(relays::keep_fresh(Arc::clone(&connected)));
    tokio::spawn(relays::retry(
        Arc::clone(&connected),
        Arc::clone(&guarded),
        Arc::clone(&own),
        store.clone(),
    ));
    let relay_reloader = relays::RelayReloader {
        vault: Arc::clone(&vault),
        guarded: Arc::clone(&guarded),
        own: Arc::clone(&own),
        connected: Arc::clone(&connected),
        scripts: Arc::clone(&script_reloader),
        store: store.clone(),
    };
    let reload = relay_reloader.watcher();
    {
        let asking = Arc::clone(&asking);
        tokio::spawn(room_cards::follow(
            Arc::clone(&rooms),
            app.published(),
            move |id| asking.status(id),
        ));
    }
    let seats = notices::seats::Seats::new(Arc::clone(&app), store.clone());
    tokio::spawn(notices::seats::keep(app.seats(), Arc::clone(&seats)));
    tokio::spawn(notices::follow(
        Arc::clone(&app),
        Arc::new(notices::Everywhere(vec![
            Arc::new(notices::Desktop::new(Arc::clone(&app))),
            Arc::new(notices::phones::Phones::new(
                Arc::clone(&app),
                Arc::clone(&seats),
                notices::phones::EXPO,
            )),
        ])),
    ));
    let main_keeper: Arc<OnceLock<Arc<Keeper>>> = Arc::default();
    let _live = Following(tokio::spawn(live::follow(Followed {
        home: home.clone(),
        vault: Arc::clone(&vault),
        main: live_model,
        sub_sessions: Arc::clone(&sub_sessions),
        build_sub_sessions: Box::new(build_sub_sessions),
        slots: Arc::clone(&slots),
        before: Arc::clone(&before) as Arc<dyn HeardBefore>,
        relayed_at,
        reload: Some(reload),
        memory: Some(Arc::clone(&memory)),
        keeper: Arc::clone(&main_keeper),
        fleet: Arc::clone(&fleet),
        meter,
        asking: Some(Arc::clone(&asking)),
    })));
    let (outcomes, outcomes_heard) = mpsc::unbounded_channel();
    let decision = Arc::new(DecisionChannel::new(outcomes_heard));
    let (topic_channel, topic_deliver) = TopicChannel::new(Arc::clone(&topics));
    let forms = Arc::new(Forms::new(
        Arc::clone(&app),
        Arc::clone(&vault),
        home.settings(),
    ));
    asking.show_between_acts(desktops.hand());
    forms.show_between_acts(desktops.hand());
    desktops.hold_for({
        let (asking, forms) = (Arc::clone(&asking), Arc::clone(&forms));
        Arc::new(move || asking.cards_wait() || forms.waits())
    });
    let sync_reload = {
        let scripts = Arc::clone(&script_reloader);
        let relays = relay_reloader.clone();
        let settings_path = home.settings();
        Arc::new(
            move |scope: crate::main_tools::connector_changes::ReloadScope| {
                let scripts = Arc::clone(&scripts);
                let relays = relays.clone();
                let settings_path = settings_path.clone();
                Box::pin(async move {
                    match scope {
                        crate::main_tools::connector_changes::ReloadScope::Scripts => {
                            scripts.sync().await
                        }
                        crate::main_tools::connector_changes::ReloadScope::All => {
                            let loaded =
                                tokio::task::spawn_blocking(move || Settings::load(&settings_path))
                                    .await;
                            if let Ok(Ok(fresh)) = loaded {
                                relays.apply(fresh).await;
                            }
                        }
                    }
                }) as dotori_core::BoxFuture<'static, ()>
            },
        )
    };
    let kept = records.clone();
    let main_tools = Arc::new(MainTools {
        turn: Arc::clone(&turn),
        memory: Arc::clone(&memory),
        store: records.clone(),
        settings: home.settings(),
        routines: Arc::clone(&routines),
        web: Arc::clone(&web),
        sites: Some(Arc::new(VaultListing::new(Arc::clone(&vault)))),
        rooms: Some(Arc::new(RoomReading {
            chats: slots.all(),
            routines: Arc::clone(&routines),
        })),
        topics: Some(Arc::new(TopicTools {
            topics: Arc::clone(&topics),
            app: Arc::clone(&app),
            record_folder: home.record(),
            routines: Arc::clone(&routines),
            turn: Arc::clone(&turn),
            deliver: topic_deliver,
            pcs: Arc::clone(&pc_tools),
        })),
        cards: Some(Arc::new(CardAnswers {
            asking: Arc::clone(&asking),
            topics: Arc::clone(&topics),
            judge,
            turn,
            app: Arc::clone(&app),
        })),
        connectors: Some(Arc::new(ConnectorTools {
            connectors: Arc::clone(&script_connectors),
            settings: home.settings(),
            vault: Arc::clone(&vault),
            store: store.clone(),
            asking: Arc::clone(&asking),
            web: Arc::clone(&web),
            tls: Arc::clone(&tls),
            reload: sync_reload,
            pcs: Arc::clone(&pc_tools),
        })),
        checks: Arc::clone(&checks),
        leave: Some(Arc::new(Leave {
            vault: Arc::clone(&vault),
            asking: Arc::clone(&asking),
        })),
        shared: Arc::new(Drafted {
            inner: Arc::new(Previewed {
                inner: Arc::new(Waits {
                    asking: Arc::clone(&asking),
                    owner: browser.owner_route(),
                    forms: Arc::clone(&forms),
                    outcomes: outcomes.clone(),
                }),
                store: records.clone(),
                memory: Arc::clone(&memory),
            }),
            keeper,
            web: Arc::clone(&web),
        }),
    });
    let toolbox: Arc<dyn Toolbox> = Arc::new(Placed {
        tools: Arc::clone(&pc_tools),
        rest: Arc::clone(&main_tools) as Arc<dyn Toolbox>,
    });
    match records.load().await {
        Ok(earlier) => {
            for (topic, mut lines) in history::lines_by_topic(&earlier) {
                for line in &mut lines {
                    history::with_words(line, &kept, &memory).await;
                }
                app.show_earlier(topic.as_deref(), &lines);
            }
        }
        Err(error) => eprintln!("dotori: the earlier conversation cannot be shown: {error}"),
    }
    topics.sync_to(&app);
    tokio::spawn(topics::handle_actions(
        app.topic_actions(),
        Arc::clone(&topics),
        Arc::clone(&app),
    ));
    tokio::spawn(room_names::follow(
        Arc::clone(&app),
        slots.all(),
        room_names::Timing::DEFAULT,
    ));
    let (records, linked, heard) =
        link(peers, records, &app, &main_keeper, &store, &links.handle());
    let records: Arc<dyn RecordStore> = Arc::new(Watched {
        store: records,
        activity: Arc::clone(&activity),
    });
    let talk = Arc::new(Talk::default());
    let records: Arc<dyn RecordStore> = Arc::new(Overheard {
        store: records,
        talk: Arc::clone(&talk),
    });
    recall.keep_in(Arc::clone(&records));
    let files = FileRelay::new(Places {
        work: home.work(),
        record: home.record(),
        device: store.device()?,
        name: here.clone(),
    });
    app.seeking(Arc::clone(&files) as Arc<dyn Seeking>);
    pc_tools.move_files_with(Arc::clone(&files));
    let own_screen = shared
        .clone()
        .map(|shared| shared as Arc<dyn BrowserScreen>);
    let browsers = Browsers::new();
    let screen = ScreenRelay::new(own_screen.clone(), Arc::clone(&browsers));
    if let Some(linked) = &linked {
        before.link(linked.clone());
        screen.link(linked.clone());
        browsers.link(linked.clone(), own_screen);
    }
    let (screen_door, screen_way) =
        dotori_link::door::open(Name::Screen).map_err(|error| error.to_string())?;
    tokio::spawn(Arc::clone(&screen).serve(screen_way.admit().map_err(|error| error.to_string())?));
    asking.keep_in(Book {
        store: kept.clone(),
        records: Arc::clone(&records),
        pc: linked.as_ref().map(|linked| linked.own.clone()),
        main: {
            let linked = linked.clone();
            Box::new(move || linked.as_ref().is_none_or(Linked::runs_main))
        },
        reached: {
            let linked = linked.clone();
            Box::new(move |pc| {
                linked
                    .as_ref()
                    .is_some_and(|linked| linked.hub.linked().iter().any(|(key, _)| key == pc))
            })
        },
        key_of: {
            let linked = linked.clone();
            Box::new(move |device| linked.as_ref()?.hub.key_of_device(device))
        },
        pc_named: {
            let linked = linked.clone();
            Box::new(move |pc| places::known(linked.as_ref()?, pc))
        },
        outcomes: outcomes.clone(),
        forms: Arc::clone(&forms),
        runs: {
            let main_tools = Arc::downgrade(&main_tools);
            Box::new(move |by, topic| {
                let main_tools = main_tools.upgrade();
                Box::pin(async move { main_tools?.allowed(&by, topic.as_deref()).await })
            })
        },
        connector: {
            let (settings, scripts) = (home.settings(), Arc::clone(&script_connectors));
            Arc::new(move |tool| live::connector_of(&settings, &scripts, tool))
        },
        words: {
            let memory = Arc::clone(&memory);
            Box::new(move |call| {
                let (store, memory) = (kept.clone(), Arc::clone(&memory));
                Box::pin(async move { forget::with_words(&store, &memory, call).await })
            })
        },
    });
    let (fill_tx, fills) = mpsc::unbounded_channel();
    tokio::spawn(asked::pass_fills(app.fills(), fill_tx.clone()));
    tokio::spawn(asked::fill_forms(
        fills,
        Arc::clone(&asking),
        Arc::clone(&forms),
        linked.clone(),
    ));
    {
        let linked = linked.clone();
        tokio::spawn(recall::ready_when_watched(
            app.watched(),
            recall::ready(Arc::clone(&memory)),
            move || linked.as_ref().is_none_or(Linked::runs_main),
        ));
    }
    {
        let linked = linked.clone();
        let memory = Arc::clone(&memory);
        let gaining = (linked.clone(), Arc::clone(&memory));
        tokio::spawn(extraction::follow(
            extraction,
            activity,
            move || writes_memory(linked.as_ref(), &memory),
            move || {
                let (linked, memory) = gaining.clone();
                async move { until_writes_memory(linked.as_ref(), &memory).await }
            },
            Timing::DEFAULT,
        ));
    }
    {
        tokio::spawn(site_skills::follow(
            SiteSkills::new(
                store.clone(),
                Arc::clone(&skills),
                Arc::clone(&vault),
                site_model,
            ),
            site_skills::Timing::DEFAULT,
        ));
    }
    if let Some(linked) = &linked {
        if let Err(error) = Handoff::close_open(records.as_ref(), &linked.own).await {
            eprintln!("dotori: the jobs this PC ran before it stopped stay open: {error}");
        }
        let accounts = Arc::clone(&vault);
        let runs_job = runs_job(Arc::clone(&records));
        pc_tools.serve_jobs(Arc::clone(&runs_job));
        browser.link(
            BrowserLinks {
                linked: linked.clone(),
                store: store.clone(),
                shown: browsers.shown(),
                has_account: Arc::new(move |site, unasked| {
                    accounts::kept_on(&accounts, site, unasked)
                }),
            },
            runs_job,
        );
        files.link(linked.clone());
        handoff.bring_files_with(Arc::clone(&files));
        handoff.link(linked.clone(), Arc::clone(&records));
        tokio::spawn(Arc::clone(&handoff).tell_of_away());
        delegated.link(linked.clone());
        tokio::spawn(Arc::clone(&delegated).follow_reach(linked.clone()));
        fleet.link(linked.clone());
        desktops.link(linked.clone());
        pc_tools.link(linked.clone());
        tokio::spawn(Arc::clone(&pc_tools).share_connectors(Source {
            settings: home.settings(),
            store: store.clone(),
            tools: Arc::clone(&guarded) as Arc<dyn Toolbox>,
        }));
        seats.link(linked.clone());
        tokio::spawn(notices::seats::share(Arc::clone(&seats), linked.clone()));
    }
    tokio::spawn(jobs::write_refresher(linked.clone(), store.clone()));
    if let Some(linked) = linked.clone() {
        tokio::spawn(site_browsers::share(linked.clone(), store.clone()));
        tokio::spawn(jobs::write_moves(linked, store.clone()));
    }
    let replication = linked
        .clone()
        .map(|linked| Replication::start(linked, Arc::clone(&memory), home.graph()));
    let route = Route::new(linked.clone(), here);
    route.heeded_by(desktops.heed());
    tokio::spawn(asked::retry_when_asked(app.retries(), Arc::clone(&route)));
    {
        let mut job_stops = app.job_stops();
        let handoff = Arc::clone(&handoff);
        let app = Arc::clone(&app);
        tokio::spawn(async move {
            while let Some(id) = job_stops.recv().await {
                let handoff = Arc::clone(&handoff);
                let app = Arc::clone(&app);
                tokio::spawn(async move {
                    if handoff.stop(&id).await.is_err() {
                        app.job_stop_failed(id);
                    }
                });
            }
        });
    }
    let (decide_tx, decisions) = mpsc::unbounded_channel::<(Decision, bool)>();
    tokio::spawn(asked::pass_clicks(app.decisions(), decide_tx.clone()));
    permits.bind(Arc::clone(&asking), linked.clone());
    tokio::spawn(asked::decide(
        decisions,
        Arc::clone(&asking),
        outcomes,
        linked.clone(),
    ));
    let caught = heard.as_ref().map(|hearing| Arc::clone(&hearing.caught));
    let copied = heard.as_ref().map(|hearing| Arc::clone(&hearing.copies));
    if let Some(copies) = &copied {
        let _ = forget_copies.set(Arc::clone(copies));
        tokio::spawn(hearing::drop_forgotten(
            Arc::clone(copies),
            Arc::clone(&memory),
        ));
        let (handoff, arrivals) = (Arc::clone(&handoff), copies.arrivals());
        let (asking, route) = (Arc::clone(&asking), Arc::clone(&route));
        tokio::spawn(async move { handoff.show_late(arrivals, &asking, &route).await });
    }
    if let (
        Some(linked),
        Some(Hearing {
            heard,
            jobs,
            copies,
            handled,
            ..
        }),
    ) = (linked.clone(), heard)
    {
        let app = Arc::clone(&app);
        let route = Arc::clone(&route);
        tokio::spawn(routines::share(
            Arc::clone(&routines),
            Arc::clone(&linked.hub),
        ));
        tokio::spawn(skills::share(Arc::clone(&skills), Arc::clone(&linked.hub)));
        tokio::spawn(script_connectors::replication::share(
            Arc::clone(&script_connectors),
            Arc::clone(&linked.hub),
        ));
        tokio::spawn(topics::share(Arc::clone(&topics), Arc::clone(&linked.hub)));
        tokio::spawn(usage::share(Arc::clone(&usage), Arc::clone(&linked.hub)));
        let (words_tx, words) = mpsc::unbounded_channel::<Heard>();
        tokio::spawn(hearing::pass_on(
            words,
            linked.clone(),
            Arc::clone(&route),
            Arc::clone(&app),
        ));
        tokio::spawn(hearing::flush_every(Arc::clone(&route)));
        let refill = Arc::new(Refill::new(store.clone()));
        if let Some(replication) = replication.clone() {
            let (refill, settings_copies) = (Arc::clone(&refill), Arc::clone(&settings_copies));
            let (linked, copies) = (linked.clone(), Arc::clone(&copies));
            tokio::spawn(async move {
                refill
                    .finish(&linked, &settings_copies, &copies, &replication)
                    .await;
            });
        }
        {
            let settings_copies = Arc::clone(&settings_copies);
            let linked = linked.clone();
            tokio::spawn(async move { settings_copies.share(linked).await });
        }
        {
            let vault = Arc::clone(&vault);
            let linked = linked.clone();
            tokio::spawn(vault::share(vault, linked));
        }
        tokio::spawn(Arc::clone(&sub_sessions).hear_all(jobs));
        tokio::spawn(
            Hearers {
                linked,
                app,
                fleet: Arc::clone(&fleet),
                desktops: Arc::clone(&desktops),
                pc_tools: Arc::clone(&pc_tools),
                permits: Arc::clone(&permits),
                decisions: decide_tx,
                fills: fill_tx,
                handoff: Arc::clone(&handoff),
                delegated: Arc::clone(&delegated),
                refill,
                settings_copies,
                vault: Arc::clone(&vault),
                replication,
                browser,
                browsers: Arc::clone(&browsers),
                screen: Arc::clone(&screen),
                files: Arc::clone(&files),
                store: store.clone(),
                seats,
                routines: Arc::clone(&routines),
                skills: Arc::clone(&skills),
                script_connectors: Arc::clone(&script_connectors),
                topics: Arc::clone(&topics),
                usage: Arc::clone(&usage),
                copies,
                words: words_tx,
                handled,
            }
            .hear(heard),
        );
    }
    {
        let app = Arc::clone(&app);
        let route = Arc::clone(&route) as Arc<dyn Inbox>;
        tokio::spawn(async move {
            if let Err(error) = app.run(route).await {
                eprintln!("dotori: windows cannot reach dotori: {error}");
            }
        });
    }
    if let Some(linked) = linked.clone()
        && let Some(holder) = linked.keeper.watch(MAIN_JOB)
    {
        tokio::spawn(jobs::follow_main(
            linked,
            holder,
            Arc::clone(&route),
            Arc::clone(&app),
        ));
    }
    if let Some(linked) = linked.clone() {
        tokio::spawn(crate::confirm::pass_on(Arc::clone(&asking), linked));
    }
    if let Some(linked) = linked.clone() {
        let app = Arc::clone(&app);
        tokio::spawn(jobs::tell_browser_shown(linked, browsers.shown(), app));
    }
    let turn = Turn {
        lives_since: store.lives_since(),
        outbound,
        own_work,
        app: Arc::clone(&app),
        route: Arc::clone(&route),
        rooms: Arc::clone(&rooms),
        slots: Arc::clone(&slots),
        routines: Arc::clone(&routines),
        web: Arc::clone(&web),
        vault: Arc::clone(&vault),
        checks: Arc::clone(&checks),
        runs: Arc::clone(&runs),
        returns: returns.clone(),
        decision: Arc::clone(&decision),
        topic_channel: Arc::clone(&topic_channel),
        records: Arc::clone(&records),
        talk,
        desktops: Arc::clone(&desktops),
        model: Arc::clone(&model),
        fleet: Arc::clone(&fleet),
        memory: Arc::clone(&memory),
        asking: Arc::clone(&asking),
        toolbox: Arc::clone(&toolbox),
        topics: Arc::clone(&topics),
        sub_sessions: Arc::clone(&sub_sessions),
        handoff: Arc::clone(&handoff),
        pc_tools: Arc::clone(&pc_tools),
        linked: linked.clone(),
    };
    let config = AgentConfig {
        queue_capacity: QUEUE,
        seen_capacity: SEEN,
        tool_timeout: TOOL_TIMEOUT,
        gather_for: gather_for(),
        past_until: u64::try_from(store.lives_since())
            .ok()
            .filter(|since| *since > 0)
            .map(|since| UNIX_EPOCH + Duration::from_millis(since)),
    };
    store.open_door(&screen_door)?;
    store.open_door(&door)?;
    eprintln!("dotori: running");
    ready();
    let mut still_ending = JoinSet::new();
    let stopped = loop {
        while let Some(ended) = still_ending.try_join_next() {
            ended_late(ended);
        }
        tokio::select! {
            () = answers_next(linked.as_ref(), caught.as_deref()) => {}
            stopped = &mut stop => {
                close_windows(&app).await;
                break stopped;
            }
            () = &mut quit => {
                close_windows(&app).await;
                break Ok(());
            }
        }
        let ports = turn.ports().await;
        desktops.forget_allowed();
        asking.restore().await;
        let own = linked.as_ref().map(|linked| linked.own.clone());
        let agent = Agent::spawn_continuing(config.clone(), ports, handoff.running(), own)
            .await
            .map_err(|error| error.to_string())?;
        handoff.serve(Some(agent.returns()));
        route.retries_to(agent.retries());
        route.takeovers_to(agent.takeovers()).await;
        *forget_agent.lock().expect("unpoisoned") = Some(agent.forgets());
        if linked.is_some() {
            eprintln!("dotori: this PC runs the assistant now");
        }
        let ended = tokio::select! {
            () = lost(linked.as_ref()) => Ended::Lost,
            stopped = &mut stop => Ended::Stopped(stopped),
            () = &mut quit => Ended::Stopped(Ok(())),
        };
        route.elsewhere();
        handoff.serve(None);
        *forget_agent.lock().expect("unpoisoned") = None;
        let mut agent = match &ended {
            Ended::Stopped(_) => {
                close_windows(&app).await;
                handoff.quit();
                pc_tools.end_commands().await;
                let agent = agent.quit().await;
                handoff.stop_all();
                agent
            }
            Ended::Lost => agent.hand_off().await,
        };
        route.leave(mem::take(&mut agent.left)).await;
        {
            let route = Arc::clone(&route);
            still_ending.spawn(async move { route.leave_late(agent).await });
        }
        if let (Ended::Lost, Some(linked)) = (&ended, &linked) {
            main_session::ask_backlog(linked, &app);
        }
        asking.let_go().await;
        for outcome in decision.unheard().await {
            asking.keep_outcome(&outcome).await;
        }
        desktops.forget_allowed();
        match ended {
            Ended::Stopped(stopped) => break stopped,
            Ended::Lost => eprintln!("dotori: another PC runs the assistant now"),
        }
    };
    pc_tools.end_commands().await;
    let reached = linked
        .as_ref()
        .map(|linked| linked.hub.linked())
        .unwrap_or_default();
    if let Some(linked) = &linked
        && !reached.is_empty()
    {
        pass_cards_on(linked, &asking, &reached).await;
        stored_there(&reached, copied.as_deref()).await;
        linked.keeper.release_all();
    }
    let mut any_late = false;
    while let Some(ended) = still_ending.join_next().await {
        any_late |= ended_late(ended);
    }
    if !reached.is_empty() && (any_late || route.has_words()) {
        let _ = tokio::join!(
            stored_there(&reached, copied.as_deref()),
            time::timeout(RECORD_STORED, route.passed_on())
        );
    }
    if let Err(error) = store.close_door(&door) {
        eprintln!("dotori: windows may still try to reach this dotori: {error}");
    }
    if let Err(error) = store.close_door(&screen_door) {
        eprintln!("dotori: windows may still try to reach the browser's screen: {error}");
    }
    if let Some(linked) = &linked {
        linked.keeper.release_all();
        let _ = tokio::join!(
            time::sleep(RELEASE_SENT),
            time::timeout(LEARNED_KEPT, linked.hub.keep_learned())
        );
    }
    stopped
}

fn ended_late(ended: Result<bool, JoinError>) -> bool {
    ended.unwrap_or_else(|error| match error.try_into_panic() {
        Ok(panic) => std::panic::resume_unwind(panic),
        Err(_) => false,
    })
}

async fn pass_cards_on(linked: &Linked, asking: &Asking, reached: &[(String, String)]) {
    let main = linked.main_pc();
    let next = reached
        .iter()
        .find(|(key, _)| main.as_ref() == Some(key))
        .or(reached.first());
    let Some((next, _)) = next else {
        return;
    };
    asking.pass_on(next).await;
}

async fn stored_there(pcs: &[(String, String)], copies: Option<&Copies>) {
    if let Some(copies) = copies {
        let _ = time::timeout(RECORD_STORED, copies.stored_by(pcs)).await;
    }
}

async fn answers_next(linked: Option<&Linked>, caught: Option<&Caught>) {
    loop {
        gained(linked).await;
        let (Some(linked), Some(caught)) = (linked, caught) else {
            return;
        };
        time::sleep(SETTLE).await;
        caught.up().await;
        if linked.keeper.holds(MAIN_JOB) {
            return;
        }
    }
}

fn writes_memory(linked: Option<&Linked>, memory: &Memory) -> bool {
    linked.is_none_or(Linked::runs_main) && memory.leads()
}

async fn until_writes_memory(linked: Option<&Linked>, memory: &Memory) {
    loop {
        gained(linked).await;
        memory.led().await;
        if writes_memory(linked, memory) {
            return;
        }
        time::sleep(SETTLE).await;
    }
}

async fn close_windows(app: &AppChannel) {
    if time::timeout(WINDOWS_TOLD, app.quit()).await.is_err() {
        eprintln!("dotori: a window did not take the word that dotori quits");
    }
}

struct Following(tokio::task::JoinHandle<()>);

impl Drop for Following {
    fn drop(&mut self) {
        self.0.abort();
    }
}

enum Ended {
    Lost,
    Stopped(Result<(), String>),
}

enum Keyed {
    Ready(Box<Settings>, Arc<dyn Model>),
    Stopped(Result<(), String>),
}

async fn model_when_set_up(
    home: &Home,
    vault: &Vault,
    meter: Option<Arc<dyn Meter>>,
    onboard: Option<impl FnOnce()>,
    stop: &mut (impl Future<Output = Result<(), String>> + Unpin),
    quit: &mut (impl Future<Output = ()> + Unpin),
) -> Result<Keyed, String> {
    let store = PcStore::new(home);
    let mut onboard = onboard;
    let mut told = false;
    loop {
        let settings = Settings::load(&home.settings())?;
        let model = match settings.counted_model(home, vault::lookup(vault), meter.clone()) {
            Ok(model) => Ok(model),
            Err(ModelError::NoAgent(kind)) => Ok(live::unbuilt(&ModelError::NoAgent(kind))),
            Err(missing @ ModelError::MissingKey { .. }) => Err(missing),
            Err(error) => return Err(error.to_string()),
        };
        let first_run = first_run::read(&store);
        match (model, first_run) {
            (Ok(model), FirstRun::Done) => return Ok(Keyed::Ready(Box::new(settings), model)),
            (Ok(model), FirstRun::Joined) if store.refilling() => {
                return Ok(Keyed::Ready(Box::new(settings), model));
            }
            (Ok(model), FirstRun::Unbegun | FirstRun::Joined) => {
                first_run::write(&store, FirstRun::Done)?;
                return Ok(Keyed::Ready(Box::new(settings), model));
            }
            (Err(missing), FirstRun::Joined) => {
                return Ok(Keyed::Ready(Box::new(settings), live::unbuilt(&missing)));
            }
            (Err(_), FirstRun::Unbegun) => {
                first_run::begin(&store)?;
                if !first_run::walking(&store) {
                    continue;
                }
            }
            _ => {}
        }
        if !told {
            told = true;
            eprintln!(
                "dotori: waiting for first run to finish in the window dotori opened (`dotori onboarding`)"
            );
            if let Some(onboard) = onboard.take() {
                onboard();
            }
        }
        tokio::select! {
            () = time::sleep(WAIT_FOR_SETUP) => {}
            stopped = &mut *stop => return Ok(Keyed::Stopped(stopped)),
            () = &mut *quit => return Ok(Keyed::Stopped(Ok(()))),
        }
    }
}

fn take_shared(
    links: &Handle,
    mut heard: mpsc::UnboundedReceiver<Heard>,
    store: PcStore,
    settings: Arc<SettingsCopies>,
    vault: Arc<Vault>,
) -> mpsc::UnboundedReceiver<Heard> {
    let (rest, passed) = mpsc::unbounded_channel();
    let (shared, mut sharing) = mpsc::unbounded_channel::<Heard>();
    let known = store.clone();
    tokio::spawn(async move {
        while let Some(heard) = sharing.recv().await {
            let joining = first_run::read(&known) != FirstRun::Done;
            settings.take_heard(&heard, joining);
        }
    });
    links.spawn(async move {
        let mut serving = false;
        while let Some(heard) = heard.recv().await {
            if settings_copies::shares(&heard) {
                let _ = shared.send(heard);
                continue;
            }
            if vault::take_heard(&vault, &heard) {
                continue;
            }
            if !serving && lease_talk(&heard) {
                serving = matches!(first_run::read(&store), FirstRun::Joined | FirstRun::Done);
                if !serving {
                    continue;
                }
            }
            if rest.send(heard).is_err() {
                return;
            }
        }
    });
    passed
}

fn lease_talk(heard: &Heard) -> bool {
    matches!(
        heard
            .message
            .get("kind")
            .and_then(serde_json::Value::as_str),
        Some("leases" | "released")
    )
}

fn link(
    peers: Option<(Arc<Hub>, mpsc::UnboundedReceiver<Heard>)>,
    records: SqliteStore,
    app: &Arc<AppChannel>,
    kept: &OnceLock<Arc<Keeper>>,
    store: &PcStore,
    links: &Handle,
) -> (Arc<dyn RecordStore>, Option<Linked>, Option<Hearing>) {
    let Some((hub, mut heard)) = peers else {
        return (Arc::new(records), None, None);
    };
    let own = hub.own().to_owned();
    let copies = Copies::start(Arc::clone(&hub), records.clone());
    let keeper = {
        let _on = links.enter();
        Keeper::start_paced(
            Arc::clone(&hub),
            own.clone(),
            &[],
            crate::peers::lease_pace(),
        )
    };
    let (caught, handled) = Caught::new();
    let caught = Arc::new(caught);
    let (rest, passed) = mpsc::unbounded_channel();
    let (of_jobs, jobs) = mpsc::unbounded_channel();
    {
        let keeper = Arc::clone(&keeper);
        let caught = Arc::clone(&caught);
        links.spawn(async move {
            while let Some(heard) = heard.recv().await {
                if handoff::of_a_job(&heard) {
                    let _ = of_jobs.send(heard);
                    continue;
                }
                caught.came();
                if !hearing::gives_up(&heard) {
                    keeper.hear(&heard);
                }
                if rest.send(heard).is_err() {
                    return;
                }
            }
        });
    }
    let _ = kept.set(Arc::clone(&keeper));
    if first_run::read(store) != FirstRun::Joined {
        keeper.want(MAIN_JOB, true);
    }
    let linked = Linked {
        hub,
        keeper: Arc::clone(&keeper),
        own,
    };
    drop(keeper);
    tokio::spawn(main_session::mirror(linked.clone(), Arc::clone(app)));
    (
        Arc::new(WhereMade {
            store: Arc::new(Announced {
                store: records,
                copies: Arc::clone(&copies),
            }),
            hub: Arc::clone(&linked.hub),
        }),
        Some(linked),
        Some(Hearing {
            heard: passed,
            jobs,
            copies,
            caught,
            handled,
        }),
    )
}

struct Hearing {
    heard: mpsc::UnboundedReceiver<Heard>,
    jobs: mpsc::UnboundedReceiver<Heard>,
    copies: Arc<Copies>,
    caught: Arc<Caught>,
    handled: tokio::sync::watch::Sender<u64>,
}

fn open_record(home: &Home) -> Result<SqliteStore, String> {
    let device = PcStore::new(home).device()?;
    Ok(SqliteStore::new(home.record(), device))
}

/// Keeps other programs of the owner's user from reading this process's memory and environment
/// on Linux, where any of them may otherwise trace it. The daemon and the MCP server hold keys.
pub(crate) fn keep_to_itself() {
    #[cfg(target_os = "linux")]
    if let Err(error) =
        rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)
    {
        eprintln!("dotori: other programs may still read this process's memory: {error}");
    }
}

fn basic(home: &Home, secrets: &[String], vault: &Arc<Vault>) -> BasicTools {
    let reach = Reach::here(Some(home.private()));
    BasicTools {
        edits: Default::default(),
        documents: document::documents(home),
        folder: home.work(),
        limit: SHELL_LIMIT,
        patience: shell_patience(),
        commands: Commands::default(),
        hidden_env: secrets.to_vec(),
        sandbox: Some(Arc::new(
            Sandbox::new(&home.private())
                .hiding_secrets(reach.clone())
                .closing(peers::port()),
        )),
        vault: Some(Arc::new(ForCommands(Arc::clone(vault)))),
        reach,
    }
}

fn runs_job(records: Arc<dyn RecordStore>) -> RunsJob {
    let confirmed: Arc<Mutex<HashMap<String, Instant>>> = Arc::default();
    Arc::new(move |key: String| {
        let records = Arc::clone(&records);
        let confirmed = Arc::clone(&confirmed);
        Box::pin(async move {
            let fresh = confirmed
                .lock()
                .expect("unpoisoned")
                .get(&key)
                .is_some_and(|at| at.elapsed() < JOB_SEEN_FOR);
            if fresh {
                return true;
            }
            let Ok(marked) = records.load_marked().await else {
                return false;
            };
            let marked: Vec<(Entry, bool)> = marked
                .into_iter()
                .map(|marked| (marked.record.entry, marked.here))
                .collect();
            let runs = open_here(&marked, Some(&key))
                .iter()
                .any(|spec| spec.pc.as_deref() == Some(key.as_str()));
            let mut confirmed = confirmed.lock().expect("unpoisoned");
            if runs {
                confirmed.insert(key, Instant::now());
            } else {
                confirmed.remove(&key);
            }
            runs
        })
    })
}

#[cfg(unix)]
fn stop_signal() -> impl Future<Output = Result<(), String>> {
    use tokio::signal::unix::SignalKind;
    use tokio::signal::unix::signal;
    let listening = signal(SignalKind::interrupt()).and_then(|interrupt| {
        signal(SignalKind::terminate()).map(|terminate| (interrupt, terminate))
    });
    async move {
        let (mut interrupt, mut terminate) = listening.map_err(|error| error.to_string())?;
        tokio::select! {
            _ = interrupt.recv() => Ok(()),
            _ = terminate.recv() => Ok(()),
        }
    }
}

#[cfg(not(unix))]
fn stop_signal() -> impl Future<Output = Result<(), String>> {
    let listening = tokio::signal::windows::ctrl_c();
    async move {
        listening.map_err(|error| error.to_string())?.recv().await;
        Ok(())
    }
}

mod asked;
mod following;
mod hearing;
mod jobs;
mod memory_screen;
mod relays;
mod sub_sessions;
mod turn;

use hearing::Caught;
use hearing::Hearers;
use turn::Turn;

#[cfg(test)]
#[path = "daemon.test.rs"]
mod tests;
