//! Laying out and painting the field: its text shaped into wrapped rows, the caret and the
//! selection. Adapted from gpui's `examples/input.rs` (Apache-2.0, Copyright Zed Industries),
//! like the rest of the field.

use std::ops::Range;

use gpui::App;
use gpui::AvailableSpace;
use gpui::Bounds;
use gpui::ContentMask;
use gpui::ElementId;
use gpui::ElementInputHandler;
use gpui::Entity;
use gpui::GlobalElementId;
use gpui::LayoutId;
use gpui::PaintQuad;
use gpui::Pixels;
use gpui::Point;
use gpui::SharedString;
use gpui::Style;
use gpui::TextAlign;
use gpui::TextRun;
use gpui::UnderlineStyle;
use gpui::Window;
use gpui::WrappedLine;
use gpui::fill;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;
use gpui::size;

use crate::window::line::fitted;
use crate::window::theme::Theme;

use super::DOT;
use super::Lean;
use super::TextInput;

pub(super) struct TextElement {
    pub(super) input: Entity<TextInput>,
}

#[derive(Clone)]
pub(super) struct Shaped {
    pub(super) lines: Vec<WrappedLine>,
    pub(super) starts: Vec<usize>,
    pub(super) line_height: Pixels,
}

impl Shaped {
    fn new(
        text: &SharedString,
        runs: &[TextRun],
        font_size: Pixels,
        wrap: Option<Pixels>,
        line_height: Pixels,
        window: &Window,
    ) -> Self {
        let lines: Vec<WrappedLine> = window
            .text_system()
            .shape_text(text.clone(), font_size, runs, wrap, None)
            .map(|lines| lines.into_vec())
            .unwrap_or_default();
        let mut starts = Vec::with_capacity(lines.len());
        let mut start = 0;
        for line in &lines {
            starts.push(start);
            start += line.len() + 1;
        }
        Self {
            lines,
            starts,
            line_height,
        }
    }

    pub(super) fn height(&self) -> Pixels {
        self.lines
            .iter()
            .map(|line| line.size(self.line_height).height)
            .fold(Pixels::ZERO, |sum, height| sum + height)
            .max(self.line_height)
    }

    pub(super) fn position(&self, index: usize, lean: Lean) -> Point<Pixels> {
        let mut top = Pixels::ZERO;
        for (n, line) in self.lines.iter().enumerate() {
            let start = self.starts[n];
            if index <= start + line.len() {
                let local = index.saturating_sub(start);
                let at = line
                    .position_for_index(local, self.line_height)
                    .unwrap_or_else(|| point(line.width(), Pixels::ZERO));
                if lean == Lean::Down && starts_row(line, local) {
                    return point(Pixels::ZERO, top + at.y + self.line_height);
                }
                return point(at.x, top + at.y);
            }
            top += line.size(self.line_height).height;
        }
        point(Pixels::ZERO, top)
    }

    pub(super) fn index(&self, at: Point<Pixels>) -> (usize, Lean) {
        let mut top = Pixels::ZERO;
        let last = self.lines.len().saturating_sub(1);
        for (n, line) in self.lines.iter().enumerate() {
            let height = line.size(self.line_height).height;
            if at.y < top + height || n == last {
                let inside = point(
                    at.x.max(Pixels::ZERO),
                    (at.y - top).clamp(Pixels::ZERO, height - px(1.)),
                );
                let found = line
                    .closest_index_for_position(inside, self.line_height)
                    .unwrap_or_else(|edge| edge);
                let row = (inside.y / self.line_height).floor();
                let upper = line
                    .position_for_index(found, self.line_height)
                    .is_some_and(|at| at.y / self.line_height == row);
                let lean = if upper && starts_row(line, found) {
                    Lean::Up
                } else {
                    Lean::Down
                };
                return (self.starts[n] + found, lean);
            }
            top += height;
        }
        (0, Lean::Down)
    }

    fn rows(&self, range: &Range<usize>, width: Pixels) -> Vec<Bounds<Pixels>> {
        let from = self.position(range.start, Lean::Down);
        let to = self.position(range.end, Lean::Up);
        let height = self.line_height;
        if from.y == to.y {
            return vec![Bounds::from_corners(from, point(to.x, to.y + height))];
        }
        let mut rows = vec![Bounds::from_corners(from, point(width, from.y + height))];
        if to.y > from.y + height {
            rows.push(Bounds::from_corners(
                point(Pixels::ZERO, from.y + height),
                point(width, to.y),
            ));
        }
        rows.push(Bounds::from_corners(
            point(Pixels::ZERO, to.y),
            point(to.x, to.y + height),
        ));
        rows
    }
}

fn starts_row(line: &WrappedLine, index: usize) -> bool {
    line.wrap_boundaries
        .iter()
        .any(|wrap| line.unwrapped_layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].index == index)
}

