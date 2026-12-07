//! Moving the keyboard focus with Tab and Shift+Tab. Each moves through a window's tab stops in
//! the order they are drawn: every text field, and every control marked with
//! [`TabStopExt::in_tab_order`]. Something that takes the keys for itself, such as the browser screen
//! while the owner drives it, stops the key before it gets here. A control shows a ring only
//! while the keys brought the focus to it, so a click leaves none.

use gpui::App;
use gpui::FocusHandle;
use gpui::Global;
use gpui::InteractiveElement;
use gpui::KeyDownEvent;
use gpui::Rgba;
use gpui::Styled;
use gpui::Window;
use gpui::prelude::*;
use gpui::px;

use crate::window::theme::Theme;
use crate::window::tokens::RING;

#[cfg(test)]
#[path = "focus.test.rs"]
mod tests;

#[derive(Default)]
struct ByKeys(bool);

impl Global for ByKeys {}

fn keyed(cx: &App) -> bool {
    cx.try_global::<ByKeys>().is_some_and(|by| by.0)
}

fn way(event: &KeyDownEvent) -> Option<fn(&mut Window)> {
    let stroke = &event.keystroke;
    let held = stroke.modifiers;
    if stroke.key != "tab" || held.control || held.alt || held.platform || held.function {
        return None;
    }
    Some(if held.shift {
        Window::focus_prev
    } else {
        Window::focus_next
    })
}

fn within(holder: &FocusHandle, go: fn(&mut Window), window: &mut Window, cx: &App) {
    let start = window.focused(cx);
    let mut first = None;
    loop {
        go(window);
        if holder.contains_focused(window, cx) {
            return;
        }
        let now = window.focused(cx);
        if first.is_none() {
            first = Some(now);
        } else if first.as_ref() == Some(&now) {
            break;
        }
    }
    match start {
        Some(start) => window.focus(&start),
        None => window.focus(holder),
    }
}

/// How an element takes part in moving the focus by keys.
pub(crate) trait FocusExt: InteractiveElement + Sized {
    /// Lets Tab and Shift+Tab move the focus through the whole window. It goes on a window's
    /// root, so every field and form in the window gets it.
    fn tabs_through(self) -> Self {
        self.on_key_down(|event, window, cx| {
            if let Some(go) = way(event) {
                cx.set_global(ByKeys(true));
                go(window);
                cx.stop_propagation();
            }
        })
        .capture_any_mouse_down(|_, window, cx| {
            if keyed(cx) {
                cx.set_global(ByKeys(false));
                window.refresh();
            }
        })
    }

    /// Keeps Tab and Shift+Tab inside the element `holder` tracks, such as a modal that waits
    /// for an answer, so the focus never slips to what is under it.
    fn holds_tabs(self, holder: &FocusHandle) -> Self {
        let holder = holder.clone();
        self.on_key_down(move |event, window, cx| {
            if let Some(go) = way(event) {
                cx.set_global(ByKeys(true));
                within(&holder, go, window, cx);
                cx.stop_propagation();
            }
        })
    }
}

impl<E: InteractiveElement> FocusExt for E {}

/// How a tab stop shows that the keys brought the focus to it: a `primary` ring, or nothing
/// when the focus came by a click. Taken once per render, from [`ring`].
#[derive(Clone, Copy)]
pub(crate) struct Ring(Option<Rgba>);

/// The ring tab stops show in this render.
pub(crate) fn ring(theme: &Theme, cx: &App) -> Ring {
    Ring(keyed(cx).then_some(theme.primary))
}

/// A control the owner can reach with Tab and press with Enter or Space.
pub(crate) trait TabStopExt: InteractiveElement + FluentBuilder + Sized {
    /// Puts the control in the tab order, ringed in `ring` while it has the focus. The ring
    /// sits just outside the control and takes no room, so nothing moves when it shows. The
    /// control needs an id and keeps no margin of its own.
    fn in_tab_order(self, ring: Ring) -> Self {
        self.tab_index(0).when_some(ring.0, |control, color| {
            control.focus(move |style| style.border(px(RING)).border_color(color).m(px(-RING)))
        })
    }
}

impl<E: InteractiveElement + FluentBuilder> TabStopExt for E {}
