//! Scrolled parts that glide when a mouse wheel turns. A wheel scrolls in whole lines, and GPUI
//! moves a scrolled part all of a notch's lines at once, so a long list jumps down in steps. Here a
//! notch still moves the part its lines, but the part glides them with `motion.wheel`, and a notch
//! that comes while it glides adds to how far it is going. A trackpad already scrolls in small steps
//! of pixels, so it is left as it is.
//!
//! A glide keeps the distance it still has to go, never a place to go to. A list measures its items
//! only as they come near the view, so the offset of one place grows while the part glides over
//! items measured for the first time, and a glide aimed at an offset would land somewhere else.
//!
//! GPUI lets a part scroll as far as the farthest of its children reaches, and rounds each child to
//! the screen's pixels on its own. The bar is drawn by a child of no size that comes after the
//! others, so it lies over them. Left where it falls, below the last child, it could round a pixel
//! lower than that child and let a part whose children fit scroll by part of a pixel and show a
//! bar, so it is pinned where the first child starts. GPUI also adds a part's padding unrounded, so
//! children that fit can still reach past it by less than a pixel: a part scrolls only once its
//! children reach past it by [`ROUNDING_SLACK`] or more.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Deref;
use std::rc::Rc;
use std::time::Instant;

use gpui::Along;
use gpui::AnyElement;
use gpui::App;
use gpui::AvailableSpace;
use gpui::Axis;
use gpui::Bounds;
use gpui::DispatchPhase;
use gpui::Div;
use gpui::Element;
use gpui::ElementId;
use gpui::EntityId;
use gpui::GlobalElementId;
use gpui::Hitbox;
use gpui::HitboxBehavior;
use gpui::InspectorElementId;
use gpui::Interactivity;
use gpui::LayoutId;
use gpui::ListOffset;
use gpui::ListState;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::ScrollDelta;
use gpui::ScrollEvent;
use gpui::ScrollHandle;
use gpui::Stateful;
use gpui::Style;
use gpui::StyleRefinement;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::fill;
use gpui::point;
use gpui::prelude::*;
use gpui::size;

use crate::window::motion::WHEEL;
use crate::window::motion::now;
use crate::window::motion::seen;
use crate::window::theme::Theme;
use crate::window::tokens::BAR_LEAST;
use crate::window::tokens::BAR_WIDTH;
use gpui::px;

const BAR_INSET: f32 = 4.;
/// How much of a part's far edge its bar runs in. A part whose children reach that edge leaves them
/// this much room there whether or not they overflow, so the bar neither covers nor moves them.
pub(crate) const BAR_TRACK: f32 = 14.;
pub(crate) const ROUNDING_SLACK: Pixels = px(1.);
const SMALLEST_STEP: Pixels = px(1.);

/// Where a scrolled part is, in the terms of a scrolled box: the offset runs from zero at the start
/// of its axis, its top or its left, to minus the farthest it can go.
pub(crate) trait Scrolled: Clone + 'static {
    /// The way the part scrolls.
    const AXIS: Axis;

    fn offset(&self) -> Point<Pixels>;
    fn bounds(&self) -> Bounds<Pixels>;

    /// Moves the part `by` toward its start, or away from it when negative, as far as the part
    /// knows it reaches, and gives how far it moved.
    fn scroll_by(&self, by: Pixels) -> Pixels;

    /// Where the view starts in the whole part and how much of it the view shows, each a share
    /// of the whole from 0 to 1, or nothing while the whole part fits in the view.
    fn span(&self) -> Option<(f32, f32)>;

    /// Moves the part so the view starts `at` that share of the whole.
    fn go_to(&self, at: f32);
}

/// A scrolled box that goes from side to side.
#[derive(Clone)]
pub(crate) struct Sideways(ScrollHandle);

fn reach(handle: &ScrollHandle, axis: Axis) -> Pixels {
    let farthest = handle.max_offset().along(axis);
    if farthest < ROUNDING_SLACK {
        px(0.)
    } else {
        farthest
    }
}

fn move_box(handle: &ScrollHandle, axis: Axis, by: Pixels) -> Pixels {
    let before = handle.offset();
    let after = before.apply_along(axis, |at| (at + by).clamp(-reach(handle, axis), px(0.)));
    handle.set_offset(after);
    after.along(axis) - before.along(axis)
}

