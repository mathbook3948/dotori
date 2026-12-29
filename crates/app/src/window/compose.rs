//! The letter an input method is still composing, such as a Korean syllable: none is left behind
//! in a field the owner left. That field keeps it as it stands, and the input method of Windows may
//! finish the same letter only later, so it is not written again where the owner went.

use gpui::App;
use gpui::Global;
use gpui::Window;

/// How the windows of this app have the input method forget the letter it composes. Without it,
/// as in tests that do not set it, the input method keeps its letter.
pub(crate) struct Forgetting(pub(crate) fn(&Window));

impl Global for Forgetting {}

#[derive(Default)]
struct Kept(Option<String>);

impl Global for Kept {}

pub(crate) fn install(cx: &mut App) {
    cx.set_global(Forgetting(from_os));
    cx.intercept_keystrokes(|_, _, cx| cx.default_global::<Kept>().0 = None)
        .detach();
}

/// Has the input method of `window` forget the letter it composes, for a field that keeps it as
/// `text`.
pub(crate) fn forget(text: String, window: &Window, cx: &mut App) {
    cx.default_global::<Kept>().0 = Some(text);
    if let Some(forgetting) = cx.try_global::<Forgetting>() {
        (forgetting.0)(window);
    }
}

/// Whether `text` from the input method is the letter a field already kept, come late. It comes
/// before the owner's next key, so any key ends the wait for it, as does any text.
pub(crate) fn came_late(text: &str, cx: &mut App) -> bool {
    !text.is_empty() && cx.default_global::<Kept>().0.take().as_deref() == Some(text)
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn from_os(window: &Window) {
    use raw_window_handle::HasWindowHandle;
    let forgotten = HasWindowHandle::window_handle(window)
        .map_err(|error| error.to_string())
        .and_then(|handle| dotori_native::forget_composition(handle.as_raw()));
    if let Err(error) = forgotten {
        eprintln!("dotori: a letter still being composed may show twice: {error}");
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn from_os(_: &Window) {}
