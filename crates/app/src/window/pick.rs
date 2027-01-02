//! The system's file picker, the one way a window asks the owner for files on their computer, or
//! for a place to put one.
//! It opens in the folder the field already names, so the owner starts next to what they
//! chose before instead of wherever the system opened last.
//!
//! The picker sits over the window that asked only on macOS and Windows. GPUI panics when
//! asked for an X11 window's handle, and for any display handle on Windows, so a picker on Linux
//! has no parent, and elsewhere it is given the display handle its system always has.

use std::path::Path;
use std::path::PathBuf;

use gpui::Window;
use raw_window_handle::DisplayHandle;
use raw_window_handle::HandleError;
use raw_window_handle::HasDisplayHandle;
use raw_window_handle::HasWindowHandle;
use raw_window_handle::WindowHandle;

/// What a picker asks for.
pub(crate) struct Ask<'a> {
    /// The title the picker shows, if any.
    pub(crate) title: Option<&'a str>,
    /// A path a field holds now: the picker opens in its folder with it chosen, or in the nearest
    /// folder above it that is there.
    pub(crate) near: Option<&'a str>,
    /// Whether the owner may pick more than one file.
    pub(crate) many: bool,
}

/// Shows the system's file picker, over `window` when one asked, and gives the files the owner
/// picked, none when they closed it.
pub(crate) fn files(
    ask: Ask<'_>,
    window: Option<&Window>,
) -> impl Future<Output = Vec<PathBuf>> + use<> {
    let mut dialog = over(window);
    if let Some(title) = ask.title {
        dialog = dialog.set_title(title);
    }
    if let Some(start) = ask.near.and_then(|near| start_at(Path::new(near.trim()))) {
        dialog = dialog.set_directory(start.folder);
        if let Some(file) = start.file {
            dialog = dialog.set_file_name(file);
        }
    }
    let many = ask.many;
    async move {
        let picked = if many {
            dialog.pick_files().await.unwrap_or_default()
        } else {
            dialog.pick_file().await.into_iter().collect()
        };
        picked
            .iter()
            .map(|file| file.path().to_path_buf())
            .collect()
    }
}

/// Shows the system's dialog for saving a zip file, over `window` when one asked, with `name`
/// filled in. Gives where the owner wants the file, or nothing when they closed it. The system
/// has asked already when a file is there.
pub(crate) fn save(
    title: &str,
    name: &str,
    window: Option<&Window>,
) -> impl Future<Output = Option<PathBuf>> + use<> {
    let dialog = over(window)
        .set_title(title)
        .set_file_name(name)
        .add_filter("zip", &["zip"]);
    async move {
        let placed = dialog.save_file().await?;
        Some(placed.path().to_path_buf())
    }
}

fn over(window: Option<&Window>) -> rfd::AsyncFileDialog {
    let dialog = rfd::AsyncFileDialog::new();
    match window {
        Some(window) if GPUI_GIVES_WINDOW_HANDLES => dialog.set_parent(&Parent(window)),
        _ => dialog,
    }
}

const GPUI_GIVES_WINDOW_HANDLES: bool = cfg!(any(target_os = "macos", target_os = "windows"));

struct Parent<'a>(&'a Window);

impl HasWindowHandle for Parent<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        HasWindowHandle::window_handle(self.0)
    }
}

impl HasDisplayHandle for Parent<'_> {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        if cfg!(target_os = "windows") {
            Ok(DisplayHandle::windows())
        } else if cfg!(target_os = "macos") {
            Ok(DisplayHandle::appkit())
        } else {
            Err(HandleError::NotSupported)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Start {
    folder: PathBuf,
    file: Option<String>,
}

fn start_at(path: &Path) -> Option<Start> {
    if !path.is_absolute() {
        return None;
    }
    let bundle = path
        .ancestors()
        .filter(|above| {
            above
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
        })
        .last();
    let shown = bundle.unwrap_or(path);
    if shown.is_dir() && bundle.is_none() {
        return Some(Start {
            folder: shown.to_path_buf(),
            file: None,
        });
    }
    if shown.exists()
        && let (Some(folder), Some(file)) = (shown.parent(), shown.file_name())
    {
        return Some(Start {
            folder: folder.to_path_buf(),
            file: Some(file.to_string_lossy().into_owned()),
        });
    }
    shown
        .ancestors()
        .find(|above| above.is_dir())
        .map(|folder| Start {
            folder: folder.to_path_buf(),
            file: None,
        })
}

#[cfg(test)]
#[path = "pick.test.rs"]
mod tests;
