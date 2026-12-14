//! Scrolled parts that glide when a mouse wheel turns. A wheel scrolls in whole lines, and GPUI
//! moves a scrolled part all of a notch's lines at once, so a long list jumps down in steps. Here a
//! notch still lands where GPUI put it, but the part glides there with `motion.wheel`, and a notch
//! that comes while it glides adds to where it is going. A trackpad already scrolls in small steps
//! of pixels, so it is left as it is.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;
use std::time::Instant;

use gpui::App;
use gpui::Bounds;
use gpui::DispatchPhase;
use gpui::Div;
use gpui::ElementId;
use gpui::EntityId;
use gpui::ListState;
use gpui::Pixels;
use gpui::Point;
use gpui::ScrollDelta;
use gpui::ScrollHandle;
use gpui::ScrollWheelEvent;
use gpui::Size;
use gpui::Stateful;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::point;
use gpui::prelude::*;

use crate::window::motion::WHEEL;
use crate::window::motion::seen;
use crate::window::zoom::pt;

/// Where a scrolled part is, in the terms of a scrolled box: the offset runs from zero at the top
/// down to minus the farthest it can go.
pub(crate) trait Scrolled: Clone + 'static {
    fn offset(&self) -> Point<Pixels>;
    fn set_offset(&self, offset: Point<Pixels>);
    fn max_offset(&self) -> Size<Pixels>;
    fn bounds(&self) -> Bounds<Pixels>;
}

impl Scrolled for ScrollHandle {
    fn offset(&self) -> Point<Pixels> {
        ScrollHandle::offset(self)
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        ScrollHandle::set_offset(self, offset);
    }

    fn max_offset(&self) -> Size<Pixels> {
        ScrollHandle::max_offset(self)
    }

    fn bounds(&self) -> Bounds<Pixels> {
        ScrollHandle::bounds(self)
    }
}

impl Scrolled for ListState {
    fn offset(&self) -> Point<Pixels> {
        self.scroll_px_offset_for_scrollbar()
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        self.set_offset_from_scrollbar(point(pt(0.), offset.y.min(pt(0.))));
    }

    fn max_offset(&self) -> Size<Pixels> {
        self.max_offset_for_scrollbar()
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.viewport_bounds()
    }
}

impl<S: Scrolled> Deref for Wheel<S> {
    type Target = S;

    fn deref(&self) -> &S {
        &self.scroll
    }
}

#[derive(Clone, Copy, Debug)]
struct Glide {
    from: Pixels,
    to: Pixels,
    began: Instant,
}

/// A scrolled part and the glide it is in, if any. Clones share both.
#[derive(Clone)]
pub(crate) struct Wheel<S: Scrolled> {
    scroll: S,
    glide: Rc<Cell<Option<Glide>>>,
}

impl Wheel<ScrollHandle> {
    pub(crate) fn new() -> Self {
        Self::over(ScrollHandle::new())
    }
}

impl<S: Scrolled> Wheel<S> {
    pub(crate) fn over(scroll: S) -> Self {
        Self {
            scroll,
            glide: Rc::new(Cell::new(None)),
        }
    }

    /// Whether the part is gliding to where a wheel sent it.
    pub(crate) fn gliding(&self) -> bool {
        self.glide.get().is_some()
    }

    /// Stops a glide where it is, for a move of the part's own that must win, such as following
    /// new text or going to a part a link names.
    pub(crate) fn stop(&self) {
        self.glide.set(None);
    }

    /// An element that draws nothing, watches the wheel over the part and moves a glide on each
    /// frame. A part that is not a [`scroller`], such as a list, puts it beside itself.
    pub(crate) fn watch(&self) -> impl IntoElement + use<S> {
        let wheel = self.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                wheel.advance(window);
                let wheel = wheel.clone();
                let view = window.current_view();
                window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || !matches!(event.delta, ScrollDelta::Lines(_))
                        || !wheel.scroll.bounds().contains(&event.position)
                    {
                        return;
                    }
                    let before = wheel.scroll.offset();
                    let wheel = wheel.clone();
                    window.defer(cx, move |_, cx| wheel.glide_back_from(before, view, cx));
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn glide_back_from(&self, before: Point<Pixels>, view: EntityId, cx: &mut App) {
        let now = self.scroll.offset();
        let moved = now.y - before.y;
        if moved == pt(0.) {
            return;
        }
        let farthest = -self.scroll.max_offset().height;
        let aimed = self.glide.get().map_or(before.y, |glide| glide.to);
        let to = (aimed + moved).clamp(farthest.min(pt(0.)), pt(0.));
        self.scroll.set_offset(point(now.x, before.y));
        self.glide.set(Some(Glide {
            from: before.y,
            to,
            began: Instant::now(),
        }));
        cx.notify(view);
    }

    fn advance(&self, window: &mut Window) {
        let Some(glide) = self.glide.get() else {
            return;
        };
        let elapsed = glide.began.elapsed();
        let moving = WHEEL.moving(elapsed);
        let t = if moving { WHEEL.at(elapsed) } else { 1. };
        seen::moving(WHEEL.name, t);
        let x = self.scroll.offset().x;
        self.scroll
            .set_offset(point(x, glide.from + (glide.to - glide.from) * t));
        window.request_animation_frame();
        if !moving {
            self.glide.set(None);
        }
    }
}

/// The wheels of the scrolled parts a view draws without keeping a handle of its own, by the
/// id of each part. Clones share them.
#[derive(Clone, Default)]
pub(crate) struct Wheels(Rc<RefCell<HashMap<ElementId, Wheel<ScrollHandle>>>>);

impl Wheels {
    /// The scrolled part `id`, gliding with the wheel it had last time it was drawn.
    pub(crate) fn scroller(&self, id: impl Into<ElementId>) -> Stateful<Div> {
        let id = id.into();
        let wheel = self
            .0
            .borrow_mut()
            .entry(id.clone())
            .or_insert_with(Wheel::new)
            .clone();
        scroller(id, &wheel)
    }
}

/// A part that scrolls up and down, gliding when a wheel turns. Every scrolled part is one.
pub(crate) fn scroller(id: impl Into<ElementId>, wheel: &Wheel<ScrollHandle>) -> Stateful<Div> {
    div()
        .id(id)
        .overflow_y_scroll()
        .track_scroll(&wheel.scroll)
        .child(wheel.watch())
}

#[cfg(test)]
#[path = "wheel.test.rs"]
mod tests;