fn box_span(handle: &ScrollHandle, axis: Axis) -> Option<(f32, f32)> {
    let shown = handle.bounds().size.along(axis);
    let whole = reach(handle, axis) + shown;
    (whole > shown && shown > px(0.)).then(|| {
        let start = -handle.offset().along(axis) / whole;
        (start, shown / whole)
    })
}

fn send_box(handle: &ScrollHandle, axis: Axis, at: f32) {
    let shown = handle.bounds().size.along(axis);
    let farthest = reach(handle, axis);
    let to = ((farthest + shown) * at).clamp(px(0.), farthest);
    handle.set_offset(handle.offset().apply_along(axis, |_| -to));
}

impl Scrolled for ScrollHandle {
    const AXIS: Axis = Axis::Vertical;

    fn offset(&self) -> Point<Pixels> {
        ScrollHandle::offset(self)
    }

    fn bounds(&self) -> Bounds<Pixels> {
        ScrollHandle::bounds(self)
    }

    fn scroll_by(&self, by: Pixels) -> Pixels {
        move_box(self, Self::AXIS, by)
    }

    fn span(&self) -> Option<(f32, f32)> {
        box_span(self, Self::AXIS)
    }

    fn go_to(&self, at: f32) {
        send_box(self, Self::AXIS, at);
    }
}

impl Scrolled for Sideways {
    const AXIS: Axis = Axis::Horizontal;

    fn offset(&self) -> Point<Pixels> {
        self.0.offset()
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.0.bounds()
    }

    fn scroll_by(&self, by: Pixels) -> Pixels {
        move_box(&self.0, Self::AXIS, by)
    }

    fn span(&self) -> Option<(f32, f32)> {
        box_span(&self.0, Self::AXIS)
    }

    fn go_to(&self, at: f32) {
        send_box(&self.0, Self::AXIS, at);
    }
}

impl Scrolled for ListState {
    const AXIS: Axis = Axis::Vertical;

    fn offset(&self) -> Point<Pixels> {
        self.scroll_px_offset_for_scrollbar()
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.viewport_bounds()
    }

    fn scroll_by(&self, by: Pixels) -> Pixels {
        let before = self.scroll_px_offset_for_scrollbar().y;
        let below = self.max_offset_for_scrollbar().y + before;
        ListState::scroll_by(self, -by.max(-below.max(px(0.))));
        self.scroll_px_offset_for_scrollbar().y - before
    }

    fn span(&self) -> Option<(f32, f32)> {
        let view = self.viewport_bounds();
        let count = self.item_count();
        if count == 0 || self.max_offset_for_scrollbar().y <= px(0.) {
            return None;
        }
        let top = self.logical_scroll_top();
        let mut start = top.item_ix as f32;
        let mut shown = 0.;
        for item in top.item_ix..count {
            let Some(bounds) = self.bounds_for_item(item) else {
                break;
            };
            if bounds.top() >= view.bottom() {
                break;
            }
            let height = bounds.size.height.max(px(1.));
            let seen = bounds.bottom().min(view.bottom()) - bounds.top().max(view.top());
            if item == top.item_ix {
                start += (view.top() - bounds.top()).max(px(0.)) / height;
            }
            shown += seen.max(px(0.)) / height;
        }
        let count = count as f32;
        Some((start / count, (shown / count).min(1.)))
    }

    fn go_to(&self, at: f32) {
        let count = self.item_count();
        let place = (at.clamp(0., 1.) * count as f32).max(0.);
        let item = (place.floor() as usize).min(count.saturating_sub(1));
        self.scroll_to(ListOffset {
            item_ix: item,
            offset_in_item: px(0.),
        });
        if let Some(bounds) = self.bounds_for_item(item) {
            ListState::scroll_by(self, bounds.size.height * (place - item as f32));
        }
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
    distance: Pixels,
    gone: Pixels,
    began: Instant,
}

impl Glide {
    fn left(&self) -> Pixels {
        self.distance - self.gone
    }
}

/// A scrolled part, the glide it is in and where the pointer holds its bar, if anywhere. Clones
/// share all three.
#[derive(Clone)]
pub(crate) struct Wheel<S: Scrolled> {
    scroll: S,
    glide: Rc<Cell<Option<Glide>>>,
    held: Rc<Cell<Option<Pixels>>>,
}

/// Where a part's bar runs: along the bounds the bar is laid out in, or along the far edge of
/// the part itself, for a bar that scrolls with the part's children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Track {
    Own,
    Part,
}

