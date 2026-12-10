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
use gpui::Refineable;
use gpui::ScrollHandle;
use gpui::Style;
use gpui::StyleRefinement;
use gpui::Styled;
use gpui::Window;
use gpui::point;

/// `child` at the top of what holds the pin, until the page that scrolls with `page` takes that
/// top out of sight: then `child` stays at the top of the page's view, as far down as the bottom
/// of what holds the pin. Style the pin to cover what holds it, such as `absolute().inset_0()`,
/// and put it after the rest, so `child` is drawn over what scrolls under it.
pub(crate) fn pinned(page: &ScrollHandle, child: impl IntoElement) -> Pinned {
    Pinned {
        page: page.clone(),
        style: StyleRefinement::default(),
        child: child.into_any_element(),
    }
}

/// See [`pinned`].
pub(crate) struct Pinned {
    page: ScrollHandle,
    style: StyleRefinement,
    child: AnyElement,
}

/// The top of a `height` tall child pinned in `holder` while the page shows `view`.
pub(crate) fn pinned_top(holder: Bounds<Pixels>, view: Bounds<Pixels>, height: Pixels) -> Pixels {
    view.top().min(holder.bottom() - height).max(holder.top())
}

impl Styled for Pinned {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for Pinned {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Pinned {
    type RequestLayoutState = LayoutId;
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
        let child = self.child.request_layout(window, cx);
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let laid = window.layout_bounds(*child);
        let top = pinned_top(bounds, self.page.bounds(), laid.size.height);
        let shift = point(Pixels::ZERO, top - laid.top());
        window.with_element_offset(shift, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
#[path = "pinned.test.rs"]
mod tests;
