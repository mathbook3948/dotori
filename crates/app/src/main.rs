#![forbid(unsafe_code)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_methods,
        reason = "tests start programs as they are, with no window to keep closed"
    )
)]
#![cfg_attr(not(test), windows_subsystem = "windows")]
#![cfg_attr(
    not(feature = "window"),
    allow(
        dead_code,
        unused_imports,
        reason = "what only the windows ask for stays, though a server build has none"
    )
)]

#[cfg(not(any(feature = "window", target_os = "linux")))]
compile_error!("only a Linux server runs dotori without its windows");

mod about;
mod accounts;
mod answer_place;
mod answers;
mod asked;
#[cfg(feature = "window")]
mod autostart;
#[cfg(feature = "window")]
mod backup;
mod browser_route;
mod browsers;
mod channel_slots;
mod channel_states;
mod character;
mod check_in;
mod check_tools;
mod confirm;
mod connector_add;
mod connector_sign_in;
mod connector_states;
mod daemon;
mod delegated;
mod desktop;
mod desktop_apps;
mod desktop_spot;
#[cfg(feature = "window")]
mod dictation;
mod document;
mod door;
mod episode;
mod erased;
mod extraction;
mod fact_style;
mod file_relay;
mod first_run;
mod fleet;
mod forget;
mod forms;
mod grants;
mod greeting;
mod handoff;
mod heard_before;
mod history;
mod home;
mod identity;
mod idle;
mod instructions;
mod job_list;
mod joining;
mod judge;
mod keychain;
mod language;
mod launch;
mod link;
mod live;
mod lock;
mod main_session;
mod main_tools;
mod memory_book;
mod memory_cli;
mod memory_search;
mod notices;
mod on_demand;
mod os_files;
mod outbound;
mod own_work;
mod owner_visit;
mod owner_words;
mod page;
mod past;
mod pc_connectors;
mod pc_files;
mod pc_store;
mod pc_tools;
mod peers;
mod permits;
mod places;
mod provider_status;
mod qr;
mod query;
mod recall;
mod refill;
mod relay_retries;
mod releases;
mod replace;
mod replication;
mod room_cards;
mod room_names;
mod room_reading;
mod routines;
mod sandbox;
mod saves;
mod screen_link;
mod screen_relay;
mod script_connectors;
mod search_eval;
mod secrets;
#[cfg(target_os = "linux")]
mod server;
mod settings;
mod settings_copies;
#[cfg(any(target_os = "windows", test))]
#[cfg(feature = "window")]
mod shell_name;
mod silent_ends;
mod site_browsers;
mod site_icons;
mod site_skills;
mod skill_import;
mod skill_secrets;
mod skill_tools;
mod skills;
mod split_model;
mod tidy;
mod tool_place;
mod tools;
mod topics;
#[cfg(feature = "window")]
mod tray;
mod update;
mod usage;
mod vault;
mod when;
#[cfg(feature = "window")]
mod window;
mod worded;
mod words;

use std::env;
use std::process::ExitCode;

use tokio::runtime::Runtime;

use crate::home::Home;

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "window")]
const ICON_LARGEST: u32 = 1024;
#[cfg(feature = "window")]
const USAGE: &str = "usage: dotori [--version | --tray | window | settings | onboarding | search-eval <file> | protect install | icon <side> <file> | page-icon <side> <file>]\n\
       dotori memory [list [n] | show <id> | search <words> | status]\n\
       dotori join [<address>] | serve | update (on a Linux server)";
#[cfg(not(feature = "window"))]
const USAGE: &str = "usage: dotori [--version | join [<address>] | serve | update | search-eval <file> | protect install]\n\
       dotori memory [list [n] | show <id> | search <words> | status]";

