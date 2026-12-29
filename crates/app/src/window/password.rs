//! Plain keys in a password field, as browsers give `<input type="password">`: while the field
//! holds the focus, the OS input method that composes letters, such as one for Korean, gives way
//! to the letter printed on each key.

use std::any::Any;

use gpui::App;
use gpui::Global;
use gpui::Window;

/// Plain keys in a window until it is dropped.
pub(crate) type PlainKeys = Box<dyn Any>;

/// How the windows of this app set the keyboard aside for a password field. Without it, as in
/// tests that do not set it, the keyboard is left as it is.
pub(crate) struct PasswordKeys(pub(crate) fn(&Window) -> Option<PlainKeys>);

impl Global for PasswordKeys {}

pub(crate) fn install(cx: &mut App) {
    cx.set_global(PasswordKeys(from_os));
}

/// Plain keys in `window` while the returned value lives, where this app can set them.
pub(crate) fn plain_keys(window: &Window, cx: &App) -> Option<PlainKeys> {
    cx.try_global::<PasswordKeys>()
        .and_then(|keys| (keys.0)(window))
}

#[cfg(target_os = "macos")]
fn from_os(window: &Window) -> Option<PlainKeys> {
    use raw_window_handle::HasWindowHandle;
    let handle = HasWindowHandle::window_handle(window).ok()?;
    dotori_native::PasswordTyping::begin(handle.as_raw())
        .inspect_err(|error| eprintln!("dotori: a password field takes composed letters: {error}"))
        .ok()
        .map(|typing| Box::new(typing) as PlainKeys)
}

// ast-grep-ignore
// On Windows and Wayland GPUI itself sets the input method aside for a field whose `accepts_text_input` refuses it.
#[cfg(not(target_os = "macos"))]
fn from_os(_: &Window) -> Option<PlainKeys> {
    None
}
