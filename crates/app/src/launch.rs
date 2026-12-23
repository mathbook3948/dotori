//! Starting dotori again as a process of its own, for a window or for the tray.

use std::thread;

/// The argument of a start that only brings up the tray: the one at login, and the one a window or
/// the link makes when it finds dotori not running. A launcher starts dotori with no argument.
pub(crate) const IN_TRAY: &str = "--tray";

/// Starts another dotori process that shows `command`, such as the settings window.
pub(crate) fn open(command: &str) {
    launch(&[command]);
}

/// Starts dotori in the tray alone, as a window does when it finds dotori not running.
pub(crate) fn start() {
    launch(&[IN_TRAY]);
}

fn launch(arguments: &[&str]) {
    if cfg!(test) {
        return;
    }
    dotori_native::let_any_process_come_to_front();
    let started = dotori_native::same_command()
        .and_then(|mut same| dotori_native::spawn(same.args(arguments)));
    match started {
        Ok(mut child) => {
            thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("dotori: cannot start {arguments:?}: {error}"),
    }
}
