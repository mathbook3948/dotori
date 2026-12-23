//! Starting dotori when the owner logs in, on Linux the launcher entry that lists dotori among the
//! desktop's apps, and on Windows the name the Start menu lists it by. The start at login carries
//! [`IN_TRAY`], so it stays in the tray, while the launcher's start carries nothing and opens a
//! window.

#[cfg(not(target_os = "windows"))]
use std::env;
#[cfg(not(target_os = "windows"))]
use std::fs;
#[cfg(not(target_os = "windows"))]
use std::io;
use std::path::Path;
#[cfg(not(target_os = "windows"))]
use std::path::PathBuf;

use crate::pc_store::PcStore;
use crate::tray::IN_TRAY;

/// Whether this build writes itself into the OS. A development build leaves the OS as it is, so
/// it never starts at login in place of the owner's dotori.
pub(crate) const REGISTERS: bool = !cfg!(debug_assertions);

/// Brings the OS in line with the program as it runs now: it starts at login unless the owner
/// turned that off, and on Linux the desktop lists it. Every start writes the entries again, so
/// they follow the program wherever it was moved. Only the process that holds the home's lock
/// calls it, so a second copy that ends at once never takes the entries over.
pub(crate) fn settle(store: &PcStore) {
    if !REGISTERS {
        return;
    }
    let program = match dotori_native::own_program() {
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

/// Names dotori after the assistant called `name` where Windows lists it outside the windows: the
/// Start menu, the taskbar and the installed apps. Like [`settle`], only the process that holds
/// the home's lock calls it, as the tray starts and whenever the name changes.
pub(crate) fn name_after(name: &str) {
    if !REGISTERS {
        return;
    }
    #[cfg(target_os = "windows")]
    if let Err(error) = crate::shell_name::follow(name) {
        eprintln!("dotori: Windows keeps showing the old name: {error}");
    }
    #[cfg(not(target_os = "windows"))]
    let _ = name;
}

/// Writes into the OS whether dotori starts at login, and keeps that as the owner's choice once
/// the OS took it. When the choice cannot be kept, the OS is put back as it was. A development
/// build only keeps the choice.
pub(crate) fn choose(store: &PcStore, on: bool) -> Result<(), String> {
    if !REGISTERS {
        return store.set_starts_at_login(on);
    }
    let program = dotori_native::own_program().map_err(|error| error.to_string())?;
    write(&program, on)?;
    store.set_starts_at_login(on).inspect_err(|_| {
        let _ = write(&program, !on);
    })
}

/// Puts `text` in the file at `path`, or takes the file away when there is none. A file that
/// already holds it is left as it is.
#[cfg(not(target_os = "windows"))]
pub(crate) fn place(path: &Path, text: Option<&[u8]>) -> Result<(), String> {
    let done = match text {
        Some(text) if fs::read(path).is_ok_and(|old| old == text) => Ok(()),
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
    let config = config_folder()?;
    let entry = on
        .then(|| desktop_entry(program, Some(IN_TRAY)))
        .transpose()?;
    place(
        &config.join("autostart").join(ENTRY),
        entry.as_deref().map(str::as_bytes),
    )
}

#[cfg(target_os = "linux")]
fn list_in_launcher(program: &Path) -> Result<(), String> {
    let data = match xdg("XDG_DATA_HOME") {
        Some(data) => data,
        None => user_folder()?.join(".local").join("share"),
    };
    let packaged = listed_by_package(program);
    let icon = (!packaged)
        .then(|| crate::window::app_icon::icon_png(ICON_SIDE))
        .transpose()?;
    let entry = (!packaged)
        .then(|| desktop_entry(program, None))
        .transpose()?;
    place(
        &data
            .join("icons")
            .join("hicolor")
            .join(format!("{ICON_SIDE}x{ICON_SIDE}"))
            .join("apps")
            .join("dotori.png"),
        icon.as_deref(),
    )?;
    place(
        &data.join("applications").join(ENTRY),
        entry.as_deref().map(str::as_bytes),
    )
}

#[cfg(target_os = "linux")]
fn listed_by_package(program: &Path) -> bool {
    program.starts_with("/usr") && !program.starts_with("/usr/local")
}

/// The folder this user's programs keep their settings in.
#[cfg(target_os = "linux")]
pub(crate) fn config_folder() -> Result<PathBuf, String> {
    match xdg("XDG_CONFIG_HOME") {
        Some(config) => Ok(config),
        None => Ok(user_folder()?.join(".config")),
    }
}

#[cfg(target_os = "linux")]
fn xdg(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|folder| folder.is_absolute())
}

#[cfg(target_os = "linux")]
fn desktop_entry(program: &Path, argument: Option<&str>) -> Result<String, String> {
    let program = program.to_string_lossy();
    if program.contains(['\n', '\r']) {
        return Err(format!(
            "{program:?} has a line break, which a desktop entry cannot hold"
        ));
    }
    let argument = argument.map_or_else(String::new, |argument| format!(" {argument}"));
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName=dotori\nExec={}{argument}\nIcon=dotori\n\
         Terminal=false\nCategories=Utility;\nStartupWMClass=dotori\n",
        exec_quoted(&program)
    ))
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
    if on && (text.contains("/AppTranslocation/") || program.starts_with("/Volumes")) {
        return Err(String::from(
            "dotori runs from a copy or a disk image that is gone at login; move dotori to \
             Applications",
        ));
    }
    let agent = on.then(|| launch_agent(&text));
    place(
        &user_folder()?
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{AGENT}.plist")),
        agent.as_deref().map(str::as_bytes),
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
         \t<key>ProgramArguments</key>\n\t<array>\n\t\t<string>{escaped}</string>\n\
         \t\t<string>{IN_TRAY}</string>\n\t</array>\n\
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
const FILE_NOT_FOUND: u32 = 0x8007_0002;

#[cfg(target_os = "windows")]
fn write(program: &Path, on: bool) -> Result<(), String> {
    let run = windows_registry::CURRENT_USER
        .create(RUN)
        .map_err(|error| format!("{RUN}: {error}"))?;
    let done = if on {
        run.set_string(VALUE, format!("\"{}\" {IN_TRAY}", program.display()))
    } else {
        match run.remove_value(VALUE) {
            Err(error) if error.code().0.cast_unsigned() == FILE_NOT_FOUND => Ok(()),
            other => other,
        }
    };
    done.map_err(|error| format!("{RUN}\\{VALUE}: {error}"))
}

#[cfg(all(test, not(target_os = "windows")))]
#[path = "autostart.test.rs"]
mod tests;