pub(super) struct PrepaintState {
    shaped: Option<Shaped>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    shift: Pixels,
    cut: Option<Shaped>,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.input.read(cx);
        if !input.multiline {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        let (text, runs, font_size) = input.display(window);
        let line_height = window.line_height();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let shaped = Shaped::new(&text, &runs, font_size, width, line_height, window);
            size(width.unwrap_or_default(), shaped.height())
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let (text, runs, font_size) = input.display(window);
        let wrap = input.multiline.then_some(bounds.size.width);
        let shaped = Shaped::new(&text, &runs, font_size, wrap, window.line_height(), window);
        let held = input.focus_handle.is_focused(window) && window.is_window_active();
        let cut = match runs.first() {
            Some(run) if !input.multiline && !held => fitted(
                &text,
                run,
                font_size,
                bounds.size.width,
                input.elide,
                window,
            )
            .map(|cut| {
                let run = TextRun {
                    len: cut.len(),
                    ..run.clone()
                };
                Shaped::new(&cut, &[run], font_size, None, window.line_height(), window)
            }),
            _ => None,
        };
        let theme = Theme::of(window);
        let end = input.selected_range.end.min(input.content.len());
        let start = input.selected_range.start.min(end);
        let selected = start..end;
        let cursor = input.cursor_offset();
        let cursor_at = if input.content.is_empty() {
            shaped.position(0, Lean::Down)
        } else {
            shaped.position(input.shown(cursor), input.lean_at(cursor))
        };
        let shift = if input.multiline || cut.is_some() {
            Pixels::ZERO
        } else {
            let room = bounds.size.width - px(2.);
            let widest = shaped
                .lines
                .first()
                .map_or(Pixels::ZERO, |line| line.width());
            let mut shift = input.shift;
            if cursor_at.x - shift > room {
                shift = cursor_at.x - room;
            }
            if cursor_at.x < shift {
                shift = cursor_at.x;
            }
            shift
                .min((widest - room).max(Pixels::ZERO))
                .max(Pixels::ZERO)
        };
        let origin = bounds.origin - point(shift, Pixels::ZERO);
        let (selection, cursor) = if cut.is_some() {
            (Vec::new(), None)
        } else if selected.is_empty() || input.content.is_empty() {
            (
                Vec::new(),
                Some(fill(
                    Bounds::new(origin + cursor_at, size(px(1.5), shaped.line_height)),
                    theme.primary,
                )),
            )
        } else {
            (
                shaped
                    .rows(
                        &(input.shown(selected.start)..input.shown(selected.end)),
                        bounds.size.width,
                    )
                    .into_iter()
                    .map(|row| fill(Bounds::new(origin + row.origin, row.size), theme.selection))
                    .collect(),
                None,
            )
        };
        self.input.update(cx, |input, _| input.shift = shift);
        PrepaintState {
            shaped: Some(shaped),
            cursor,
            selection,
            shift,
            cut,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let shown = focus_handle.is_focused(window) && window.is_window_active();
        self.input
            .update(cx, |input, cx| input.keep_plain_keys(shown, window, cx));
        let Some(shaped) = prepaint.shaped.take() else {
            return;
        };
        let mask = ContentMask {
            bounds: Bounds::new(
                bounds.origin - point(px(2.), Pixels::ZERO),
                size(bounds.size.width + px(4.), bounds.size.height),
            ),
        };
        window.with_content_mask(Some(mask), |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(selection)
            }
            let mut top = bounds.top();
            for line in &prepaint.cut.as_ref().unwrap_or(&shaped).lines {
                let _ = line.paint(
                    point(bounds.left() - prepaint.shift, top),
                    shaped.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                top += line.size(shaped.line_height).height;
            }
            if shown && let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });

        let followed = self.input.update(cx, |input, _cx| {
            let cursor = (
                input.content.clone(),
                input.cursor_offset(),
                bounds.size.width,
            );
            let moved = input.multiline
                && input.followed.as_ref() != Some(&cursor)
                && input.follow(&shaped, bounds);
            if moved {
                input.followed = Some(cursor);
            }
            input.last_layout = Some(shaped);
            input.last_bounds = Some(bounds);
            moved
        });
        if followed {
            window.request_animation_frame();
        }
    }
}

impl TextInput {
    pub(super) fn display(&self, window: &Window) -> (SharedString, Vec<TextRun>, Pixels) {
        let style = window.text_style();
        let theme = Theme::of(window);
        let (text, color) = if self.content.is_empty() {
            (self.placeholder.clone(), theme.muted.into())
        } else if self.dotted() {
            (
                SharedString::from(DOT.to_string().repeat(self.content.chars().count())),
                style.color,
            )
        } else {
            (self.content.clone(), style.color)
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let marked = self
            .marked_range
            .as_ref()
            .map(|marked| self.shown(marked.start)..self.shown(marked.end));
        let runs = match marked.as_ref() {
            Some(marked) => [
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: text.len() - marked.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            None => vec![run],
        };
        (text, runs, style.font_size.to_pixels(window.rem_size()))
    }
}