#[derive(Clone, Debug)]
struct Bar {
    track: Bounds<Pixels>,
    thumb: Bounds<Pixels>,
    hitbox: Hitbox,
}

impl Wheel<ScrollHandle> {
    pub(crate) fn new() -> Self {
        Self::over(ScrollHandle::new())
    }
}

impl Wheel<Sideways> {
    pub(crate) fn sideways() -> Self {
        Self::over(Sideways(ScrollHandle::new()))
    }

    /// The bar of a part whose children take `needs` across, for the place right under the part,
    /// as wide as the part. It takes room of its own only where the children reach past the part,
    /// so it never covers them and a part that fits has no gap under it.
    pub(crate) fn bar_below(&self, needs: Pixels) -> Div {
        div()
            .relative()
            .child(BarRoom { needs })
            .child(self.bar(Track::Own))
    }
}

impl<S: Scrolled> Wheel<S> {
    pub(crate) fn over(scroll: S) -> Self {
        Self {
            scroll,
            glide: Rc::new(Cell::new(None)),
            held: Rc::new(Cell::new(None)),
        }
    }

    /// Whether the pointer holds the part's bar.
    pub(crate) fn held(&self) -> bool {
        self.held.get().is_some()
    }

    /// The bar beside the part, which shows how much of the part is in view and where, and moves
    /// the part where the pointer drags it. A press on the bar outside its thumb moves the thumb
    /// there first. A part that is not a [`scroller`], such as a list, puts it where the bar runs
    /// with [`Track::Own`].
    pub(crate) fn bar(&self, track: Track) -> impl IntoElement + use<S> {
        let wheel = self.clone();
        let painted = self.clone();
        canvas(
            move |bounds, window, _| wheel.measure(track, bounds, window),
            move |_, bar, window, _| {
                if let Some(bar) = bar {
                    painted.paint(bar, window);
                }
            },
        )
        .absolute()
        .top_0()
        .right_0()
        .map(|bar| match (track, S::AXIS) {
            (Track::Own, Axis::Vertical) => bar.h_full().w(px(BAR_TRACK)),
            (Track::Own, Axis::Horizontal) => bar.size_full(),
            (Track::Part, _) => bar.size_0(),
        })
    }

    fn measure(&self, track: Track, bounds: Bounds<Pixels>, window: &mut Window) -> Option<Bar> {
        let (along, across) = (S::AXIS, S::AXIS.invert());
        let track = match track {
            Track::Own => bounds,
            Track::Part => {
                let part = self.scroll.bounds();
                let far = part.bottom_right();
                let near = part
                    .origin
                    .apply_along(across, |_| far.along(across) - px(BAR_TRACK));
                Bounds::from_corners(near, far)
            }
        };
        if track.is_empty() {
            return None;
        }
        let (start, shown) = self.scroll.span()?;
        let inner = track.size.along(along) - px(BAR_INSET * 2.);
        let length = (inner * shown).max(px(BAR_LEAST)).min(inner);
        let before = (inner - length) * (start / (1. - shown).max(f32::EPSILON)).clamp(0., 1.);
        let side = track.bottom_right().along(across) - px(BAR_INSET + BAR_WIDTH);
        let edge = track.origin.apply_along(across, |_| side);
        let thumb = Bounds::new(
            edge.apply_along(along, |at| at + px(BAR_INSET) + before),
            size(px(BAR_WIDTH), px(BAR_WIDTH)).apply_along(along, |_| length),
        );
        let reach = Bounds::from_corners(edge, track.bottom_right());
        let hitbox = window.insert_hitbox(reach, HitboxBehavior::Normal);
        Some(Bar {
            track,
            thumb,
            hitbox,
        })
    }

