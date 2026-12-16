//! Moving the keyboard focus with Tab and Shift+Tab. Each moves through a window's tab stops in
//! the order they are drawn: every text field, and everything that takes a click, which
//! [`TabStopExt::in_tab_order`] marks. Something that takes the keys for itself, such as the
//! browser screen while the owner drives it, stops the key before it gets here. A control shows
//! a ring only while the keys brought the focus to it in that window, so a click leaves none.
//! Which window the keys last moved in is kept on the thread that draws, as GPUI keeps its app.

use std::cell::Cell;

use gpui::App;
use gpui::BorderStyle;
use gpui::Edges;
use gpui::FocusHandle;
use gpui::InteractiveElement;
use gpui::Keystroke;
use gpui::ParentElement;
use gpui::Pixels;
use gpui::Styled;
use gpui::Window;
use gpui::WindowId;
use gpui::canvas;
use gpui::div;
use gpui::prelude::*;
use gpui::quad;

use crate::window::theme::Theme;
use crate::window::tokens::RING;
use crate::window::tokens::RING_RADIUS;
use crate::window::zoom::pt;

#[cfg(test)]
#[path = "focus.test.rs"]
mod tests;

thread_local! {
    static BY_KEYS: Cell<Option<WindowId>> = const { Cell::new(None) };
}

fn keyed(window: &Window) -> bool {
    BY_KEYS.with(Cell::get) == Some(window.window_handle().window_id())
}

fn set_keyed(window: &Window, by_keys: bool) {
    let id = window.window_handle().window_id();
    BY_KEYS.with(|keyed| {
        if by_keys {
            keyed.set(Some(id));
        } else if keyed.get() == Some(id) {
            keyed.set(None);
        }
    });
}

fn way(stroke: &Keystroke) -> Option<fn(&mut Window)> {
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

/// Lets Tab and Shift+Tab move the focus in every window of the app. A key reaches this only
/// when nothing on its way, such as a modal or the browser screen, took it, and it reaches it
/// even while nothing in the window has the focus.
pub(crate) fn install(cx: &mut App) {
    cx.observe_keystrokes(|event, window, cx| {
        let Some(go) = way(&event.keystroke) else {
            return;
        };
        if event.action.is_none() {
            set_keyed(window, true);
            go(window);
            cx.stop_propagation();
        }
    })
    .detach();
}

/// How an element takes part in moving the focus by keys.
pub(crate) trait FocusExt: InteractiveElement + Sized {
    /// Marks a window's root, where a click anywhere puts the keyboard ring away.
    fn keyboard_root(self) -> Self {
        self.capture_any_mouse_down(|_, window, _| {
            if keyed(window) {
                set_keyed(window, false);
                window.refresh();
            }
        })
    }

    /// Keeps Tab and Shift+Tab inside the element `holder` tracks, such as a modal that waits
    /// for an answer, so the focus never slips to what is under it.
    fn holds_tabs(self, holder: &FocusHandle) -> Self {
        let holder = holder.clone();
        self.on_key_down(move |event, window, cx| {
            if let Some(go) = way(&event.keystroke) {
                set_keyed(window, true);
                within(&holder, go, window, cx);
                cx.stop_propagation();
            }
        })
    }
}

impl<E: InteractiveElement> FocusExt for E {}

/// A control the owner can reach with Tab and press with Enter or Space. Everything in a window
/// that takes a click is one: a guard holds every `on_click` in the windows to it.
pub(crate) trait TabStopExt: InteractiveElement + ParentElement + Sized {
    /// Puts the control in the tab order, ringed in `primary` while the keys brought the focus
    /// to it in this window. The ring is drawn over the control's edge and takes no room, so
    /// nothing moves when it shows. The control needs an id.
    fn in_tab_order(self, theme: &Theme) -> Self {
        self.in_tab_order_inset(theme, Edges::default())
    }

    /// Puts the control in the tab order like [`TabStopExt::in_tab_order`], with the ring drawn
    /// `inset` in from the control's edges: around what it draws, when it takes presses on room
    /// around that, such as a window button that reaches the window's edge.
    fn in_tab_order_inset(self, theme: &Theme, inset: Edges<Pixels>) -> Self {
        let color = theme.primary;
        let out = pt(RING);
        self.tab_index(0).child(
            div()
                .id("tab-ring")
                .focusable()
                .absolute()
                .top(inset.top - out)
                .right(inset.right - out)
                .bottom(inset.bottom - out)
                .left(inset.left - out)
                .invisible()
                .in_focus(|ring| ring.visible())
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, (), window, _| {
                            if keyed(window) {
                                window.paint_quad(quad(
                                    bounds,
                                    pt(RING_RADIUS),
                                    gpui::transparent_black(),
                                    pt(RING),
                                    color,
                                    BorderStyle::Solid,
                                ));
                            }
                        },
                    )
                    .size_full(),
                ),
        )
    }
}

impl<E: InteractiveElement + ParentElement> TabStopExt for E {}
