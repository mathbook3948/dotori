//! Words drawn one by one stand as far apart as the font puts words in one run of text.
//!
//! A row of words that wraps draws each word as its own piece, so the space between them is a
//! gap and not a glyph. [`words`] makes that gap the width of a space in the font and size the
//! row writes in, and [`space`] draws a box that wide, such as a selection band over the gap.
//!
//! Every row that wraps stands in a block of its own, which takes the row's place among its
//! siblings: its size, margins and flex. Taffy sizes a wrapping row by its narrowest content when
//! a flex column with no minimum width holds it in a flex row. Words have no narrowest width, so
//! each got none, and their letters spilled down over what came after. Inside a block the row
//! gets the whole width. [`wrapping`] is such a row for pieces other than words.

use gpui::App;
use gpui::Div;
use gpui::Element;
use gpui::ElementId;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::Refineable;
use gpui::SharedString;
use gpui::Style;
use gpui::StyleRefinement;
use gpui::Styled;
use gpui::TextRun;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::topped::Widest;

/// A row of words that wraps, with a space of its own font between them. Style it like a `div`;
/// its own text style, such as a larger size, counts toward the space.
pub(crate) fn words() -> Spaced {
    Spaced {
        div: div().flex().flex_wrap(),
        apply: Some(|style, space| style.gap.width = Some(space.into())),
        held: true,
    }
}

/// A row of pieces that wraps, such as chips or links, as far apart as its own gap. Style it
/// like a `div`.
pub(crate) fn wrapping() -> Spaced {
    Spaced {
        div: div().flex().flex_wrap(),
        apply: None,
        held: true,
    }
}

/// A box one space wide in the font around it.
pub(crate) fn space() -> Spaced {
    Spaced {
        div: div(),
        apply: Some(|style, space| style.size.width = Some(space.into())),
        held: false,
    }
}

/// See [`words`], [`wrapping`] and [`space`].
pub(crate) struct Spaced {
    div: Div,
    apply: Option<fn(&mut StyleRefinement, Pixels)>,
    held: bool,
}

fn holder(row: &mut StyleRefinement) -> Style {
    let placed = StyleRefinement {
        position: row.position.take(),
        inset: std::mem::take(&mut row.inset),
        size: std::mem::take(&mut row.size),
        min_size: std::mem::take(&mut row.min_size),
        max_size: std::mem::take(&mut row.max_size),
        aspect_ratio: row.aspect_ratio.take(),
        margin: std::mem::take(&mut row.margin),
        align_self: row.align_self.take(),
        flex_basis: row.flex_basis.take(),
        flex_grow: row.flex_grow.take(),
        flex_shrink: row.flex_shrink.take(),
        ..StyleRefinement::default()
    };
    let mut style = Style::default();
    style.refine(&placed);
    style
}

impl Spaced {
    /// Tells `widest`, each time the row is drawn, how far its pieces reach from end to end,
    /// which is less than the row's own width once they wrap.
    pub(crate) fn telling(mut self, widest: &Widest) -> Self {
        let widest = widest.clone();
        self.div = self.div.on_children_prepainted(move |pieces, _, _| {
            if let Some(whole) = pieces
                .into_iter()
                .reduce(|whole, piece| whole.union(&piece))
            {
                widest.take_in(whole.size.width);
            }
        });
        self
    }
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

impl Element for Spaced {
    type RequestLayoutState = (Option<LayoutId>, <Div as Element>::RequestLayoutState);
    type PrepaintState = (gpui::Bounds<Pixels>, <Div as Element>::PrepaintState);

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
        if let Some(apply) = self.apply {
            let own = self.div.style().text.clone();
            let width = width(window, &own);
            apply(self.div.style(), width);
        }
        let held = self.held.then(|| holder(self.div.style()));
        let (row, state) = self.div.request_layout(id, inspector_id, window, cx);
        match held {
            Some(style) => (window.request_layout(style, [row], cx), (Some(row), state)),
            None => (row, (None, state)),
        }
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: gpui::Bounds<Pixels>,
        (row, request_layout): &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let bounds = row.map_or(bounds, |row| window.layout_bounds(row));
        let state = self
            .div
            .prepaint(id, inspector_id, bounds, request_layout, window, cx);
        (bounds, state)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        _: gpui::Bounds<Pixels>,
        (_, request_layout): &mut Self::RequestLayoutState,
        (row, prepaint): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.div
            .paint(id, inspector_id, *row, request_layout, prepaint, window, cx);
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
        .max(px(1.))
}

#[cfg(test)]
#[path = "spaced.test.rs"]
mod tests;
