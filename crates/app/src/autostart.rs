//! Starting dotori when the owner logs in, and on Linux the launcher entry that lists dotori among
//! the desktop's apps.

use std::env;
use std::fs;
use std::io;
use std::path::Path;
#[cfg(not(target_os = "windows"))]
use std::path::PathBuf;

use crate::pc_store::PcStore;

/// Whether this build writes itself into the OS. A development build leaves the OS as it is, so
/// it never starts at login in place of the owner's dotori.
pub(crate) const REGISTERS: bool = !cfg!(debug_assertions);

/// Brings the OS in line with the program as it runs now: it starts at login unless the owner
/// turned that off, and on Linux the desktop lists it. Every start writes the entries again, so
/// they follow the program wherever it was moved.
pub(crate) fn settle(store: &PcStore) {
    if !REGISTERS {
        return;
    }
    let program = match env::current_exe() {
        Ok(program) => program,
        Err(error) => {
            eprintln!("dotori: cannot find its own program: {error}");
            return;
        }
    };
    #[cfg(target_os = "linux")]
    if let Err(error) = list_in_launcher(&program) {
        eprintln!("dotori: the desktop does not list dotori: {error}");
    }
    let written = store.starts_at_login().and_then(|on| write(&program, on));
    if let Err(error) = written {
        eprintln!("dotori: the start at login stays as it was: {error}");
    }
}

/// Writes into the OS whether dotori starts at login, and keeps that as the owner's choice once
/// the OS took it.
pub(crate) fn choose(store: &PcStore, on: bool) -> Result<(), String> {
    let program = env::current_exe().map_err(|error| error.to_string())?;
    write(&program, on)?;
    store.set_starts_at_login(on)
}

fn place(path: &Path, text: Option<&str>) -> Result<(), String> {
    let done = match text {
        Some(text) if fs::read_to_string(path).is_ok_and(|old| old == text) => Ok(()),
        Some(text) => path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(path, text)),
        None => match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    };
    done.map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(not(target_os = "windows"))]
fn user_folder() -> Result<PathBuf, String> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| String::from("HOME is not set"))
}

#[cfg(target_os = "linux")]
const ENTRY: &str = "dotori.desktop";
#[cfg(target_os = "linux")]
const ICON_SIDE: u32 = 256;

#[cfg(target_os = "linux")]
fn write(program: &Path, on: bool) -> Result<(), String> {
    let config = match env::var_os("XDG_CONFIG_HOME") {
        Some(config) => PathBuf::from(config),
        None => user_folder()?.join(".config"),
    };
    let entry = on.then(|| desktop_entry(program));
    place(&config.join("autostart").join(ENTRY), entry.as_deref())
}

#[cfg(target_os = "linux")]
fn list_in_launcher(program: &Path) -> Result<(), String> {
    let data = match env::var_os("XDG_DATA_HOME") {
        Some(data) => PathBuf::from(data),
        None => user_folder()?.join(".local").join("share"),
    };
    let icons = data
        .join("icons")
        .join("hicolor")
        .join(format!("{ICON_SIDE}x{ICON_SIDE}"))
        .join("apps");
    fs::create_dir_all(&icons).map_err(|error| format!("{}: {error}", icons.display()))?;
    crate::window::app_icon::write_png(ICON_SIDE, &icons.join("dotori.png"))?;
    place(
        &data.join("applications").join(ENTRY),
        Some(&desktop_entry(program)),
    )
}

#[cfg(target_os = "linux")]
fn desktop_entry(program: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=dotori\nExec={}\nIcon=dotori\nTerminal=false\n\
         Categories=Utility;\nStartupWMClass=dotori\n",
        exec_quoted(&program.to_string_lossy())
    )
}

#[cfg(target_os = "linux")]
fn exec_quoted(program: &str) -> String {
    let mut quoted = String::from("\"");
    for character in program.chars() {
        match character {
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(character);
            }
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(target_os = "macos")]
const AGENT: &str = "io.github.mathbook3948.dotori";

#[cfg(target_os = "macos")]
fn write(program: &Path, on: bool) -> Result<(), String> {
    let text = program.to_string_lossy();
    if on && text.contains("/AppTranslocation/") {
        return Err(String::from(
            "macOS runs dotori from a copy it moves; move dotori to Applications",
        ));
    }
    let agent = on.then(|| launch_agent(&text));
    place(
        &user_folder()?
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{AGENT}.plist")),
        agent.as_deref(),
    )
}

#[cfg(target_os = "macos")]
fn launch_agent(program: &str) -> String {
    let escaped = program
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n\
         \t<key>Label</key>\n\t<string>{AGENT}</string>\n\
         \t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{escaped}</string>\n\t</array>\n\
         \t<key>RunAtLoad</key>\n\t<true/>\n\
         \t<key>ProcessType</key>\n\t<string>Interactive</string>\n\
         </dict>\n</plist>\n"
    )
}

#[cfg(target_os = "windows")]
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(target_os = "windows")]
const VALUE: &str = "dotori";

#[cfg(target_os = "windows")]
fn write(program: &Path, on: bool) -> Result<(), String> {
    let run = windows_registry::CURRENT_USER
        .create(RUN)
        .map_err(|error| format!("{RUN}: {error}"))?;
    let done = if on {
        run.set_string(VALUE, format!("\"{}\"", program.display()))
    } else if run.get_string(VALUE).is_ok() {
        run.remove_value(VALUE)
    } else {
        Ok(())
    };
    done.map_err(|error| format!("{RUN}\\{VALUE}: {error}"))
}

#[cfg(test)]
#[path = "autostart.test.rs"]
mod tests;