fn main() -> ExitCode {
    dotori_native::hear_signals();
    if let Some(answer) = dotori_connectors::askpass::answer() {
        return match answer {
            Ok(answer) => {
                println!("{answer}");
                ExitCode::SUCCESS
            }
            Err(error) => fail(&error),
        };
    }
    dotori_link::window::build();
    #[cfg(target_os = "windows")]
    if let Err(error) = dotori_native::set_shell_app_id(shell_name::APP_ID) {
        eprintln!("dotori: the taskbar groups the windows apart from the Start menu: {error}");
    }
    let command = env::args().nth(1);
    if !matches!(
        command.as_deref(),
        None | Some(
            launch::IN_TRAY
                | "mcp"
                | "window"
                | "settings"
                | "onboarding"
                | desktop::COMMAND
                | document::COMMAND
                | update::COMMAND
        )
    ) {
        dotori_native::print_to_terminal();
    }
    if matches!(command.as_deref(), Some("--version" | "-V")) {
        println!("dotori {}", about::VERSION);
        return ExitCode::SUCCESS;
    }
    if command.as_deref() == Some(update::PACKAGE_COMMAND) {
        return match update::install_package(&env::args().skip(2).collect::<Vec<_>>()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error),
        };
    }
    if matches!(
        command.as_deref(),
        Some(sandbox::COMMAND | sandbox::OLD_COMMAND)
    ) {
        return sandbox::run(env::args().nth(2).as_deref());
    }
    if command.as_deref() == Some(desktop::COMMAND) {
        return match desktop::serve() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error),
        };
    }
    if command.as_deref() == Some(document::COMMAND) {
        return match document::serve() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error),
        };
    }
    #[cfg(feature = "window")]
    if let Some(write) = match command.as_deref() {
        Some("icon") => Some(window::app_icon::write_png as WriteIcon),
        Some("page-icon") => Some(window::app_icon::write_page_png as WriteIcon),
        _ => None,
    } {
        return match icon(write, env::args().nth(2), env::args().nth(3)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => fail(&error),
        };
    }
    let home = match Home::find() {
        Ok(home) => home,
        Err(error) => return fail(&error),
    };
    dotori_native::read_search_path_soon();
    let result = match command.as_deref() {
        #[cfg(debug_assertions)]
        None if env::var_os("DOTORI_TEST_WITHOUT_TRAY").is_some() => on_runtime(daemon::run(home)),
        #[cfg(feature = "window")]
        None => runtime().and_then(|runtime| tray::run(home, &runtime, tray::Start::Person)),
        #[cfg(not(feature = "window"))]
        None => Err(server::no_desktop()),
        #[cfg(feature = "window")]
        Some(launch::IN_TRAY) => {
            runtime().and_then(|runtime| tray::run(home, &runtime, tray::Start::InTray))
        }
        #[cfg(target_os = "linux")]
        Some(server::JOIN) => on_runtime(server::join(home, env::args().nth(2))),
        #[cfg(target_os = "linux")]
        Some(server::SERVE) => on_runtime(server::serve(home)),
        Some("mcp") => on_runtime(tools::serve(home)),
        #[cfg(feature = "window")]
        Some("window") => {
            daemon::keep_to_itself();
            window::run(home, window::Which::Chat)
        }
        #[cfg(feature = "window")]
        Some("settings") => {
            daemon::keep_to_itself();
            window::run(home, window::Which::Settings)
        }
        #[cfg(feature = "window")]
        Some("onboarding") => {
            daemon::keep_to_itself();
            window::run(home, window::Which::Onboarding)
        }
        Some("memory") => on_runtime(memory_cli::run(home, env::args().skip(2).collect())),
        Some("search-eval") => on_runtime(search_eval::run(home, env::args().nth(2))),
        #[cfg(target_os = "linux")]
        Some(update::COMMAND) if env::args().len() == 2 => server::update(&home),
        Some(update::COMMAND) => update::serve(&home, &env::args().skip(2).collect::<Vec<_>>()),
        Some(_) => return fail(USAGE),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(&error),
    }
}

#[cfg(feature = "window")]
type WriteIcon = fn(u32, &std::path::Path) -> Result<(), String>;

#[cfg(feature = "window")]
fn icon(write: WriteIcon, side: Option<String>, path: Option<String>) -> Result<(), String> {
    let side = side
        .and_then(|side| side.parse::<u32>().ok())
        .filter(|side| (1..=ICON_LARGEST).contains(side));
    let (Some(side), Some(path)) = (side, path) else {
        return Err(String::from(USAGE));
    };
    write(side, std::path::Path::new(&path))
}

fn runtime() -> Result<Runtime, String> {
    Runtime::new().map_err(|error| format!("cannot start the async runtime: {error}"))
}

fn on_runtime(work: impl Future<Output = Result<(), String>>) -> Result<(), String> {
    runtime()?.block_on(work)
}

fn fail(error: &str) -> ExitCode {
    eprintln!("dotori: {error}");
    ExitCode::FAILURE
}
