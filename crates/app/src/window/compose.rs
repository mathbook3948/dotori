//! The letter an input method is still composing, such as a Korean syllable: none is left behind
//! in a field the owner left.

use gpui::App;
use gpui::Global;
use gpui::Window;

/// How the windows of this app have the input method forget the letter it composes. Without it,
/// as in tests that do not set it, the input method keeps its letter.
pub(crate) struct Forgetting(pub(crate) fn(&Window));

impl Global for Forgetting {}

pub(crate) fn install(cx: &mut App) {
    cx.set_global(Forgetting(from_os));
}

/// Has the input method of `window` forget the letter it composes, for a field that keeps the
/// letter as it stands.
pub(crate) fn forget(window: &Window, cx: &App) {
    if std::env::var("TRIAL_FORGET").is_ok_and(|how| how.contains("later")) {
        let handle = window.window_handle();
        cx.spawn(async move |cx| {
            let raw = handle.update(cx, |_, window, _| {
                use raw_window_handle::HasWindowHandle;
                HasWindowHandle::window_handle(window).map(|h| h.as_raw()).ok()
            });
            #[cfg(target_os = "windows")]
            if let Ok(Some(raw)) = raw { let _ = dotori_native::forget_composition(raw); }
        }).detach();
        return;
    }
    if let Some(forgetting) = cx.try_global::<Forgetting>() {
        (forgetting.0)(window);
    }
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