    fn paint(&self, bar: Bar, window: &mut Window) {
        let theme = Theme::of(window);
        let color = if self.held() || bar.hitbox.is_hovered(window) {
            theme.text
        } else {
            theme.muted
        };
        window.paint_quad(fill(bar.thumb, color).corner_radii(px(BAR_WIDTH / 2.)));
        let view = window.current_view();
        let wheel = self.clone();
        let pressed = bar.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            let bar = &pressed;
            if phase != DispatchPhase::Capture
                || event.button != MouseButton::Left
                || !bar.hitbox.is_hovered(window)
            {
                return;
            }
            let grab = if bar.thumb.contains(&event.position) {
                (event.position - bar.thumb.origin).along(S::AXIS)
            } else {
                bar.thumb.size.along(S::AXIS) / 2.
            };
            wheel.held.set(Some(grab));
            wheel.drag(bar, event.position);
            cx.stop_propagation();
            cx.notify(view);
        });
        let wheel = self.clone();
        let dragged = bar;
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            let bar = &dragged;
            if phase != DispatchPhase::Capture || !wheel.held() {
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) {
                wheel.held.set(None);
            } else {
                wheel.drag(bar, event.position);
            }
            cx.stop_propagation();
            cx.notify(view);
        });
        let wheel = self.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture && wheel.held.take().is_some() {
                cx.stop_propagation();
                cx.notify(view);
            }
        });
    }

    fn drag(&self, bar: &Bar, to: Point<Pixels>) {
        let Some(grab) = self.held.get() else {
            return;
        };
        let inner = bar.track.size.along(S::AXIS) - px(BAR_INSET * 2.);
        let room = inner - bar.thumb.size.along(S::AXIS);
        let Some((_, shown)) = self.scroll.span() else {
            return;
        };
        let into = (to - bar.track.origin).along(S::AXIS);
        let moved = (into - grab - px(BAR_INSET)) / room.max(px(1.));
        self.stop();
        self.scroll.go_to(moved.clamp(0., 1.) * (1. - shown));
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
    /// frame. A part that is not a [`scroller`], such as a list, puts it before itself, so the
    /// glide moves the part before the part is laid out in the same frame.
    pub(crate) fn watch(&self) -> impl IntoElement + use<S> {
        let wheel = self.clone();
        canvas(
            {
                let wheel = wheel.clone();
                move |_, window, cx| wheel.advance(window, cx)
            },
            move |_, _, window, _| {
                let wheel = wheel.clone();
                let view = window.current_view();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || !matches!(event.delta, ScrollDelta::Lines(_))
                        || !wheel.scroll.bounds().contains(&event.position)
                    {
                        return;
                    }
                    let before = wheel.scroll.offset();
                    let notch = event.delta.pixel_delta(window.line_height()).along(S::AXIS);
                    let wheel = wheel.clone();
                    window.defer(cx, move |_, cx| {
                        wheel.glide_back_from(before, notch, view, cx);
                    });
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn glide_back_from(&self, before: Point<Pixels>, notch: Pixels, view: EntityId, cx: &mut App) {
        let moved = (self.scroll.offset() - before).along(S::AXIS);
        if moved == px(0.) {
            return;
        }
        self.scroll.scroll_by(-moved);
        let left = self.glide.get().map_or(px(0.), |glide| glide.left());
        self.glide.set(Some(Glide {
            distance: left + notch,
            gone: px(0.),
            began: now(cx),
        }));
        cx.notify(view);
    }

    fn advance(&self, window: &mut Window, cx: &App) {
        let Some(mut glide) = self.glide.get() else {
            return;
        };
        let elapsed = now(cx).saturating_duration_since(glide.began);
        let moving = WHEEL.moving(elapsed);
        let t = if moving { WHEEL.at(elapsed) } else { 1. };
        seen::moving(WHEEL.name, t);
        let step = glide.distance * t - glide.gone;
        let moved = self.scroll.scroll_by(step);
        glide.gone += moved;
        if moved == px(0.) && step.abs() >= SMALLEST_STEP {
            glide.distance = glide.gone;
        }
        window.request_animation_frame();
        let arrived = glide.left() == px(0.) || moved == px(0.);
        self.glide.set((moving || !arrived).then_some(glide));
    }
}

/// The wheels of the scrolled parts a view draws without keeping a handle of its own, by the
/// id of each part. Clones share them.
#[derive(Clone, Default)]
pub(crate) struct Wheels(Rc<RefCell<HashMap<ElementId, Wheel<ScrollHandle>>>>);

impl Wheels {
    /// The scrolled part `id`, gliding with the wheel it had last time it was drawn.
    pub(crate) fn scroller(&self, id: impl Into<ElementId>) -> Scroller {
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

/// A part that scrolls up and down, gliding when a wheel turns, with its bar drawn over its
/// children whatever they are. Every scrolled part is one.
pub(crate) struct Scroller {
    part: Stateful<Div>,
    bar: Div,
}

impl Styled for Scroller {
    fn style(&mut self) -> &mut StyleRefinement {
        self.part.style()
    }
}

impl ParentElement for Scroller {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.part.extend(elements);
    }
}

impl InteractiveElement for Scroller {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.part.interactivity()
    }
}

impl StatefulInteractiveElement for Scroller {}

impl IntoElement for Scroller {
    type Element = Stateful<Div>;

    fn into_element(mut self) -> Self::Element {
        let padding = self.part.style().padding.clone();
        let at_first_child = self.bar.style();
        at_first_child.inset.top = Some(padding.top.unwrap_or_default().into());
        at_first_child.inset.left = Some(padding.left.unwrap_or_default().into());
        self.part.child(self.bar)
    }
}

/// An element that draws nothing over the whole of its parent, which must be placed relative,
/// and while `due` is set scrolls `part` the least that shows the parent whole, or its top when
/// it is taller than the part, and then clears `due`. While the part has no height yet it waits
/// for the next frame drawn for any other reason. A refresh asked for while a frame is drawn is dropped, so it asks for one once the
/// frame is done.
pub(crate) fn brought_into_view(part: &ScrollHandle, due: Rc<Cell<bool>>) -> impl IntoElement {
    let part = part.clone();
    canvas(
        move |bounds, window, cx| {
            if !due.get() {
                return;
            }
            let view = part.bounds();
            if view.size.height <= Pixels::ZERO {
                return;
            }
            due.set(false);
            let below = bounds.bottom() - view.bottom();
            let above = bounds.top() - view.top();
            let shift = if below > Pixels::ZERO {
                below.min(above)
            } else {
                above.min(Pixels::ZERO)
            };
            if shift != Pixels::ZERO {
                let offset = part.offset();
                part.set_offset(point(offset.x, offset.y - shift));
                window.defer(cx, |window, _| window.refresh());
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A part that scrolls up and down, gliding when a wheel turns. Every scrolled part is one.
pub(crate) fn scroller(id: impl Into<ElementId>, wheel: &Wheel<ScrollHandle>) -> Scroller {
    Scroller {
        part: div()
            .id(id)
            .overflow_y_scroll()
            .track_scroll(&wheel.scroll)
            .child(wheel.watch()),
        bar: div().absolute().size_0().child(wheel.bar(Track::Part)),
    }
}

/// A part that scrolls from side to side, gliding when a wheel turns sideways. A turn up or down
/// goes to what the part is in. Its bar is [`Wheel::bar_below`].
pub(crate) fn sideways(id: impl Into<ElementId>, wheel: &Wheel<Sideways>) -> Stateful<Div> {
    let mut part = div()
        .id(id)
        .overflow_x_scroll()
        .track_scroll(&wheel.scroll.0)
        .child(wheel.watch());
    part.style().restrict_scroll_to_axis = Some(true);
    part
}

struct BarRoom {
    needs: Pixels,
}

impl Element for BarRoom {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let needs = self.needs;
        let layout =
            window.request_measured_layout(Style::default(), move |known, available, _, _| {
                let room = known.width.or(match available.width {
                    AvailableSpace::Definite(width) => Some(width),
                    AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
                });
                let past = room.is_some_and(|room| needs - room >= ROUNDING_SLACK);
                size(px(0.), if past { px(BAR_TRACK) } else { px(0.) })
            });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

#[cfg(test)]
#[path = "wheel.test.rs"]
mod tests;
