//! The camera and the pointer: fitting and zooming, dragging nodes or the background, the
//! wheel, and the zoom buttons.

use gpui::Bounds;
use gpui::Context;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::ScrollWheelEvent;
use gpui::Window;
use gpui::div;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::size;

use crate::window::focus::TabStopExt;
use crate::window::icons::FIT_ICON;
use crate::window::icons::MINUS_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::map_layout::CLEAR_FROM;
use crate::window::map_layout::Spot;
use crate::window::parts::icon_button;
use crate::window::theme::Theme;
use crate::words::words;

use super::Camera;
use super::Drag;
use super::FIT_MARGIN;
use super::MapView;

const MOST_SCALE: f32 = 3.;
const ZOOM_STEP: f32 = 1.25;
const CLICK_SLACK: f32 = 4.;
const DRAG_FROM: f32 = 4.;

fn wheel_zoom(rise: f32) -> f32 {
    (rise / 240.).exp()
}

impl MapView {
    pub(super) fn keep_chosen_in_view(&mut self) {
        let Some(chosen) = self.chosen else {
            return;
        };
        if self.layout.len() != self.nodes.len() {
            return;
        }
        let spot = self.layout.at(chosen);
        let at = self.place(spot);
        let inner = Bounds::new(
            self.bounds.origin + point(px(FIT_MARGIN), px(FIT_MARGIN)),
            size(
                (self.bounds.size.width - px(2. * FIT_MARGIN)).max(px(1.)),
                (self.bounds.size.height - px(2. * FIT_MARGIN)).max(px(1.)),
            ),
        );
        if !inner.contains(&at) {
            self.camera.middle = spot;
        }
    }

    fn whole(&self) -> Option<Camera> {
        if self.layout.len() != self.nodes.len() {
            return None;
        }
        let (low, high) = self.layout.extent()?;
        let room = |length: Pixels| (f32::from(length) - 2. * f32::from(px(FIT_MARGIN))).max(1.);
        let wide = (high.x - low.x).max(1.);
        let tall = (high.y - low.y).max(1.);
        let scale = (room(self.bounds.size.width) / wide).min(room(self.bounds.size.height) / tall)
            / f32::from(px(1.));
        Some(Camera {
            middle: Spot::new((low.x + high.x) / 2., (low.y + high.y) / 2.),
            scale: scale.min(1.),
        })
    }

    pub(super) fn fit(&mut self) {
        self.steered = false;
        if let Some(whole) = self.whole() {
            self.camera = whole;
        }
    }

    fn zoom_by(&mut self, factor: f32, around: Point<Pixels>) {
        self.following = false;
        self.steered = true;
        let least = self
            .whole()
            .map_or(CLEAR_FROM, |whole| whole.scale.min(CLEAR_FROM));
        let before = self.spot(around);
        self.camera.scale = (self.camera.scale * factor).clamp(least, MOST_SCALE);
        let after = self.spot(around);
        self.camera.middle.x += before.x - after.x;
        self.camera.middle.y += before.y - after.y;
    }

    pub(super) fn unit(&self) -> f32 {
        f32::from(px(1.)) * self.camera.scale
    }

    fn spot(&self, at: Point<Pixels>) -> Spot {
        let middle = self.bounds.center();
        let unit = self.unit();
        Spot::new(
            self.camera.middle.x + f32::from(at.x - middle.x) / unit,
            self.camera.middle.y + f32::from(at.y - middle.y) / unit,
        )
    }

    pub(super) fn place(&self, spot: Spot) -> Point<Pixels> {
        let middle = self.bounds.center();
        let unit = self.unit();
        point(
            middle.x + px((spot.x - self.camera.middle.x) * unit),
            middle.y + px((spot.y - self.camera.middle.y) * unit),
        )
    }

    fn node_at(&self, at: Point<Pixels>) -> Option<usize> {
        if self.layout.len() != self.nodes.len() {
            return None;
        }
        self.layout.body_at(
            self.spot(at),
            CLICK_SLACK / self.camera.scale,
            self.camera.scale,
        )
    }

