//! Which browser dotori drives: one set in the settings, a Chrome or Edge on this PC, or its own
//! Chrome for Testing, fetched in the background on first use.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use serde_json::json;

use crate::chrome;
use crate::installed;

use super::Browser;
use super::BrowserConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Testing,
    Chrome,
    Edge,
    Custom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chosen {
    pub(crate) executable: PathBuf,
    pub(crate) kind: Kind,
}

#[derive(Debug)]
pub(super) enum Install {
    Fetching,
    Ready(Chosen),
    Failed(String),
}

/// The browser dotori drives when no path is set: a Chrome or Edge on this computer, and then the
/// Chrome for Testing already in `downloads`.
pub fn automatic(downloads: &Path) -> Option<PathBuf> {
    detect(downloads).map(|chosen| chosen.executable)
}

/// The command that installs Google Chrome on Ubuntu, whose own profile lets it start.
pub const INSTALL_CHROME: &str = "curl -fLO https://dl.google.com/linux/direct/google-chrome-stable_current_amd64.deb && sudo apt install ./google-chrome-stable_current_amd64.deb";

/// Whether this system keeps the browser dotori downloads from starting, has no Chrome or Edge
/// to use instead, and can run what [`INSTALL_CHROME`] installs, which Google makes for x86-64.
pub fn needs_chrome() -> bool {
    cfg!(target_arch = "x86_64")
        && dotori_native::user_namespaces_restricted()
        && installed::found().is_none()
}

fn detect(downloads: &Path) -> Option<Chosen> {
    prefer(installed::found(), chrome::installed(downloads))
}

pub(super) fn prefer(installed: Option<Chosen>, downloaded: Option<PathBuf>) -> Option<Chosen> {
    installed.or_else(|| {
        downloaded.map(|executable| Chosen {
            executable,
            kind: Kind::Testing,
        })
    })
}

pub(super) fn start(config: &BrowserConfig) -> Option<Chosen> {
    config
        .executable
        .clone()
        .filter(|path| path.is_file())
        .map(|executable| Chosen {
            executable,
            kind: Kind::Custom,
        })
        .or_else(|| detect(&config.downloads))
}

pub(super) fn profile_for(base: &Path, kind: Kind) -> PathBuf {
    base.join(match kind {
        Kind::Testing => "testing",
        Kind::Chrome => "chrome",
        Kind::Edge => "edge",
        Kind::Custom => "custom",
    })
}

pub(super) fn profile(executable: Option<&Path>, downloads: &Path, profiles: &Path) -> PathBuf {
    let kind = executable
        .filter(|path| path.is_file())
        .map(|_| Kind::Custom)
        .or_else(|| detect(downloads).map(|chosen| chosen.kind))
        .unwrap_or(Kind::Testing);
    profile_for(profiles, kind)
}

pub(super) fn fetch(install: Arc<std::sync::Mutex<Install>>, downloads: PathBuf) {
    if tokio::runtime::Handle::try_current().is_err() {
        *install.lock().expect("unpoisoned") =
            Install::Failed(String::from("no runtime to download the browser on"));
        return;
    }
    tokio::spawn(async move {
        let done = match chrome::ensure(&downloads).await {
            Ok(executable) => Install::Ready(Chosen {
                executable,
                kind: Kind::Testing,
            }),
            Err(error) => {
                eprintln!("dotori: the browser could not be downloaded: {error}");
                Install::Failed(error)
            }
        };
        *install.lock().expect("unpoisoned") = done;
    });
}

const NO_PRELOADING: u8 = 2;

pub(super) fn set_preferences(profile: &Path) -> Result<(), String> {
    let path = profile.join("Default").join("Preferences");
    let mut preferences = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({})),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    if !preferences.is_object() {
        preferences = json!({});
    }
    preferences["credentials_enable_service"] = json!(false);
    preferences["credentials_enable_autosignin"] = json!(false);
    if !preferences["profile"].is_object() {
        preferences["profile"] = json!({});
    }
    preferences["profile"]["password_manager_enabled"] = json!(false);
    if !preferences["net"].is_object() {
        preferences["net"] = json!({});
    }
    preferences["net"]["network_prediction_options"] = json!(NO_PRELOADING);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let draft = path.with_extension("dotori-new");
    std::fs::write(&draft, preferences.to_string()).map_err(|error| error.to_string())?;
    std::fs::rename(&draft, &path).map_err(|error| error.to_string())
}

impl Browser {
    pub(super) fn executable(&self) -> Result<Chosen, String> {
        let mut install = self.install.lock().expect("unpoisoned");
        if matches!(&*install, Install::Ready(chosen) if !chosen.executable.is_file()) {
            *install = Install::Failed(String::from("the browser is no longer where it was"));
        }
        match &*install {
            Install::Ready(chosen) => Ok(chosen.clone()),
            Install::Fetching => Err(String::from(
                "dotori is downloading its own browser for the first time; try again in a few minutes",
            )),
            Install::Failed(error) => {
                if let Some(found) = start(&self.config) {
                    *install = Install::Ready(found.clone());
                    return Ok(found);
                }
                let error =
                    format!("dotori's browser could not be downloaded, trying again: {error}");
                *install = Install::Fetching;
                fetch(Arc::clone(&self.install), self.config.downloads.clone());
                Err(error)
            }
        }
    }
}
