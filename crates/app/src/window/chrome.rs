//! The frame dotori draws for its own windows where the OS lets it: a quiet strip at the top that
//! moves the window, its buttons, and edges that resize it.

use gpui::AnyElement;
use gpui::CursorStyle;
use gpui::Decorations;
use gpui::Div;
use gpui::Edges;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::ResizeEdge;
use gpui::SharedString;
use gpui::Size;
use gpui::Tiling;
use gpui::Window;
use gpui::WindowControlArea;
use gpui::div;
use gpui::point;
use gpui::prelude::*;

use crate::window::focus::TabStopExt;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::ICON_BUTTON_SIDE;
use crate::window::parts::MAXIMIZE_ICON;
use crate::window::parts::MINIMIZE_ICON;
use crate::window::parts::RESTORE_ICON;
use crate::window::parts::icon_button;
use crate::window::theme::Theme;
use crate::window::zoom::pt;
use crate::words::words;

const RESIZE_MARGIN: f32 = 6.;
const MAC: bool = cfg!(target_os = "macos");
const BUTTON_INSET: f32 = 8.;
const STRIP_RESIZE_EDGE: f32 = if MAC { 0. } else { RESIZE_MARGIN };
const TOP_LEFT: f32 = if MAC { 80. } else { BUTTON_INSET };
const LEADING_GAP: f32 = 12.;
const BUTTON_GAP: f32 = 8.;
/// The height of the strip at the top of a window, with its buttons as far from the window's top
/// as from its side.
pub(crate) const TOP_HEIGHT: f32 =
    STRIP_RESIZE_EDGE + 2. * (BUTTON_INSET - STRIP_RESIZE_EDGE) + ICON_BUTTON_SIDE;
const MAC_SYSTEM_BUTTON_HEIGHT: f32 = 14.;
const TRAFFIC_LIGHTS_LEFT: f32 = 16.;

/// Where macOS draws its close, minimize and zoom buttons: on the center line of the strip's
/// buttons. The strip grows with the windows' zoom and the system's buttons keep their own size,
/// so only the strip's height is in points.
pub(crate) fn traffic_lights() -> Point<Pixels> {
    point(
        pt(TRAFFIC_LIGHTS_LEFT),
        (pt(TOP_HEIGHT) - Pixels::from(MAC_SYSTEM_BUTTON_HEIGHT)) / 2.,
    )
}

/// How the OS frames a window: whether dotori draws the frame itself, and which edges sit
/// against the screen or another window.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    drawn: bool,
    tiling: Tiling,
    maximized: bool,
    bare: bool,
    leading: bool,
}

impl Frame {
    /// The frame `window` has now.
    pub(crate) fn of(window: &Window) -> Self {
        let maximized = window.is_maximized();
        match window.window_decorations() {
            Decorations::Client { tiling } => Self {
                drawn: true,
                tiling,
                maximized,
                bare: false,
                leading: false,
            },
            Decorations::Server => Self {
                drawn: false,
                tiling: Tiling::default(),
                maximized,
                bare: false,
                leading: false,
            },
        }
    }

    /// The same frame with no buttons in its strip, as while dotori starts: the strip still
    /// moves the window.
    pub(crate) fn bare(self) -> Self {
        Self { bare: true, ..self }
    }

    /// The same frame with the strip's button right after the system's buttons on every OS, as
    /// the chat window's menu, which opens a drawer from the left.
    pub(crate) fn leading(self) -> Self {
        Self {
            leading: true,
            ..self
        }
    }

