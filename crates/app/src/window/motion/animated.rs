//! An element that moves by GPUI's clock. GPUI's own `with_animation` reads the wall clock, so a
//! test that waits for a movement has to sleep and loses the race on a slow machine. This one
//! reads [`now`](super::now), which a test moves by hand.

use std::time::Instant;

use gpui::AnyElement;
use gpui::App;
use gpui::Bounds;
use gpui::Element;
use gpui::ElementId;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::IntoElement;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::Window;

use super::now;

/// Moves an element once or over and over, by GPUI's clock.
pub(crate) trait Animate: IntoElement + Sized + 'static {
    /// Draws the element through `animator` with how far along `animation` is, from 0 to 1,
    /// counted from the first frame the element with `id` is drawn.
    fn animate(
        self,
        id: impl Into<ElementId>,
        animation: gpui::Animation,
        animator: impl Fn(Self, f32) -> Self + 'static,
    ) -> Animated<Self> {
        Animated {
            id: id.into(),
            element: Some(self),
            animation,
            animator: Box::new(animator),
        }
    }
}

impl<E: IntoElement + 'static> Animate for E {}

/// An element moving by GPUI's clock, from [`Animate::animate`].
pub(crate) struct Animated<E> {
    id: ElementId,
    element: Option<E>,
    animation: gpui::Animation,
    animator: Box<dyn Fn(E, f32) -> E>,
}

impl<E: IntoElement + 'static> Animated<E> {
    fn progress(&self, began: Instant, now: Instant) -> (f32, bool) {
        let length = self.animation.duration.as_secs_f32();
        let along = if length > 0.0 {
            now.saturating_duration_since(began).as_secs_f32() / length
        } else {
            1.0
        };
        match (along >= 1.0, self.animation.oneshot) {
            (true, true) => ((self.animation.easing)(1.0), true),
            (true, false) => ((self.animation.easing)(along.fract()), false),
            (false, _) => ((self.animation.easing)(along), false),
        }
    }
}

impl<E: IntoElement + 'static> IntoElement for Animated<E> {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl<E: IntoElement + 'static> Element for Animated<E> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let now = now(cx);
        let (shown, done) = match id {
            Some(id) => window.with_element_state(id, |began: Option<Instant>, _| {
                let began = began.unwrap_or(now);
                (self.progress(began, now), began)
            }),
            None => self.progress(now, now),
        };
        if !done {
            window.request_animation_frame();
        }
        let element = self
            .element
            .take()
            .map(|element| (self.animator)(element, shown).into_any_element());
        let mut element = element.unwrap_or_else(|| gpui::Empty.into_any_element());
        (element.request_layout(window, cx), element)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

#[cfg(test)]
#[path = "animated.test.rs"]
mod tests;
