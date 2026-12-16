//! The name Windows shows for dotori outside its own windows: the Start menu shortcut, the taskbar
//! button the windows group under, which takes the shortcut's name, and the list of installed
//! apps. The setup names them all "dotori", and they follow the assistant's name from then on, as
//! the windows and the tray do. The installed apps list always says the name the shortcut has, so
//! the uninstaller finds the shortcut by it.

use std::fs;
use std::io;
use std::path::Path;

/// The id the Start menu shortcut and the window process share, by which the taskbar knows the
/// windows belong to the shortcut.
pub(crate) const APP_ID: &str = "mathbook3948.dotori";

const FALLBACK: &str = "dotori";

/// The shortcut's name for an assistant called `name`: the name without the characters a Windows
/// file name cannot hold, or "dotori" when nothing usable is left.
pub(crate) fn file_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
        .collect();
    let kept = kept.trim_start().trim_end_matches(['.', ' ']);
    if kept.is_empty() || names_a_device(kept) {
        FALLBACK.to_owned()
    } else {
        kept.to_owned()
    }
}

fn names_a_device(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    match base.as_bytes() {
        b"CON" | b"PRN" | b"AUX" | b"NUL" => true,
        [b'C', b'O', b'M', digit] | [b'L', b'P', b'T', digit] => (b'1'..=b'9').contains(digit),
        _ => false,
    }
}

/// Renames dotori's shortcut in `folder` from `shown` to `wanted`, both without ".lnk", and gives
/// the name the installed apps list should say after. It never replaces a shortcut of another
/// program, and then gives nothing, so the list keeps the old name. A shortcut the owner took
/// away stays away.
pub(crate) fn rename(folder: &Path, shown: &str, wanted: &str) -> io::Result<Option<String>> {
    let from = folder.join(format!("{shown}.lnk"));
    let to = folder.join(format!("{wanted}.lnk"));
    if to.exists() && !carries_app_id(&to)? {
        return Ok(None);
    }
    if from.exists() && carries_app_id(&from)? {
        fs::rename(&from, &to)?;
    }
    Ok(Some(wanted.to_owned()))
}

fn carries_app_id(path: &Path) -> io::Result<bool> {
    let id: Vec<u8> = APP_ID.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let file = fs::read(path)?;
    Ok(file.windows(id.len()).any(|part| part == id))
}

#[cfg(target_os = "windows")]
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{D47F3C6A-64E0-4761-A130-DAF58D60D734}_is1";
#[cfg(target_os = "windows")]
const SHOWN: &str = "DisplayName";
#[cfg(target_os = "windows")]
const FILE_NOT_FOUND: u32 = 0x8007_0002;

/// Renames the Start menu shortcut and the installed apps entry after the assistant called
/// `name`. A dotori the setup did not install has neither, and is left as it is.
#[cfg(target_os = "windows")]
pub(crate) fn follow(name: &str) -> Result<(), String> {
    let key = match windows_registry::CURRENT_USER
        .options()
        .read()
        .write()
        .open(UNINSTALL)
    {
        Err(error) if error.code().0.cast_unsigned() == FILE_NOT_FOUND => return Ok(()),
        opened => opened.map_err(|error| format!("{UNINSTALL}: {error}"))?,
    };
    let shown = key
        .get_string(SHOWN)
        .map_err(|error| format!("{UNINSTALL}\\{SHOWN}: {error}"))?;
    let wanted = file_name(name);
    if shown == wanted {
        return Ok(());
    }
    let folder = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .ok_or("APPDATA is not set")?
        .join(r"Microsoft\Windows\Start Menu\Programs");
    let renamed = rename(&folder, &shown, &wanted)
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    match renamed {
        Some(now) => key
            .set_string(SHOWN, now)
            .map_err(|error| format!("{UNINSTALL}\\{SHOWN}: {error}")),
        None => Err(format!("another program's shortcut is called {wanted}")),
    }
}

#[cfg(test)]
#[path = "shell_name.test.rs"]
mod tests;