    /// Lets the window be resized from its edges when dotori draws the frame. The edges lie over
    /// everything already in `root`, with the corners last, so nothing drawn over the window,
    /// such as a scrim, takes a press on them first. Call it once `root` holds all it shows.
    pub(crate) fn resizable(self, root: Div) -> Div {
        let tiling = self.tiling;
        let open = self.drawn && !self.maximized;
        let edge = |side: Div, free: bool, cursor: CursorStyle| {
            (open && free).then(|| {
                side.absolute().occlude().cursor(cursor).on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, cx| {
                        if let Some(edge) =
                            resize_edge(event.position, window.viewport_size(), tiling)
                        {
                            window.start_window_resize(edge);
                            cx.stop_propagation();
                        }
                    },
                )
            })
        };
        let margin = pt(RESIZE_MARGIN);
        root.relative()
            .children(edge(
                div().top_0().left_0().right_0().h(margin),
                !tiling.top,
                CursorStyle::ResizeUpDown,
            ))
            .children(edge(
                div().bottom_0().left_0().right_0().h(margin),
                !tiling.bottom,
                CursorStyle::ResizeUpDown,
            ))
            .children(edge(
                div().top_0().bottom_0().left_0().w(margin),
                !tiling.left,
                CursorStyle::ResizeLeftRight,
            ))
            .children(edge(
                div().top_0().bottom_0().right_0().w(margin),
                !tiling.right,
                CursorStyle::ResizeLeftRight,
            ))
            .children(edge(
                div().top_0().left_0().size(margin),
                !tiling.top && !tiling.left,
                CursorStyle::ResizeUpLeftDownRight,
            ))
            .children(edge(
                div().bottom_0().right_0().size(margin),
                !tiling.bottom && !tiling.right,
                CursorStyle::ResizeUpLeftDownRight,
            ))
            .children(edge(
                div().top_0().right_0().size(margin),
                !tiling.top && !tiling.right,
                CursorStyle::ResizeUpRightDownLeft,
            ))
            .children(edge(
                div().bottom_0().left_0().size(margin),
                !tiling.bottom && !tiling.left,
                CursorStyle::ResizeUpRightDownLeft,
            ))
    }

    /// The strip at the top of a window: `button` after the system's buttons, `middle` taking the
    /// rest, and the window buttons on the right. On macOS `button` sits on the right instead,
    /// clear of the system's buttons on the left, unless the frame is `leading`. Dragging the strip moves the window, and a
    /// double click fills the screen with it or brings it back. On Windows the system does both
    /// from the hit test, and only while no one in the window takes the press, so the strip leaves
    /// its presses alone there and nothing behind it takes them, which also keeps what scrolls
    /// under it out of reach. Its edges stay open for resizing.
    ///
    /// What the strip moves the window with and its buttons take presses right up to the window's
    /// top and side edges, wherever those don't resize it, as a window that fills the screen: a
    /// press thrown into the screen's top right corner lands on the close button.
    pub(crate) fn strip(
        self,
        theme: &Theme,
        button: impl IntoElement,
        middle: impl IntoElement,
    ) -> Div {
        let (drawn, tiling, maximized) = (self.drawn, self.tiling, self.maximized);
        let (before, after) = if MAC && !self.leading {
            (None, Some(button))
        } else {
            (Some(button), None)
        };
        let band = self.system_resize_band();
        let buttons = if self.bare {
            Vec::new()
        } else {
            window_buttons(theme, drawn, maximized, band)
        };
        div()
            .flex_none()
            .h(pt(TOP_HEIGHT))
            .block_mouse_except_scroll()
            .flex()
            .child(
                div()
                    .id("top")
                    .flex_1()
                    .min_w_0()
                    .mt(band)
                    .pt(pt(STRIP_RESIZE_EDGE) - band)
                    .pl(pt(
                        TOP_LEFT + if MAC && self.leading { LEADING_GAP } else { 0. }
                    ))
                    .when(buttons.is_empty(), |top| top.pr(pt(BUTTON_INSET)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .window_control_area(WindowControlArea::Drag)
                    .when(!cfg!(target_os = "windows"), |top| {
                        top.on_mouse_down(
                            MouseButton::Left,
                            move |event: &MouseDownEvent, window, cx| {
                                if event.click_count > 1 {
                                    window.zoom_window();
                                    cx.stop_propagation();
                                    return;
                                }
                                let at = (event.position, window.viewport_size());
                                if drawn && (maximized || resize_edge(at.0, at.1, tiling).is_none())
                                {
                                    window.start_window_move();
                                }
                            },
                        )
                    })
                    .children(before)
                    .child(div().flex_1().min_w_0().child(middle))
                    .children(after),
            )
            .children(buttons)
    }

    fn system_resize_band(self) -> Pixels {
        if cfg!(target_os = "windows") && !self.maximized {
            pt(RESIZE_MARGIN)
        } else {
            Pixels::ZERO
        }
    }
}

fn window_buttons(theme: &Theme, drawn: bool, maximized: bool, band: Pixels) -> Vec<AnyElement> {
    let said = &words().common;
    let buttons = [
        (
            "minimize",
            MINIMIZE_ICON,
            said.minimize,
            WindowControlArea::Min,
        ),
        if maximized {
            (
                "maximize",
                RESTORE_ICON,
                said.restore,
                WindowControlArea::Max,
            )
        } else {
            (
                "maximize",
                MAXIMIZE_ICON,
                said.maximize,
                WindowControlArea::Max,
            )
        },
        ("close", CLOSE_ICON, said.close, WindowControlArea::Close),
    ];
    let native = cfg!(target_os = "windows");
    if !native && !drawn {
        return Vec::new();
    }
    let last = buttons.len() - 1;
    let half = pt(BUTTON_GAP / 2.);
    buttons
        .into_iter()
        .enumerate()
        .map(|(at, (id, icon, name, area))| {
            let left = if at == 0 { pt(BUTTON_GAP) } else { half };
            let right = if at == last { pt(BUTTON_INSET) } else { half };
            let group = SharedString::new_static(id);
            let reach = format!("{id}-reach");
            let cell = div()
                .id(SharedString::new(reach.clone()))
                .debug_selector(move || reach.clone())
                .group(group.clone())
                .flex_none()
                .mt(band)
                .pt(pt(STRIP_RESIZE_EDGE) - band)
                .pl(left)
                .pr(right)
                .flex()
                .items_center()
                .cursor_pointer()
                .child(
                    icon_button(id, icon, name, theme)
                        .group_hover(group, |button| button.bg(theme.bubble)),
                );
            if native {
                return cell.window_control_area(area).into_any_element();
            }
            let room = pt(TOP_HEIGHT - STRIP_RESIZE_EDGE - ICON_BUTTON_SIDE) / 2.;
            cell.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .in_tab_order_inset(
                    theme,
                    Edges {
                        top: pt(STRIP_RESIZE_EDGE) - band + room,
                        right,
                        bottom: room,
                        left,
                    },
                )
                .on_click(move |_, window, _| match area {
                    WindowControlArea::Min => window.minimize_window(),
                    WindowControlArea::Max => window.zoom_window(),
                    _ => window.remove_window(),
                })
                .into_any_element()
        })
        .collect()
}

fn resize_edge(at: Point<Pixels>, size: Size<Pixels>, tiling: Tiling) -> Option<ResizeEdge> {
    let near = pt(RESIZE_MARGIN);
    let left = !tiling.left && at.x < near;
    let right = !tiling.right && at.x > size.width - near;
    let top = !tiling.top && at.y < near;
    let bottom = !tiling.bottom && at.y > size.height - near;
    match (top, bottom, left, right) {
        (true, _, true, _) => Some(ResizeEdge::TopLeft),
        (true, _, _, true) => Some(ResizeEdge::TopRight),
        (_, true, true, _) => Some(ResizeEdge::BottomLeft),
        (_, true, _, true) => Some(ResizeEdge::BottomRight),
        (true, _, _, _) => Some(ResizeEdge::Top),
        (_, true, _, _) => Some(ResizeEdge::Bottom),
        (_, _, true, _) => Some(ResizeEdge::Left),
        (_, _, _, true) => Some(ResizeEdge::Right),
        _ => None,
    }
}

#[cfg(test)]
#[path = "chrome.test.rs"]
mod tests;
