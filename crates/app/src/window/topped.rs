use std::cell::Cell;
use std::rc::Rc;

use gpui::AnyElement;
use gpui::App;
use gpui::AvailableSpace;
use gpui::Bounds;
use gpui::DefiniteLength;
use gpui::Element;
use gpui::ElementId;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::IntoElement;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::Style;
use gpui::Window;
use gpui::point;
use gpui::px;
use gpui::relative;
use gpui::size;

/// The widest of the pieces that told it their width as they were last drawn.
#[derive(Clone, Default)]
pub(crate) struct Widest(Rc<Cell<Pixels>>);

impl Widest {
    pub(crate) fn take_in(&self, width: Pixels) {
        self.0.set(self.0.get().max(width));
    }
}

/// `head` over what it belongs to, both at the end edge of the room: as wide as the widest piece
/// that told `widest` its width while `body` was drawn, and never narrower than `least`.
///
/// A bubble's width is only found while it is drawn, so `body` is placed first and `head` is laid
/// out again at the width that came of it, in the same frame. The room above `body` is as tall as
/// `head` is at the whole width, so `head` must be as tall at any width, such as rows that lose
/// letters instead of wrapping.
pub(crate) fn topped(
    head: impl IntoElement,
    gap: impl Into<DefiniteLength>,
    least: Pixels,
    widest: &Widest,
    body: impl IntoElement,
) -> Topped {
    Topped {
        head: head.into_any_element(),
        gap: gap.into(),
        least,
        widest: widest.clone(),
        body: body.into_any_element(),
    }
}

/// See [`topped`].
pub(crate) struct Topped {
    head: AnyElement,
    gap: DefiniteLength,
    least: Pixels,
    widest: Widest,
    body: AnyElement,
}

impl Element for Topped {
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
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let whole = || {
            let mut style = Style::default();
            style.size.width = relative(1.).into();
            style
        };
        let head = self.head.request_layout(window, cx);
        let mut room = whole();
        room.margin.bottom = self.gap.into();
        let room = window.request_layout(room, [head], cx);
        let body = self.body.request_layout(window, cx);
        (window.request_layout(whole(), [room, body], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.widest.0.set(self.least);
        self.body.prepaint(window, cx);
        let room = bounds.size.width;
        let width = self.widest.0.get().min(room);
        let space = size(AvailableSpace::Definite(width), AvailableSpace::MaxContent);
        self.head.layout_as_root(space, window, cx);
        window.with_element_offset(point(room - width, px(0.)), |window| {
            self.head.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.head.paint(window, cx);
        self.body.paint(window, cx);
    }
}

#[cfg(test)]
#[path = "topped.test.rs"]
mod tests;
