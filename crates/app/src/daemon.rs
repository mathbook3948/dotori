use std::collections::HashMap;
use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use std::time::Instant;

use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Decision;
use dotori_connectors::channel::app::Split;
use dotori_connectors::peer::copies::Announced;
use dotori_connectors::peer::copies::Copies;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_connectors::sandbox::Sandbox;
use dotori_connectors::sub_session::cli::CliRunner;
use dotori_connectors::sub_session::cli::CodingAgent;
use dotori_connectors::sub_session::cli::McpServer;
use dotori_connectors::tool::basic::BasicTools;
use dotori_connectors::tool::basic::Private;
use dotori_connectors::tool::basic::WithBasic;
use dotori_core::BoxFuture;
use dotori_core::channel::AppWindow;
use dotori_core::channel::Channel;
use dotori_core::channel::Inbox;
use dotori_core::conversation::Entry;
use dotori_core::llm::Meter;
use dotori_core::llm::Model;
use dotori_core::record::RecordStore;
use dotori_core::runtime::Agent;
use dotori_core::runtime::AgentConfig;
use dotori_core::runtime::Forgets;
use dotori_core::runtime::Ports;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;
use dotori_core::sub_session::open_here;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::Toolbox;
use dotori_mcp::Tool;
use dotori_mcp::daemon_channel::Browse;
use dotori_mcp::daemon_channel::Browser;
use dotori_mcp::relay::RelaySet;
use serde_json::json;

use crate::accounts::VaultListing;
use crate::browser_route::BROWSER_JOB;
use crate::browser_route::BrowserRoute;
use crate::browser_route::InTab;
use crate::browser_route::RunsJob;
use crate::browser_route::write_job;
use crate::channel_slots::ChannelSlots;
use crate::channel_states;
use crate::check_tools::CheckToolbox;
use crate::check_tools::DaemonCheckToolbox;
use crate::confirm;
use crate::confirm::Asking;
use crate::confirm::DecisionChannel;
use crate::confirm::Guarded;
use crate::confirm::Waits;
use crate::connector_states;
use crate::desktop::Desktops;
use crate::desktop::WithDesktop;
use crate::door;
use crate::door::Door;
use crate::extraction;
use crate::extraction::Activity;
use crate::extraction::Extraction;
use crate::extraction::Timing;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::first_run::Step;
use crate::fleet::Fleet;
use crate::fleet::Listed;
use crate::fleet::Listing;
use crate::forget::Forget;
use crate::forget::Previewed;
use crate::forms;
use crate::forms::Forms;
use crate::grants::Leave;
use crate::greeting;
use crate::greeting::Greeting;
use crate::handoff;
use crate::handoff::HandedOff;
use crate::handoff::Handoff;
use crate::history;
use crate::home::Home;
use crate::idle::NoTools;
use crate::instructions::Attach;
use crate::language;
use crate::live;
use crate::live::Followed;
use crate::live::LiveModel;
use crate::lock::Exclusive;
use crate::logins;
use crate::main_session;
use crate::main_session::AgentApp;
use crate::main_session::Fenced;
use crate::main_session::FencedTools;
use crate::main_session::Linked;
use crate::main_session::MAIN_JOB;
use crate::main_session::Route;
use crate::main_session::gained;
use crate::main_session::lost;
use crate::main_tools::MainModel;
use crate::main_tools::MainTools;
use crate::memory_search;
use crate::pc_store::PcStore;
use crate::pc_store::Relayer;
use crate::peers;
use crate::recall;
use crate::recall::Recall;
use crate::relay_retries;
use crate::relay_retries::Retries;
use crate::replication::Replication;
use crate::room_cards;
use crate::room_cards::RoomCards;
use crate::room_names;
use crate::room_reading::RoomReading;
use crate::routines;
use crate::routines::RoutineChannel;
use crate::routines::Routines;
use crate::routines::RunRecord;
use crate::screen_relay::ScreenRelay;
use crate::settings::ModelError;
use crate::settings::RunnerKind;
use crate::settings::Settings;
use crate::settings_copies::SettingsCopies;
use crate::site_skills;
use crate::site_skills::SiteSkills;
use crate::skill_tools;
use crate::skill_tools::Drafted;
use crate::skill_tools::Shelf;
use crate::skills;
use crate::skills::Skills;
use crate::tools;
use crate::usage;
use crate::usage::Usage;
use crate::vault;
use crate::vault::Vault;
use crate::window::identity;
use dotori_mcp::fetch::WebFetch;
use dotori_mcp::routine::Web;

