use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use crate::home::HOME_VARIABLE;
use crate::os_files;
use crate::words::words;

use super::SERVE;
use super::with_command;

const UNIT: &str = "dotori.service";
const LINGER: [&str; 2] = ["loginctl", "enable-linger"];
const RUNTIME_FOLDER: &str = "XDG_RUNTIME_DIR";

/// Writes dotori into systemd as a service of this user and starts it, now and with the system.
/// A development build leaves the system as it is.
pub(super) fn start() -> Result<(), String> {
    if !os_files::REGISTERS {
        return Ok(());
    }
    let program = dotori_native::own_program().map_err(|error| error.to_string())?;
    let home = std::env::var_os(HOME_VARIABLE).map(PathBuf::from);
    let unit = unit(&program, home.as_deref())?;
    let path = os_files::config_folder()?
        .join("systemd")
        .join("user")
        .join(UNIT);
    os_files::place(&path, Some(unit.as_bytes()))?;
    let lingers = run(dotori_native::command(LINGER[0]).args([LINGER[1], &user()])).is_ok();
    run(systemctl().arg("daemon-reload"))?;
    run(systemctl().args(["enable", "--now", UNIT]))?;
    println!("{}", words().server.running);
    if !lingers {
        println!(
            "{}",
            with_command(
                words().server.lingers_not,
                &format!("sudo {} \"$USER\"", LINGER.join(" "))
            )
        );
    }
    Ok(())
}

/// Starts the service again, so it runs the program as it is now.
pub(super) fn restart() -> Result<(), String> {
    if !os_files::REGISTERS {
        return Ok(());
    }
    run(systemctl().args(["restart", UNIT])).map_err(|why| {
        eprintln!("dotori: {why}");
        with_command(
            words().server.not_restarted,
            &format!("systemctl --user restart {UNIT}"),
        )
    })
}

fn systemctl() -> Command {
    let mut command = dotori_native::command("systemctl");
    command.arg("--user");
    if std::env::var_os(RUNTIME_FOLDER).is_none() {
        command.env(RUNTIME_FOLDER, format!("/run/user/{}", user()));
    }
    command
}

fn user() -> String {
    rustix::process::geteuid().as_raw().to_string()
}

fn run(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let status = dotori_native::status(command).map_err(|error| format!("{name}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{name}: {status}"))
    }
}

/// The unit that runs `program`, on the home at `home` when it is not the usual one. Stopping it
/// asks only the daemon to end, which ends its own helpers in order.
pub(super) fn unit(program: &Path, home: Option<&Path>) -> Result<String, String> {
    let environment = match home {
        Some(home) => format!(
            "Environment={}\n",
            quoted(&format!("{HOME_VARIABLE}={}", text(home)?))
        ),
        None => String::new(),
    };
    Ok(format!(
        "[Unit]\nDescription=dotori\n\n\
         [Service]\nExecStart={} {SERVE}\n{environment}\
         Restart=on-failure\nRestartSec=10\nKillMode=mixed\n\n\
         [Install]\nWantedBy=default.target\n",
        quoted(text(program)?)
    ))
}

fn text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .filter(|text| !text.contains(char::is_control))
        .ok_or_else(|| format!("{path:?} cannot be written in a service"))
}

fn quoted(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}
