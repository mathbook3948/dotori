//! Text of any length on a card. What is short shows whole. What is long shows its first rows
//! until the owner opens it, and opened it still costs a frame no more than the rows in sight.
//!
//! Code is broken into rows by the columns its characters take, so every row is as tall as the
//! next: how tall all of it is, and which rows are in sight, is known without laying it out.

use gpui::AnyElement;
use gpui::App;
use gpui::Bounds;
use gpui::Div;
use gpui::Element;
use gpui::ElementId;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::IntoElement;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Style;
use gpui::Window;
use gpui::div;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::size;
use unicode_width::UnicodeWidthChar;

use crate::window::parts::MONO;
use crate::window::parts::prose_in;
use crate::window::select::Joint;
use crate::window::select::Pen;
use crate::window::select::Unseen;

const COLUMNS: usize = 80;
const FOLDED: usize = 8;
const FOLDS_OVER: usize = 12;
const CODE_SIZE: f32 = 12.5;
const CODE_ROW: f32 = 19.;
const PROSE_ROW: f32 = 21.;
const TAB: &str = "    ";

/// How a long text is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    /// Words, which wrap where the card ends.
    Prose,
    /// Code, a command or what one printed, in the fixed-width font.
    Code,
}

impl Face {
    fn row(self) -> f32 {
        match self {
            Self::Prose => PROSE_ROW,
            Self::Code => CODE_ROW,
        }
    }

    /// `text` drawn whole.
    pub(crate) fn body(self, text: &str, pen: &Pen) -> Div {
        match self {
            Self::Prose => prose_in(text, Some(pen)),
            Self::Code => {
                let text = text.replace('\t', TAB);
                div().child(Rows {
                    rows: pen.unseen(rows(&text).map(|row| {
                        let joint = if row.starts {
                            Joint::Newline
                        } else {
                            Joint::Joined
                        };
                        (SharedString::from(row.text.to_owned()), joint)
                    })),
                    shown: Vec::new(),
                })
            }
        }
    }

    /// `text`, too long to show whole, on its way from its first rows to all of it, `shown` of
    /// the way there.
    pub(crate) fn unfolding(self, text: &str, shown: f32, pen: &Pen) -> Div {
        let body = self.body(text, pen);
        if shown >= 1. {
            return body;
        }
        body.max_h(px(self.folded() + self.hidden(text) * shown))
            .overflow_hidden()
    }

    /// How tall the first rows of a long text are.
    pub(crate) fn folded(self) -> f32 {
        FOLDED as f32 * self.row()
    }

    /// How much taller `text` is whole than with only its first rows, exact for code and about
    /// right for prose.
    pub(crate) fn hidden(self, text: &str) -> f32 {
        let all = match self {
            Self::Prose => rows(text).count(),
            Self::Code => rows(&text.replace('\t', TAB)).count(),
        };
        all.saturating_sub(FOLDED) as f32 * self.row()
    }
}

/// The first rows of `text`, or nothing when it is short enough to show whole. A text only a few
/// rows longer than what would show counts as short, so opening one always shows a good deal
/// more. It reads no further than it needs to tell.
pub(crate) fn first_rows(text: &str) -> Option<&str> {
    let text = text.trim_end();
    let mut end = 0;
    for (n, row) in rows(text).enumerate() {
        if n < FOLDED {
            end = row.end;
        }
        if n == FOLDS_OVER {
            return Some(text[..end].trim_end());
        }
    }
    None
}

struct Row<'a> {
    text: &'a str,
    starts: bool,
    end: usize,
}

fn rows(text: &str) -> impl Iterator<Item = Row<'_>> {
    let mut at = 0;
    let mut starts = true;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let rest = &text[at..];
        let line = rest.find('\n').map_or(rest, |end| &rest[..end]);
        let fits = fitting(line);
        let row = Row {
            text: line[..fits].trim_end_matches('\r'),
            starts,
            end: at + fits,
        };
        at += fits;
        starts = fits == line.len();
        if starts {
            done = at == text.len();
            at += 1;
        }
        Some(row)
    })
}

fn fitting(line: &str) -> usize {
    let mut columns = 0;
    let mut space = None;
    for (at, char) in line.char_indices() {
        if char == ' ' {
            space = Some(at + 1);
            columns += 1;
            continue;
        }
        columns += if char == '\t' {
            TAB.len()
        } else {
            char.width().unwrap_or(0)
        };
        if columns > COLUMNS && at > 0 {
            return space.unwrap_or(at);
        }
    }
    line.len()
}

struct Rows {
    rows: Unseen,
    shown: Vec<AnyElement>,
}

impl IntoElement for Rows {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Rows {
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
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = px(self.rows.count() as f32 * CODE_ROW).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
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
        let seen = window.content_mask().bounds;
        let row = |y: Pixels| (y - bounds.top()) / px(CODE_ROW);
        let first = row(seen.top()).floor().max(0.) as usize;
        let last = (row(seen.bottom()).ceil().max(0.) as usize).min(self.rows.count());
        let room = size(bounds.size.width, px(CODE_ROW)).map(Into::into);
        self.shown = (first..last)
            .map(|n| {
                let mut row = div()
                    .w_full()
                    .font_family(MONO)
                    .text_size(px(CODE_SIZE))
                    .line_height(px(CODE_ROW))
                    .whitespace_nowrap()
                    .cursor_text()
                    .child(self.rows.draw(n))
                    .into_any_element();
                let top = bounds.top() + px(n as f32 * CODE_ROW);
                row.prepaint_as_root(point(bounds.left(), top), room, window, cx);
                row
            })
            .collect();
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
        for row in &mut self.shown {
            row.paint(window, cx);
        }
    }
}

#[cfg(test)]
#[path = "long.test.rs"]
mod tests;
