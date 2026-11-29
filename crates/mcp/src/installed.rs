//! The browsers already on this computer, Chrome first and Edge second.

use std::path::PathBuf;

use crate::browser::Chosen;
use crate::browser::Kind;

/// The Chrome or Edge already on this computer, Chrome first.
pub(crate) fn found() -> Option<Chosen> {
    first(chrome(), edge())
}

fn first(chrome: Vec<PathBuf>, edge: Vec<PathBuf>) -> Option<Chosen> {
    pick(chrome)
        .map(|executable| Chosen {
            executable,
            kind: Kind::Chrome,
        })
        .or_else(|| {
            pick(edge).map(|executable| Chosen {
                executable,
                kind: Kind::Edge,
            })
        })
}

fn pick(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|path| path.is_file())
}

#[cfg(windows)]
fn chrome() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for key in [
        "ProgramFiles",
        "ProgramW6432",
        "ProgramFiles(x86)",
        "LOCALAPPDATA",
    ] {
        if let Some(base) = std::env::var_os(key) {
            paths.push(
                PathBuf::from(base)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
            );
        }
    }
    paths
}

#[cfg(windows)]
fn edge() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for key in [
        "ProgramFiles(x86)",
        "ProgramFiles",
        "ProgramW6432",
        "LOCALAPPDATA",
    ] {
        if let Some(base) = std::env::var_os(key) {
            paths.push(
                PathBuf::from(base)
                    .join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
            );
        }
    }
    paths
}

#[cfg(target_os = "macos")]
fn chrome() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    )];
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(
            PathBuf::from(home)
                .join("Applications")
                .join("Google Chrome.app")
                .join("Contents")
                .join("MacOS")
                .join("Google Chrome"),
        );
    }
    paths
}

#[cfg(target_os = "macos")]
fn edge() -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from(
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    )];
    if let Some(home) = std::env::var_os("HOME") {
        paths.push(
            PathBuf::from(home)
                .join("Applications")
                .join("Microsoft Edge.app")
                .join("Contents")
                .join("MacOS")
                .join("Microsoft Edge"),
        );
    }
    paths
}

#[cfg(all(unix, not(target_os = "macos")))]
fn chrome() -> Vec<PathBuf> {
    let mut paths = on_path(&["google-chrome", "google-chrome-stable"]);
    paths.push(PathBuf::from("/opt/google/chrome/chrome"));
    paths
}

#[cfg(all(unix, not(target_os = "macos")))]
fn edge() -> Vec<PathBuf> {
    let mut paths = on_path(&["microsoft-edge", "microsoft-edge-stable"]);
    paths.push(PathBuf::from("/opt/microsoft/msedge/msedge"));
    paths
}

#[cfg(all(unix, not(target_os = "macos")))]
fn on_path(names: &[&str]) -> Vec<PathBuf> {
    let Some(path) = std::env::var_os("PATH") else {
        return Vec::new();
    };
    std::env::split_paths(&path)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .collect()
}

#[cfg(test)]
#[path = "installed.test.rs"]
mod tests;
