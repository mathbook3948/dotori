//! The letter an input method is still composing, such as a Korean syllable: every key that
//! changes it reaches the input method, and none is left behind in a field the owner left.

use gpui::App;
use gpui::Global;
use gpui::Window;

/// How the windows of this app have the input method forget the letter it composes. Without it,
/// as in tests that do not set it, the input method keeps its letter.
pub(crate) struct Forgetting(pub(crate) fn(&Window));

impl Global for Forgetting {}

pub(crate) fn install(cx: &mut App) {
    if let Err(error) = dotori_native::hand_keys_to_input_method() {
        eprintln!("dotori: the key that switches between Korean and English does nothing: {error}");
    }
    cx.set_global(Forgetting(from_os));
}

/// Has the input method of `window` forget the letter it composes, for a field that keeps the
/// letter as it stands.
pub(crate) fn forget(window: &Window, cx: &App) {
    if let Some(forgetting) = cx.try_global::<Forgetting>() {
        (forgetting.0)(window);
    }
}

fn from_os(window: &Window) {
    // ast-grep-ignore
    // GPUI panics when asked for an X11 window's handle, and only Windows and macOS have the call.
    if !cfg!(any(target_os = "windows", target_os = "macos")) {
        return;
    }
    use raw_window_handle::HasWindowHandle;
    let forgotten = HasWindowHandle::window_handle(window)
        .map_err(|error| error.to_string())
        .and_then(|handle| dotori_native::forget_composition(handle.as_raw()));
    if let Err(error) = forgotten {
        eprintln!("dotori: a letter still being composed may show twice: {error}");
    }
}