const QUEUE: NonZeroUsize = NonZeroUsize::new(256).expect("non-zero");
const SEEN: NonZeroUsize = NonZeroUsize::new(4096).expect("non-zero");
const TOOL_TIMEOUT: Duration = Duration::from_secs(120);
const SHELL_LIMIT: Duration = Duration::from_secs(110);
const SUB_SESSION_LIMIT: Duration = Duration::from_secs(60 * 60);
const GATHER_FOR: Duration = Duration::from_millis(1500);
const SETTLE: Duration = Duration::from_secs(1);
const RELEASE_SENT: Duration = Duration::from_millis(300);
const WINDOWS_TOLD: Duration = Duration::from_secs(1);
const FLUSH_EVERY: Duration = Duration::from_secs(2);
const WAIT_FOR_SETUP: Duration = Duration::from_secs(2);
const FOLLOW_EVERY: Duration = Duration::from_millis(500);
const ADDRESS_EVERY: u32 = 6;
const JOB_SEEN_FOR: Duration = Duration::from_secs(30);
const REBIND_TRIES: u32 = 20;
const REBIND_WAIT: Duration = Duration::from_millis(50);

/// Runs the agent without a tray, for the end-to-end test, until Ctrl-C or a terminate signal.
#[cfg(debug_assertions)]
pub(crate) async fn run(home: Home) -> Result<(), String> {
    let lock = Exclusive::take(&home.lock())?;
    serve(home, lock, None::<fn()>, || {}, std::future::pending()).await
}

