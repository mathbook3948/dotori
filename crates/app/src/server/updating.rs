use crate::about;
use crate::home::Home;
use crate::releases;
use crate::releases::Unfetched;
use crate::update;
use crate::words::words;

use super::with_command;

/// Puts the newest release in place of this program and starts the service again on it. The old
/// version keeps running until the new one is in, and stays when it does not go in.
pub(super) fn run(home: &Home) -> Result<(), String> {
    let said = &words().server;
    let program = dotori_native::own_program().map_err(|error| error.to_string())?;
    let Some(release) = releases::check(&program).map_err(failed)? else {
        println!("{}", (said.newest)(about::VERSION));
        return Ok(());
    };
    let by_hand = || with_command(said.update_by_hand, &release.page);
    let installer = release.installer.as_ref().ok_or_else(by_hand)?;
    println!("{}", (said.fetching)(&release.version));
    match update::install_from_terminal(home, &program, installer) {
        Ok(()) => {}
        Err(Unfetched::Unverified) => return Err(by_hand()),
        Err(Unfetched::Failed(why)) => return Err(failed(why)),
    }
    println!("{}", (said.updated)(&release.version));
    super::service::restart()
}

fn failed(why: String) -> String {
    eprintln!("dotori: {why}");
    String::from(words().settings.update_failed)
}
