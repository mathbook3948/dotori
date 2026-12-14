//! Words drawn one by one stand as far apart as the font puts words in one run of text.
//!
//! A row of words that wraps draws each word as its own piece, so the space between them is a
//! gap and not a glyph. [`words`] makes that gap the width of a space in the font and size the
//! row writes in, and [`space`] draws a box that wide, such as a selection band over the gap.

use crate::window::zoom::pt;
use gpui::App;
use gpui::Div;
use gpui::Element;
use gpui::ElementId;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::IntoElement;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::Refineable;
use gpui::SharedString;
use gpui::StyleRefinement;
use gpui::Styled;
use gpui::TextRun;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

/// A row of words that wraps, with a space of its own font between them. Style it like a `div`;
/// its own text style, such as a larger size, counts toward the space.
pub(crate) fn words() -> Spaced {
    Spaced {
        div: div().flex().flex_wrap(),
        apply: |style, space| style.gap.width = Some(space.into()),
    }
}

/// A box one space wide in the font around it.
pub(crate) fn space() -> Spaced {
    Spaced {
        div: div(),
        apply: |style, space| style.size.width = Some(space.into()),
    }
}

/// See [`words`] and [`space`].
pub(crate) struct Spaced {
    div: Div,
    apply: fn(&mut StyleRefinement, Pixels),
}

impl Styled for Spaced {
    fn style(&mut self) -> &mut StyleRefinement {
        self.div.style()
    }
}

impl ParentElement for Spaced {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.div.extend(elements);
    }
}

impl IntoElement for Spaced {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Spaced {
    type RequestLayoutState = <Div as Element>::RequestLayoutState;
    type PrepaintState = <Div as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.div)
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        Element::source_location(&self.div)
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let own = self.div.style().text.clone().unwrap_or_default();
        let width = width(window, &own);
        (self.apply)(self.div.style(), width);
        self.div.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: gpui::Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.div
            .prepaint(id, inspector_id, bounds, request_layout, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: gpui::Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.div.paint(
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        );
    }
}

/// The width of a space in the text style the window writes in here, with `own` over it, to the
/// nearest whole pixel. Layout gives every word a whole width, so a gap with a fraction makes a
/// row's width round below what its words take, and a bubble as wide as that row breaks its
/// last word onto a line of its own.
pub(crate) fn width(window: &Window, own: &gpui::TextStyleRefinement) -> Pixels {
    let mut style = window.text_style();
    style.refine(own);
    let size = style.font_size.to_pixels(window.rem_size());
    window
        .text_system()
        .shape_line(
            SharedString::new_static(" "),
            size,
            &[TextRun {
                len: 1,
                font: style.font(),
                color: style.color,
                background_color: None,
                underline: None,
                strikethrough: None,
            }],
            None,
        )
        .width
        .round()
        .max(pt(1.))
}
