//! Moving the keyboard focus with Tab and Shift+Tab. Each moves through a window's tab stops in
//! the order they are drawn: every text field, and everything that takes a click, which
//! [`TabStopExt::in_tab_order`] marks. Something that takes the keys for itself, such as the
//! browser screen while the owner drives it, stops the key before it gets here. A control shows
//! a ring only while the keys brought the focus to it in that window, so a click leaves none,
//! and only while it holds the focus itself. A ring is drawn inside a focused element, so what
//! holds the focus around controls, such as the drawer or a window's root, would ring them all;
//! it is no tab stop, and only a focused tab stop shows its ring.
//! Which window the keys last moved in is kept on the thread that draws, as GPUI keeps its app.

use std::cell::Cell;

use gpui::AbsoluteLength;
use gpui::App;
use gpui::BorderStyle;
use gpui::Corners;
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
use gpui::px;
use gpui::quad;

use crate::window::theme::Theme;
use crate::window::tokens::MD_RADIUS;
use crate::window::tokens::RING;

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

fn rings(window: &Window, cx: &App) -> bool {
    keyed(window) && window.focused(cx).is_some_and(|focused| focused.tab_stop)
}

#[cfg(test)]
thread_local! {
    static RUNG: Cell<usize> = const { Cell::new(0) };
}

fn way(stroke: &Keystroke) -> Option<fn(&mut Window, &mut App)> {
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

fn within(holder: &FocusHandle, go: fn(&mut Window, &mut App), window: &mut Window, cx: &mut App) {
    let start = window.focused(cx);
    let mut first = None;
    loop {
        go(window, cx);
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
        Some(start) => window.focus(&start, cx),
        None => window.focus(holder, cx),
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
            go(window, cx);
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
pub(crate) trait TabStopExt: InteractiveElement + ParentElement + Styled + Sized {
    /// Puts the control in the tab order, ringed in `primary` while the keys brought the focus
    /// to it in this window. The ring lies just inside the control's edge and follows its
    /// corners, `rounded.md` ones when it has none, so it takes no room, nothing moves when it
    /// shows, and whatever clips the control, such as the edge of a part that scrolls, clips
    /// the ring with it and never the ring alone. Give the control its corners before this.
    /// The control needs an id.
    fn in_tab_order(self, theme: &Theme) -> Self {
        self.in_tab_order_inset(theme, Edges::default())
    }

    /// Puts the control in the tab order like [`TabStopExt::in_tab_order`], with the ring
    /// `inset` in from the control's edges: just inside what it draws, when it takes presses on
    /// room around that, such as a window button that reaches the window's edge.
    fn in_tab_order_inset(mut self, theme: &Theme, inset: Edges<Pixels>) -> Self {
        let color = theme.primary;
        let set = self.style().corner_radii.clone();
        let or_md = |corner: Option<AbsoluteLength>| corner.unwrap_or(px(MD_RADIUS).into());
        let corners = Corners {
            top_left: or_md(set.top_left),
            top_right: or_md(set.top_right),
            bottom_right: or_md(set.bottom_right),
            bottom_left: or_md(set.bottom_left),
        };
        self.tab_index(0).child(
            div()
                .id("tab-ring")
                .debug_selector(|| String::from("tab-ring"))
                .focusable()
                .absolute()
                .top(inset.top)
                .right(inset.right)
                .bottom(inset.bottom)
                .left(inset.left)
                .invisible()
                .in_focus(|ring| ring.visible())
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, (), window, cx| {
                            if rings(window, cx) {
                                #[cfg(test)]
                                RUNG.with(|rung| rung.set(rung.get() + 1));
                                window.paint_quad(quad(
                                    bounds,
                                    corners
                                        .to_pixels(window.rem_size())
                                        .clamp_radii_for_quad_size(bounds.size),
                                    gpui::transparent_black(),
                                    px(RING),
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

impl<E: InteractiveElement + ParentElement + Styled> TabStopExt for E {}