/// Runs the agent, holding `lock` for the home, until Ctrl-C, a terminate signal, `quit`
/// completes or a window asks it to quit, with the app channel open for windows. It calls `ready` once windows can connect.
/// Until first run is done it waits, and calls `onboard` once so a window can walk the owner
/// through it. An install with a model key from before first run was kept counts as done. It links
/// with the other PCs before it waits. A PC that joined another serves at once, without a model
/// until it takes the model and its key from there.
pub(crate) async fn serve(
    home: Home,
    lock: Exclusive,
    onboard: Option<impl FnOnce()>,
    ready: impl FnOnce(),
    quit: impl Future<Output = ()>,
) -> Result<(), String> {
    let stop = stop_signal();
    keep_to_itself();
    dotori_connectors::attachment::attachments_in(
        home.work().join(dotori_mcp::downloads::ATTACHMENTS_FOLDER),
    );
    dotori_native::return_freed_memory_at_once();
    let _lock = lock;
    let store = PcStore::new(&home);
    let seen = crate::settings::changes(&home.settings());
    live::take_settings(&home);
    let vault = Arc::new(Vault::new(&home));
    let settings_copies = Arc::new(SettingsCopies::new(home.settings()));
    let settings = Settings::load(&home.settings())?;
    let usage = Usage::of(&home)
        .inspect_err(|error| {
            eprintln!("dotori: the tokens the models use are not counted: {error}")
        })
        .ok();
    let meter = usage.clone().map(|usage| usage as Arc<dyn Meter>);
    let here = peers::name(&settings);
    let peers = peers::start(&home, &settings).await.map(|(hub, heard)| {
        let rest = take_shared(
            heard,
            store.clone(),
            Arc::clone(&settings_copies),
            Arc::clone(&vault),
        );
        (hub, rest)
    });
    let _following = Following(tokio::spawn(follow_settings(
        home.clone(),
        seen,
        peers.as_ref().map(|(hub, _)| Arc::clone(hub)),
    )));
    let mut stop = std::pin::pin!(stop);
    let mut quit = std::pin::pin!(quit);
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
    let basic = basic(&home, &secrets);
    let routed: Arc<OnceLock<Arc<BrowserRoute>>> = Arc::default();
    let browse: Browser = {
        let routed = Arc::clone(&routed);
        Arc::new(move |browse: Browse| {
            let routed = Arc::clone(&routed);
            Box::pin(async move {
                match routed.get() {
                    Some(route) => route.for_sub_session(browse).await,
                    None => Err(String::from("dotori is still starting; try again")),
                }
            })
        })
    };
    let (memory, channel) =
        memory_search::start(&home, &vault, &settings, peers.is_some(), browse).await?;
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
    let handoff = Arc::new(Handoff::default());
    let fleet = Arc::new(Fleet::default());
    let desktops = Desktops::new(Desktops::helper(), home.work(), home.settings());
    let build_sub_sessions = {
        let home = home.clone();
        let shared = shared.clone();
        let fleet = Arc::clone(&fleet);
        move |settings: &Settings| -> Arc<dyn SubSessionRunner> {
            let providers = settings
                .sub_sessions
                .clone()
                .unwrap_or_default()
                .effective();
            fleet.set_own(providers.iter().map(Listed::of).collect());
            chosen_sub_sessions(&home, settings, shared.clone())
        }
    };
    let sub_sessions = Arc::new(HandedOff::new(
        Arc::clone(&handoff),
        build_sub_sessions(&settings),
        Arc::clone(&fleet),
    ));
    let records = open_record(&home)?;
    let runs: Arc<dyn RunRecord> = Arc::new(records.clone());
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
    let model: Arc<dyn Model> = Arc::new(MainModel {
        model: Arc::clone(&live_model) as Arc<dyn Model>,
        turn: Arc::clone(&turn),
        instructions: Arc::new(Attach::new(home.settings())),
        skills: Arc::clone(&skills),
        recall: Arc::new(Recall::new(
            recall::nearest(Arc::clone(&memory)),
            recall::ready(Arc::clone(&memory)),
        )),
        routines: Arc::clone(&routines),
        activity: Arc::clone(&activity),
        fleet: Arc::clone(&fleet),
        heed: desktops.heed(),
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
    let _ = routed.set(Arc::clone(&browser));
    let token = door::token()?;
    let (app, address) = AppChannel::bind(token.clone()).map_err(|error| error.to_string())?;
    if let Some(windows) = peers.as_ref().and_then(|(hub, _)| hub.windows()) {
        app.serve_windows(windows);
    }
    let app = Arc::new(app);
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
    let mut connected = RelaySet::default();
    let failed = connected.connect(wanted).await;
    connector_states::write(&store, Relayer::Daemon, &connected.states());
    let _states_follower =
        connector_states::follow(store.clone(), Relayer::Daemon, connected.watch());
    for problem in wrong.iter().chain(&failed) {
        eprintln!("dotori: an MCP server is left out: {problem}");
    }
    let relayed = connected.tools();
    let asked = live::asked(&relay_settings);
    let forget_copies: Arc<OnceLock<Arc<Copies>>> = Arc::default();
    let forget_agent: Arc<Mutex<Option<Forgets>>> = Arc::default();
    let forget: Arc<dyn Tool> = Arc::new(Forget {
        store: records.clone(),
        memory: Arc::clone(&memory),
        copies: Arc::clone(&forget_copies),
        agent: Arc::clone(&forget_agent),
    });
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
    let asking = Arc::new(Asking::new(
        asked,
        Arc::new(WithBasic {
            basic,
            rest: Arc::clone(&guarded) as Arc<dyn Toolbox>,
        }),
        Arc::clone(&app),
        Arc::clone(&rooms),
    ));
    let checks: Arc<dyn CheckToolbox> = Arc::new(DaemonCheckToolbox {
        asking: Arc::clone(&asking),
        desktops: Arc::clone(&desktops),
        browser: Arc::clone(&browser),
    });
    {
        let mut asked = app.splits();
        let memory = Arc::clone(&memory);
        tokio::spawn(async move {
            while let Some(asked) = asked.recv().await {
                let memory = Arc::clone(&memory);
                let split = tokio::task::spawn_blocking(move || match asked {
                    Split::Fact(id) => memory.split_fact(&id),
                    Split::Alias(id) => memory.split_alias(&id),
                    Split::Group { entity, group } => memory.leave_group(&entity, &group),
                    Split::GroupName(id) => memory.split_group_name(&id),
                })
                .await;
                if let Err(error) = split
                    .map_err(|error| error.to_string())
                    .and_then(|split| split)
                {
                    eprintln!(
                        "dotori: the memory screen could not take back what tidying did: {error}"
                    );
                }
            }
        });
    }
    {
        let mut asked = app.forgets();
        let guarded = Arc::clone(&guarded);
        let memory = Arc::clone(&memory);
        tokio::spawn(async move {
            while let Some(id) = asked.recv().await {
                let wanted = id.clone();
                let lookup = Arc::clone(&memory);
                let found = tokio::task::spawn_blocking(move || {
                    lookup.facts(std::slice::from_ref(&wanted))
                })
                .await;
                let there = match found
                    .map_err(|error| error.to_string())
                    .and_then(|read| read)
                {
                    Ok(facts) => !facts.is_empty(),
                    Err(error) => {
                        eprintln!("dotori: the memory screen cannot read {id}: {error}");
                        continue;
                    }
                };
                if !there {
                    eprintln!("dotori: the memory screen asked to erase a fact that is not there");
                    continue;
                }
                let input = json!({ "facts": [id] }).to_string();
                let call = ToolCall {
                    id: ToolCallId::new(format!("memory-screen-{id}")),
                    name: String::from(crate::forget::FORGET),
                    input,
                };
                if let Err(error) = Arc::clone(&guarded).run(call).await {
                    eprintln!(
                        "dotori: a fact the memory screen offered was not erased: {}",
                        error.detail
                    );
                }
            }
        });
    }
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
    {
        let connected = Arc::clone(&connected);
        tokio::spawn(async move {
            loop {
                time::sleep(crate::tools::FRESH_LOOK).await;
                connected.lock().await.keep_fresh().await;
            }
        });
    }
    {
        let connected = Arc::clone(&connected);
        let guarded = Arc::clone(&guarded);
        let own = Arc::clone(&own);
        let store = store.clone();
        tokio::spawn(async move {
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
        });
    }
    let reload: Arc<dyn Fn(Settings) + Send + Sync> = {
        let vault = Arc::clone(&vault);
        let guarded = Arc::clone(&guarded);
        let asking = Arc::clone(&asking);
        let own = Arc::clone(&own);
        let connected = Arc::clone(&connected);
        let store = store.clone();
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
                let (wanted, wrong) =
                    settings.relays(vault::lookup(&vault), true, &hidden, &logins);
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
    };
    {
        let asking = Arc::clone(&asking);
        tokio::spawn(room_cards::follow(
            Arc::clone(&rooms),
            app.published(),
            move |id| asking.status(id),
        ));
    }
    let main_keeper: Arc<OnceLock<Arc<Keeper>>> = Arc::default();
    let _live = Following(tokio::spawn(live::follow(Followed {
        home: home.clone(),
        vault: Arc::clone(&vault),
        main: live_model,
        sub_sessions: Arc::clone(&sub_sessions),
        build_sub_sessions: Box::new(build_sub_sessions),
        slots: Arc::clone(&slots),
        relayed_at,
        reload: Some(reload),
        memory: Some(Arc::clone(&memory)),
        keeper: Arc::clone(&main_keeper),
        meter,
    })));
    let (outcomes, outcomes_heard) = mpsc::unbounded_channel();
    let decision = Arc::new(DecisionChannel::new(outcomes_heard));
    let forms = Arc::new(Forms::new(
        Arc::clone(&app),
        Arc::clone(&vault),
        home.settings(),
    ));
    let toolbox: Arc<dyn Toolbox> = Arc::new(MainTools {
        turn,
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
        checks: Arc::clone(&checks),
        leave: Some(Arc::new(Leave {
            vault: Arc::clone(&vault),
            forms: Arc::clone(&forms),
            asking: Arc::clone(&asking),
            checks: Arc::clone(&checks),
            outcomes: outcomes.clone(),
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
    match records.load().await {
        Ok(earlier) => app.show_earlier(&history::lines(&earlier)),
        Err(error) => eprintln!("dotori: the earlier conversation cannot be shown: {error}"),
    }
    tokio::spawn(room_names::follow(
        Arc::clone(&app),
        slots.all(),
        room_names::Timing::DEFAULT,
    ));
    let door = Door {
        port: address.port(),
        token,
    };
    let (records, linked, heard) = link(peers, records, &app, &main_keeper, &store);
    let screen = ScreenRelay::new(store.clone());
    if let Some(linked) = &linked {
        screen.link(linked.clone());
    }
    let screen_listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| error.to_string())?;
    let screen_door = Door {
        port: screen_listener
            .local_addr()
            .map_err(|error| error.to_string())?
            .port(),
        token: door::token()?,
    };
    tokio::spawn(Arc::clone(&screen).serve(screen_listener, screen_door.token.clone()));
    {
        let mut typed = app.fills();
        let forms = Arc::clone(&forms);
        let linked = linked.clone();
        tokio::spawn(async move {
            while let Some(filled) = typed.recv().await {
                forms::filled(&forms, linked.as_ref(), filled);
            }
        });
    }
    {
        let linked = linked.clone();
        let memory = Arc::clone(&memory);
        tokio::spawn(extraction::follow(
            extraction,
            activity,
            move || linked.as_ref().is_none_or(Linked::runs_main) && memory.leads(),
            Timing::DEFAULT,
        ));
    }
    {
        let linked = linked.clone();
        tokio::spawn(site_skills::follow(
            SiteSkills::new(
                store.clone(),
                Arc::clone(&skills),
                Arc::clone(&vault),
                site_model,
            ),
            move || {
                linked
                    .as_ref()
                    .is_none_or(|linked| linked.keeper.holds(BROWSER_JOB))
            },
            site_skills::Timing::DEFAULT,
        ));
    }
    if let Some(linked) = &linked {
        if let Err(error) = Handoff::close_open(records.as_ref(), &linked.own).await {
            eprintln!("dotori: the jobs this PC ran before it stopped stay open: {error}");
        }
        browser.link(linked.clone(), runs_job(Arc::clone(&records)));
        handoff.link(linked.clone(), Arc::clone(&records));
        fleet.link(linked.clone());
        desktops.link(linked.clone());
    }
    write_job(&store, BROWSER_JOB, linked.is_none());
    write_job(&store, "linked", linked.is_some());
    if let Some(linked) = linked.clone() {
        tokio::spawn(logins::share(linked.clone(), store.clone()));
        let jobs = store.clone();
        tokio::spawn(async move {
            let Some(mut holder) = linked.keeper.watch(BROWSER_JOB) else {
                return;
            };
            loop {
                let holds = holder.borrow_and_update().as_deref() == Some(linked.own.as_str());
                write_job(&jobs, BROWSER_JOB, holds);
                if holder.changed().await.is_err() {
                    return;
                }
            }
        });
    }
    let replication = linked
        .clone()
        .map(|linked| Replication::start(linked, Arc::clone(&memory), home.graph()));
    let route = Route::new(linked.clone(), here);
    route.heeded_by(desktops.heed());
    {
        let mut asked = app.retries();
        let route = Arc::clone(&route);
        tokio::spawn(async move {
            while asked.recv().await.is_some() {
                route.retry().await;
            }
        });
    }
    let (decide_tx, mut decisions) = mpsc::unbounded_channel::<(Decision, bool)>();
    {
        let mut clicked = app.decisions();
        let decide_tx = decide_tx.clone();
        tokio::spawn(async move {
            while let Some(decision) = clicked.recv().await {
                if decide_tx.send((decision, false)).is_err() {
                    return;
                }
            }
        });
    }
    {
        let asking = Arc::clone(&asking);
        let linked = linked.clone();
        tokio::spawn(async move {
            while let Some((decision, passed_on)) = decisions.recv().await {
                let asking = Arc::clone(&asking);
                let outcomes = outcomes.clone();
                let linked = linked.clone();
                tokio::spawn(async move {
                    confirm::decided(&asking, &outcomes, linked.as_ref(), decision, passed_on)
                        .await;
                });
            }
        });
    }
    if let Some((_, copies)) = &heard {
        let _ = forget_copies.set(Arc::clone(copies));
        let copies = Arc::clone(copies);
        tokio::spawn(async move {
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
        });
    }
    if let (Some(linked), Some((mut heard, copies))) = (linked.clone(), heard) {
        let app = Arc::clone(&app);
        let route = Arc::clone(&route);
        tokio::spawn(routines::share(
            Arc::clone(&routines),
            Arc::clone(&linked.hub),
        ));
        tokio::spawn(skills::share(Arc::clone(&skills), Arc::clone(&linked.hub)));
        if let Some(usage) = &usage {
            tokio::spawn(usage::share(Arc::clone(usage), Arc::clone(&linked.hub)));
        }
        let (words_tx, mut words) = mpsc::unbounded_channel::<Heard>();
        {
            let linked = linked.clone();
            let route = Arc::clone(&route);
            let app = Arc::clone(&app);
            tokio::spawn(async move {
                while let Some(heard) = words.recv().await {
                    main_session::hear(&linked, &app, &route, &heard).await;
                }
            });
        }
        {
            let route = Arc::clone(&route);
            tokio::spawn(async move {
                let mut every = time::interval(FLUSH_EVERY);
                loop {
                    every.tick().await;
                    route.flush();
                }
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
        let vault = Arc::clone(&vault);
        let routines = Arc::clone(&routines);
        let skills = Arc::clone(&skills);
        let usage = usage.clone();
        let handoff = Arc::clone(&handoff);
        let fleet = Arc::clone(&fleet);
        let desktops = Arc::clone(&desktops);
        let sub_sessions = Arc::clone(&sub_sessions);
        let store = store.clone();
        let forms = Arc::clone(&forms);
        let screen = Arc::clone(&screen);
        tokio::spawn(async move {
            while let Some(heard) = heard.recv().await {
                linked.keeper.hear(&heard);
                main_session::hear_link(&linked, &app, &heard);
                if fleet.hear(&heard) || desktops.hear(&heard) || sub_sessions.hear(&heard) {
                    continue;
                }
                if let Some(decision) = confirm::heard(&heard) {
                    let _ = decide_tx.send((decision, true));
                    continue;
                }
                if let Some(filled) = forms::heard(&heard) {
                    if linked.runs_main() {
                        forms.fill(filled);
                    }
                    continue;
                }
                if let Some((spec, outcome)) = handoff::heard(&heard.message) {
                    let handoff = Arc::clone(&handoff);
                    tokio::spawn(async move { handoff.show(spec, outcome).await });
                    continue;
                }
                settings_copies.hear(&linked, &heard);
                vault::hear(&vault, &linked, &heard);
                if replication
                    .as_ref()
                    .is_some_and(|replication| replication.hear(&heard))
                {
                    continue;
                }
                if browser.hear(&heard) || screen.hear(&heard) {
                    continue;
                }
                if logins::hear(&linked, &store, &heard) {
                    continue;
                }
                if routines::hear(&routines, &linked.hub, &heard) {
                    continue;
                }
                if skills::hear(&skills, &linked.hub, &heard) {
                    continue;
                }
                if usage
                    .as_ref()
                    .is_some_and(|usage| usage::hear(usage, &linked.hub, &heard))
                {
                    continue;
                }
                if copies.hear(&heard).await {
                    continue;
                }
                let _ = words_tx.send(heard);
            }
        });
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
        && let Some(mut holder) = linked.keeper.watch(MAIN_JOB)
    {
        let route = Arc::clone(&route);
        let app = Arc::clone(&app);
        tokio::spawn(async move {
            loop {
                let answering = holder.borrow_and_update().as_deref() == Some(linked.own.as_str());
                app.answering(answering);
                main_session::ask_backlog(&linked, &app);
                if holder.changed().await.is_err() {
                    return;
                }
                route.flush();
                app.answerer_changed();
            }
        });
    }
    if let Some(linked) = linked.clone() {
        let app = Arc::clone(&app);
        let mut holder = linked.keeper.watch(BROWSER_JOB);
        tokio::spawn(async move {
            while let Some(holder) = holder.as_mut() {
                if holder.changed().await.is_err() {
                    return;
                }
                let now = holder.borrow_and_update().clone();
                let key = now.unwrap_or_else(|| linked.own.clone());
                app.browser_at(linked.hub.name_of(&key), key == linked.own);
            }
        });
    }
    let config = AgentConfig {
        queue_capacity: QUEUE,
        seen_capacity: SEEN,
        tool_timeout: TOOL_TIMEOUT,
        gather_for: GATHER_FOR,
    };
    store.open_door(door::SCREEN, &screen_door)?;
    store.open_door(door::DAEMON, &door)?;
    eprintln!("dotori: running; open the chat window from the tray");
    ready();
    let stopped = loop {
        tokio::select! {
            () = gained(linked.as_ref()) => {}
            stopped = &mut stop => {
                close_windows(&app).await;
                break stopped;
            }
            () = &mut quit => {
                close_windows(&app).await;
                break Ok(());
            }
        }
        if let Some(linked) = &linked {
            time::sleep(SETTLE).await;
            if !linked.keeper.holds(MAIN_JOB) {
                continue;
            }
        }
        let mut channels: Vec<(Arc<dyn Channel>, bool)> = slots
            .all()
            .into_iter()
            .map(|chat| (chat as Arc<dyn Channel>, true))
            .collect();
        channels.push((
            Arc::new(RoutineChannel::new(
                Arc::clone(&routines),
                Arc::clone(&web),
                Arc::clone(&vault),
                Arc::clone(&checks),
                slots.all(),
                Arc::clone(&app) as Arc<dyn AppWindow>,
                Arc::clone(&runs),
            )) as Arc<dyn Channel>,
            false,
        ));
        channels.push((Arc::clone(&decision) as Arc<dyn Channel>, false));
        let joined = linked
            .as_ref()
            .is_some_and(|linked| !linked.hub.approved().is_empty());
        if greeting::is_new(records.as_ref(), joined).await {
            let language = language::current().english_name();
            channels.push((
                Arc::new(Greeting::new(&identity::name(), language)) as Arc<dyn Channel>,
                false,
            ));
        }
        let channels = channels
            .into_iter()
            .map(|(channel, owner_talks)| {
                Arc::new(Fenced {
                    channel,
                    linked: linked.clone(),
                    heed: owner_talks.then(|| desktops.heed()),
                }) as Arc<dyn Channel>
            })
            .collect();
        let ports = Ports {
            app: Arc::new(AgentApp {
                app: Arc::clone(&app),
                route: Arc::clone(&route),
                rooms: Arc::clone(&rooms),
                linked: linked.clone(),
            }),
            channels,
            model: Arc::clone(&model),
            toolbox: Arc::new(FencedTools {
                tools: Arc::new(Listing {
                    fleet: Arc::clone(&fleet),
                    rest: Arc::new(WithDesktop {
                        desktops: Arc::clone(&desktops),
                        asking: Arc::clone(&asking),
                        rest: Arc::clone(&toolbox),
                    }),
                }),
                linked: linked.clone(),
            }),
            sub_sessions: Arc::clone(&sub_sessions) as Arc<dyn SubSessionRunner>,
            records: Arc::clone(&records),
        };
        asking.lapse_waiting();
        desktops.forget_allowed();
        let own = linked.as_ref().map(|linked| linked.own.clone());
        let agent = Agent::spawn_continuing(config.clone(), ports, handoff.running(), own)
            .await
            .map_err(|error| error.to_string())?;
        handoff.serve(Some(agent.returns()));
        route.retries_to(agent.retries());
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
        match &ended {
            Ended::Stopped(_) => {
                close_windows(&app).await;
                handoff.quit();
                agent.shutdown().await;
                handoff.stop_all();
            }
            Ended::Lost => agent.hand_off().await,
        }
        asking.lapse_waiting();
        desktops.forget_allowed();
        match ended {
            Ended::Stopped(stopped) => break stopped,
            Ended::Lost => eprintln!("dotori: another PC runs the assistant now"),
        }
    };
    if let Err(error) = store.close_door(door::DAEMON, &door) {
        eprintln!("dotori: windows may still try to reach this dotori: {error}");
    }
    if let Err(error) = store.close_door(door::SCREEN, &screen_door) {
        eprintln!("dotori: windows may still try to reach the browser's screen: {error}");
    }
    if let Some(linked) = &linked {
        linked.keeper.release_all();
        time::sleep(RELEASE_SENT).await;
    }
    stopped
}

async fn close_windows(app: &AppChannel) {
    if time::timeout(WINDOWS_TOLD, app.quit()).await.is_err() {
        eprintln!("dotori: a window did not take the word that dotori quits");
    }
}

async fn follow_settings(home: Home, mut seen: Option<i64>, hub: Option<Arc<Hub>>) {
    let mut ticks = 0_u32;
    loop {
        time::sleep(FOLLOW_EVERY).await;
        ticks = ticks.wrapping_add(1);
        let looking = home.clone();
        let for_hub = hub.is_some();
        let Ok(looked) =
            tokio::task::spawn_blocking(move || look_at_settings(&looking, seen, ticks, for_hub))
                .await
        else {
            continue;
        };
        let changed = looked.changes != seen;
        seen = looked.changes;
        if let (Some(hub), Some(settings)) = (&hub, looked.settings) {
            if changed {
                listen_when_asked(hub, settings).await;
            } else if let Ok(settings) = settings {
                hub.set_address(peers::advertised(&settings));
            }
        }
    }
}

struct Looked {
    changes: Option<i64>,
    settings: Option<Result<Settings, String>>,
}

fn look_at_settings(home: &Home, seen: Option<i64>, ticks: u32, for_hub: bool) -> Looked {
    let changes = crate::settings::changes(&home.settings());
    let changed = changes != seen;
    if changed {
        live::take_settings(home);
    }
    let wanted = for_hub && (changed || ticks.is_multiple_of(ADDRESS_EVERY));
    Looked {
        changes,
        settings: wanted.then(|| Settings::load(&home.settings())),
    }
}

async fn listen_when_asked(hub: &Arc<Hub>, settings: Result<Settings, String>) {
    let listened = match settings {
        Ok(settings) => {
            hub.set_address(peers::advertised(&settings));
            listen_at(hub, peers::listen(&settings)).await
        }
        Err(error) => Err(error),
    };
    if let Err(error) = listened {
        eprintln!("dotori: the other PCs cannot reach this one: {error}");
    }
}

async fn listen_at(hub: &Arc<Hub>, wanted: Option<SocketAddr>) -> Result<(), String> {
    let Some(wanted) = wanted else {
        hub.stop_listening();
        return Ok(());
    };
    if hub.listening().is_some() {
        return Ok(());
    }
    let mut tries = REBIND_TRIES;
    loop {
        match hub.listen_at(wanted).await {
            Ok(_) => return Ok(()),
            Err(_) if tries > 0 => {
                tries -= 1;
                time::sleep(REBIND_WAIT).await;
            }
            Err(error) => return Err(error),
        }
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
        let model = match settings.counted_model(vault::lookup(vault), meter.clone()) {
            Ok(model) => Ok(model),
            Err(missing @ ModelError::MissingKey { .. }) => Err(missing),
            Err(error) => return Err(error.to_string()),
        };
        let first_run = first_run::read(&store);
        match (model, first_run) {
            (Ok(model), FirstRun::Done) => return Ok(Keyed::Ready(Box::new(settings), model)),
            (Ok(model), FirstRun::Unbegun | FirstRun::Joined) => {
                first_run::write(&store, FirstRun::Done)?;
                return Ok(Keyed::Ready(Box::new(settings), model));
            }
            (Err(missing), FirstRun::Joined) => {
                return Ok(Keyed::Ready(
                    Box::new(settings),
                    live::unbuilt(missing.to_string()),
                ));
            }
            (Err(_), FirstRun::Unbegun) => {
                first_run::write(&store, FirstRun::At(Step::Welcome))?;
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
    mut heard: mpsc::UnboundedReceiver<Heard>,
    store: PcStore,
    settings: Arc<SettingsCopies>,
    vault: Arc<Vault>,
) -> mpsc::UnboundedReceiver<Heard> {
    let (rest, passed) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            let first_run = first_run::read(&store);
            let joining = first_run != FirstRun::Done;
            if settings.take_heard(&heard, joining) || vault::take_heard(&vault, &heard) {
                continue;
            }
            let serving = matches!(first_run, FirstRun::Joined | FirstRun::Done);
            if !serving && lease_talk(&heard) {
                continue;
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
) -> (Arc<dyn RecordStore>, Option<Linked>, Option<Hearing>) {
    let Some((hub, heard)) = peers else {
        return (Arc::new(records), None, None);
    };
    let own = hub.own().to_owned();
    let copies = Copies::start(Arc::clone(&hub), records.clone());
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), &[BROWSER_JOB]);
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
        Arc::new(Announced {
            store: records,
            copies: Arc::clone(&copies),
        }),
        Some(linked),
        Some((heard, copies)),
    )
}

type Hearing = (mpsc::UnboundedReceiver<Heard>, Arc<Copies>);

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

fn basic(home: &Home, secrets: &[String]) -> BasicTools {
    let private = Private {
        folder: home.root.clone(),
        open: home.work(),
    };
    BasicTools {
        folder: home.work(),
        limit: SHELL_LIMIT,
        hidden_env: secrets.to_vec(),
        sandbox: Some(Arc::new(Sandbox::new(&private))),
        private: Some(private),
    }
}

#[derive(Debug)]
struct Provider {
    id: String,
    kind: RunnerKind,
    command: Option<PathBuf>,
    model: Option<String>,
    account: Option<PathBuf>,
}

struct Providers {
    home: Home,
    shared: Option<Arc<tools::SharedTools>>,
    hidden_env: Vec<String>,
    entries: Vec<Provider>,
}

impl Providers {
    fn chosen(&self, asked: Option<&str>) -> Result<&Provider, String> {
        Self::entry_for(&self.entries, asked)
    }

    fn entry_for<'a>(entries: &'a [Provider], asked: Option<&str>) -> Result<&'a Provider, String> {
        match asked {
            Some(asked) => entries
                .iter()
                .find(|provider| provider.id == asked)
                .ok_or_else(|| {
                    format!(
                        "this PC has no sub-session provider with the id `{asked}`; call list_providers for the ones there are"
                    )
                }),
            None => entries.first().ok_or_else(|| {
                String::from(
                    "no sub-session provider is registered; add one in the settings window before handing out a job",
                )
            }),
        }
    }

    async fn work(&self, spec: SubSessionSpec) -> SubSessionOutcome {
        let provider = match self.chosen(spec.provider.as_deref()) {
            Ok(provider) => provider,
            Err(error) => return SubSessionOutcome::Failed(error),
        };
        let agent = match provider.kind {
            RunnerKind::ClaudeCode => CodingAgent::ClaudeCode,
            RunnerKind::Codex => CodingAgent::Codex,
            RunnerKind::OpenCode => CodingAgent::OpenCode,
            RunnerKind::Pi => CodingAgent::Pi,
        };
        CliRunner {
            agent,
            program: provider
                .command
                .clone()
                .or_else(|| agent.find())
                .unwrap_or_else(|| PathBuf::from(agent.program())),
            model: provider.model.clone(),
            account: provider.account.clone(),
            folder: self.home.work(),
            mcp: self
                .shared
                .clone()
                .map(|shared| shared as Arc<dyn McpServer>),
            limit: SUB_SESSION_LIMIT,
            hidden_env: self.hidden_env.clone(),
        }
        .run(spec)
        .await
    }
}

impl SubSessionRunner for Providers {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionOutcome> {
        Box::pin(self.work(spec))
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

fn chosen_sub_sessions(
    home: &Home,
    settings: &Settings,
    shared: Option<Arc<tools::SharedTools>>,
) -> Arc<dyn SubSessionRunner> {
    let sessions = settings.sub_sessions.clone().unwrap_or_default();
    let entries = sessions
        .effective()
        .into_iter()
        .map(|provider| Provider {
            id: provider.id,
            kind: provider.kind,
            command: provider.command,
            model: provider.model,
            account: provider.account.map(|account| home.account(&account)),
        })
        .collect();
    Arc::new(Providers {
        home: home.clone(),
        shared,
        hidden_env: settings.guarded_secrets(),
        entries,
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

#[cfg(test)]
#[path = "daemon.test.rs"]
mod tests;
