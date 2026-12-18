//! The apps on this PC that the owner lets dotori act on without asking first, kept in this PC's
//! own settings. A program means something only on the PC it runs on, so the list stays there
//! and is not shared with the owner's other PCs.

use std::path::Path;

use serde::Deserialize;
use serde::Serialize;

use crate::settings::Settings;

/// The settings part that keeps the list.
pub(crate) const PART: &str = "desktop";

/// What the owner lets dotori do on this PC's windows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DesktopSettings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) apps: Vec<AllowedApp>,
}

/// An app dotori acts on without asking, known by the program that shows its windows and called
/// `app` as its windows were. With `sends`, a press that sends to other people goes without
/// asking too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AllowedApp {
    pub(crate) program: String,
    pub(crate) app: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) sends: bool,
}

/// What the owner lets dotori do in one app without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Leave {
    pub(crate) sends: bool,
}

/// The apps `settings` let dotori act on, in the order the owner allowed them.
pub(crate) fn apps(settings: &Settings) -> &[AllowedApp] {
    settings
        .desktop
        .as_ref()
        .map_or(&[], |desktop| desktop.apps.as_slice())
}

/// What the settings at `path` let dotori do in the windows of `program`. A program the
/// operating system does not name is never let.
pub(crate) fn leave_of(path: &Path, program: &str) -> Option<Leave> {
    if program.is_empty() {
        return None;
    }
    let settings = Settings::load(path).ok()?;
    apps(&settings)
        .iter()
        .find(|allowed| allowed.program == program)
        .map(|allowed| Leave {
            sends: allowed.sends,
        })
}

/// Lets dotori act on `program`, called `app`, without asking. An app let already keeps what
/// it was let.
pub(crate) fn allow(path: &Path, program: &str, app: &str) -> Result<(), String> {
    if program.is_empty() {
        return Err(String::from("the operating system does not name this app"));
    }
    Settings::change_part(path, PART, |settings| {
        let desktop = settings
            .desktop
            .get_or_insert_with(DesktopSettings::default);
        if !desktop
            .apps
            .iter()
            .any(|allowed| allowed.program == program)
        {
            desktop.apps.push(AllowedApp {
                program: program.to_owned(),
                app: app.to_owned(),
                sends: false,
            });
        }
    })
}

/// Lets presses that send to other people in `program` go without asking, or ask again.
pub(crate) fn set_sends(path: &Path, program: &str, sends: bool) -> Result<(), String> {
    Settings::change_part(path, PART, |settings| {
        if let Some(allowed) = settings
            .desktop
            .as_mut()
            .and_then(|desktop| desktop.apps.iter_mut().find(|app| app.program == program))
        {
            allowed.sends = sends;
        }
    })
}

/// Takes `program` off the list, so dotori asks again before acting on it.
pub(crate) fn remove(path: &Path, program: &str) -> Result<(), String> {
    Settings::change_part(path, PART, |settings| {
        if let Some(desktop) = settings.desktop.as_mut() {
            desktop.apps.retain(|allowed| allowed.program != program);
        }
        if settings
            .desktop
            .as_ref()
            .is_some_and(|desktop| desktop.apps.is_empty())
        {
            settings.desktop = None;
        }
    })
}

#[cfg(test)]
#[path = "desktop_apps.test.rs"]
mod tests;