    pub(super) fn down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.following = false;
        let node = self.node_at(event.position);
        if event.click_count == 2
            && let Some(node) = node
        {
            self.expand(node, cx);
            self.drag = None;
            return;
        }
        self.drag = Some(match node {
            Some(node) => Drag::Node {
                node,
                from: event.position,
                last: event.position,
                moved: false,
            },
            None => Drag::Ground {
                from: event.position,
                last: event.position,
                moved: false,
            },
        });
    }

    pub(super) fn moved(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pressed = event.pressed_button == Some(MouseButton::Left);
        let away = |from: Point<Pixels>| {
            let gone = event.position - from;
            f32::from(gone.x).hypot(f32::from(gone.y)) > DRAG_FROM
        };
        match self.drag {
            Some(Drag::Node {
                moved: false, from, ..
            }) if pressed && !away(from) => {}
            Some(Drag::Ground {
                moved: false, from, ..
            }) if pressed && !away(from) => {}
            Some(Drag::Node {
                node, from, last, ..
            }) if pressed => {
                self.drag = Some(Drag::Node {
                    node,
                    from,
                    last: event.position,
                    moved: true,
                });
                if node != 0 && self.layout.len() == self.nodes.len() {
                    let (spot, at) = (self.spot(event.position), self.spot(last));
                    let homes = self.homes();
                    let along: Vec<usize> = (0..self.nodes.len())
                        .filter(|n| homes[*n] == Some(node))
                        .collect();
                    self.layout
                        .shift(node, spot.x - at.x, spot.y - at.y, &along);
                }
                cx.notify();
            }
            Some(Drag::Ground { from, last, .. }) if pressed => {
                let delta = event.position - last;
                self.drag = Some(Drag::Ground {
                    from,
                    last: event.position,
                    moved: true,
                });
                let unit = self.unit();
                self.camera.middle.x -= f32::from(delta.x) / unit;
                self.camera.middle.y -= f32::from(delta.y) / unit;
                self.steered = true;
                cx.notify();
            }
            _ => {
                let hovered = self.node_at(event.position);
                if hovered != self.hovered {
                    self.hovered = hovered;
                    window.refresh();
                }
            }
        }
    }

    pub(super) fn up(&mut self, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Node {
                node, moved: false, ..
            }) => self.choose(Some(node), cx),
            Some(Drag::Ground { moved: false, .. }) => self.choose(None, cx),
            _ => {}
        }
    }

    pub(super) fn wheel(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        self.following = false;
        let delta = event.delta.pixel_delta(px(20.));
        if event.modifiers.secondary() || event.modifiers.control {
            self.zoom_by(wheel_zoom(f32::from(delta.y)), event.position);
        } else {
            let unit = self.unit();
            self.camera.middle.x -= f32::from(delta.x) / unit;
            self.camera.middle.y -= f32::from(delta.y) / unit;
            self.steered = true;
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn zoom_buttons(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let said = &words().memory;
        let common = &words().common;
        div()
            .absolute()
            .right(px(16.))
            .bottom(px(16.))
            .flex()
            .flex_col()
            .gap_0p5()
            .p_1()
            .rounded_lg()
            .bg(theme.surface)
            .shadow_sm()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                icon_button("map-zoom-in", PLUS_ICON, common.zoom_in, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        let middle = view.bounds.center();
                        view.zoom_by(ZOOM_STEP, middle);
                        cx.notify();
                    })),
            )
            .child(
                icon_button("map-zoom-out", MINUS_ICON, common.zoom_out, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        let middle = view.bounds.center();
                        view.zoom_by(1. / ZOOM_STEP, middle);
                        cx.notify();
                    })),
            )
            .child(
                icon_button("map-fit", FIT_ICON, said.fit, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.following = true;
                        cx.notify();
                    })),
            )
    }
}
