//! dotori on a Linux server without a desktop. `dotori join` links the server to a PC the owner
//! already uses, which sends it the model, the keys and the rest of the settings, and keeps it
//! running as a service. `dotori serve` is that service: the daemon without a tray. First run and
//! the settings stay in the windows, so a server is never set up on its own.

use std::io::Write;

use dotori_connectors::peer::hub::JoinError;
use dotori_connectors::sandbox::Sandbox;
use dotori_mcp::browser;

use crate::daemon;
use crate::door::Opener;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::first_run::Step;
use crate::home::Home;
use crate::joining::Unjoinable;
use crate::joining::join_pc;
use crate::joining::join_target;
use crate::joining::shown_name;
use crate::keychain;
use crate::live;
use crate::pc_store::PcStore;
use crate::refill;
use crate::refill::After;
use crate::sandbox;
use crate::words::words;

/// The subcommand that links a server to a PC the owner already uses.
pub(crate) const JOIN: &str = "join";

/// The subcommand that runs the daemon without a tray.
pub(crate) const SERVE: &str = "serve";

const TEST_AS_ROOT: &str = "DOTORI_TEST_AS_ROOT";

fn with_command(said: &str, command: &str) -> String {
    format!("{said}\n  {command}")
}

/// What `dotori` says where there is no desktop to open a window on.
pub(crate) fn no_desktop() -> String {
    with_command(words().server.no_desktop, &typed(JOIN))
}

fn typed(command: &str) -> String {
    format!("dotori {command}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    New,
    Joined,
    /// The owner set dotori up here in the windows, so its conversations and keys are its own.
    InUse,
}

impl Standing {
    fn of(server: bool, first_run: FirstRun) -> Self {
        match first_run {
            FirstRun::Unbegun | FirstRun::At(Step::Welcome) => Self::New,
            FirstRun::Joined | FirstRun::Done if server => Self::Joined,
            FirstRun::At(_) | FirstRun::Joined | FirstRun::Done => Self::InUse,
        }
    }

    fn read(store: &PcStore) -> Result<Self, String> {
        Ok(Self::of(store.is_server()?, first_run::read(store)))
    }
}

/// Links this server with the code typed into the terminal, trying `address` in place of those in
/// the code when there is one, and starts dotori as a service. Run again on a server that joined,
/// it only sets the service up again.
pub(crate) async fn join(home: Home, address: Option<String>) -> Result<(), String> {
    prepare(&home)?;
    let store = PcStore::new(&home);
    match Standing::read(&store)? {
        Standing::New => {
            let lock = Opener::Daemon.take(&home)?;
            let name = link(&home, &store, &address.unwrap_or_default()).await?;
            drop(lock);
            println!("{}", (words().server.joined)(&name));
        }
        Standing::Joined => println!("{}", words().server.already_joined),
        Standing::InUse => return Err(String::from(words().server.in_use)),
    }
    if Sandbox::new(&home.private()).ready().await.is_err() {
        println!(
            "{}",
            with_command(words().server.commands_blocked, &sandbox::by_hand())
        );
    }
    if browser::needs_chrome() {
        println!(
            "{}",
            with_command(words().server.browser_blocked, browser::INSTALL_CHROME)
        );
    }
    service::start().map_err(|why| {
        eprintln!("dotori: {why}");
        with_command(words().server.no_service, &typed(SERVE))
    })
}

/// Runs the daemon until a signal stops it.
pub(crate) async fn serve(home: Home) -> Result<(), String> {
    prepare(&home)?;
    if Standing::read(&PcStore::new(&home))? != Standing::Joined {
        return Err(with_command(words().server.not_joined, &typed(JOIN)));
    }
    let lock = Opener::Daemon.take(&home)?;
    refill::settle(&home)?;
    match daemon::serve(home, lock, None::<fn()>, || {}, std::future::pending()).await? {
        After::Ends => Ok(()),
        After::StartsAgain => Err(start_in_place()),
    }
}

fn start_in_place() -> String {
    use std::os::unix::process::CommandExt;

    let error = match dotori_native::same_command() {
        Ok(mut same) => same.arg(SERVE).exec(),
        Err(error) => error,
    };
    format!("dotori did not start again: {error}")
}

/// Updates dotori on a server that joined a PC, asking for the administrator's password in the
/// terminal when a package put dotori there.
pub(crate) fn update(home: &Home) -> Result<(), String> {
    prepare(home)?;
    if Standing::read(&PcStore::new(home))? != Standing::Joined {
        return Err(with_command(words().server.not_joined, &typed(JOIN)));
    }
    updating::run(home)
}

fn prepare(home: &Home) -> Result<(), String> {
    daemon::keep_to_itself();
    keychain::keep_in_files();
    live::take_settings(home);
    let tested = cfg!(debug_assertions) && std::env::var_os(TEST_AS_ROOT).is_some();
    if !sandbox::needs_admin() && !tested {
        return Err(String::from(words().server.not_root));
    }
    Ok(())
}

async fn link(home: &Home, store: &PcStore, address: &str) -> Result<String, String> {
    let (code, addresses) =
        join_target(&typed_code()?, address).map_err(|unjoinable| match unjoinable {
            Unjoinable::UnreadableCode => String::from(words().onboarding.code_unreadable),
            Unjoinable::NoAddress => with_command(
                words().server.address_needed,
                &format!("{} {}", typed(JOIN), words().onboarding.address_placeholder),
            ),
        })?;
    let joined = join_pc(home, &code, &addresses)
        .await
        .map_err(|error| match error {
            JoinError::OtherVersion => String::from(words().onboarding.join_other_version),
            JoinError::There(_) => (words().onboarding.join_failed)(),
            JoinError::Here(error) => (words().onboarding.join_here_failed)(&error),
        })?;
    first_run::write_server(store)?;
    Ok(shown_name(&joined.name, &joined.device))
}

fn typed_code() -> Result<String, String> {
    println!("{}", words().onboarding.join_hint);
    print!("> ");
    let mut code = String::new();
    std::io::stdout()
        .flush()
        .and_then(|()| std::io::stdin().read_line(&mut code))
        .map_err(|error| error.to_string())?;
    Ok(code)
}

mod service;
mod updating;

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
