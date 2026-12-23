use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::App;
use gpui::AvailableSpace;
use gpui::Bounds;
use gpui::Element;
use gpui::ElementId;
use gpui::GlobalElementId;
use gpui::Hsla;
use gpui::InspectorElementId;
use gpui::IntoElement;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::ShapedLine;
use gpui::SharedString;
use gpui::Style;
use gpui::TextRun;
use gpui::TextStyle;
use gpui::Window;
use gpui::px;
use gpui::size;
use unicode_segmentation::UnicodeSegmentation;

const ELLIPSIS: &str = "…";

/// Where a line too wide for its room loses its letters to "…".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Elide {
    /// From the end, for words read from the start.
    #[default]
    End,
    /// From the middle, for a path: its last part, the file or folder it names, stays whole
    /// while it fits, and the start keeps what room is left.
    Path,
}

/// The text on one line, with its line breaks read as spaces, in the text style around it.
/// It loses letters to "…" when it is wider than the width it is laid out at, from the end
/// unless [`Line::elide`] says otherwise. The line is cut when it is
/// painted, at its final width, so it never shows a glyph cut in half however often the layout
/// measured it before. It asks for its width rounded up to whole device pixels, because the
/// layout rounds each box's edges to them and would otherwise make the box a fraction of a pixel
/// narrower than the text, cutting its last letters. Give it a width from its row, such as
/// `flex_1` with `min_w_0`: laid out at its smallest it shows only the "…".
pub(crate) fn line(text: impl Into<SharedString>) -> Line {
    let text = text.into();
    let text = if text.contains(['\n', '\r']) {
        SharedString::from(text.replace(['\n', '\r'], " "))
    } else {
        text
    };
    Line {
        text,
        elide: Elide::End,
        marks: Vec::new(),
        ink: None,
        shortened: Shortened::default(),
    }
}

/// Whether a line lost letters to "…" where it was last drawn.
#[derive(Clone, Default)]
pub(crate) struct Shortened(Rc<Cell<bool>>);

impl Shortened {
    pub(crate) fn get(&self) -> bool {
        self.0.get()
    }
}

/// See [`line`].
pub(crate) struct Line {
    text: SharedString,
    elide: Elide,
    marks: Vec<Range<usize>>,
    ink: Option<Hsla>,
    shortened: Shortened,
}

impl Line {
    /// Where the line loses letters when it is too wide.
    pub(crate) fn elide(self, elide: Elide) -> Self {
        Self { elide, ..self }
    }

    /// Draws `ink` behind the parts of the text at `places`, which are in order and apart, as far
    /// as a line that loses letters from its end still shows them.
    pub(crate) fn marked(self, places: Vec<Range<usize>>, ink: Hsla) -> Self {
        Self {
            marks: places,
            ink: Some(ink),
            ..self
        }
    }

    /// Notes in `shortened`, each time the line is drawn, whether it lost letters.
    pub(crate) fn noting(self, shortened: &Shortened) -> Self {
        Self {
            shortened: shortened.clone(),
            ..self
        }
    }

    fn runs(&self, style: &TextStyle, shown: &str, kept: usize) -> Vec<TextRun> {
        let mut runs = Vec::with_capacity(self.marks.len() * 2 + 1);
        let mut at = 0;
        for place in &self.marks {
            let (from, to) = (place.start.min(kept), place.end.min(kept));
            if from >= to {
                break;
            }
            runs.push(style.to_run(from - at));
            runs.push(TextRun {
                background_color: self.ink,
                ..style.to_run(to - from)
            });
            at = to;
        }
        runs.push(style.to_run(shown.len() - at));
        runs.retain(|run| run.len > 0);
        runs
    }
}

impl IntoElement for Line {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Option<(ShapedLine, Pixels)>;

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
        let text = self.text.clone();
        let style = window.text_style();
        let height = window.line_height();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let layout =
            window.request_measured_layout(Style::default(), move |known, available, window, _| {
                let whole = whole_pixels(
                    shape(text.clone(), &style, font_size, window).width,
                    window.scale_factor(),
                );
                let width = known.width.unwrap_or(match available.width {
                    AvailableSpace::Definite(room) => whole.min(room),
                    AvailableSpace::MinContent => px(0.),
                    AvailableSpace::MaxContent => whole,
                });
                size(width, height)
            });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let run = style.to_run(self.text.len());
        let cut = fitted(
            &self.text,
            &run,
            font_size,
            bounds.size.width,
            self.elide,
            window,
        );
        self.shortened.0.set(cut.is_some());
        let kept = cut
            .as_ref()
            .map_or(self.text.len(), |cut| cut.len() - ELLIPSIS.len());
        let shown = cut.unwrap_or_else(|| self.text.clone());
        let runs = self.runs(&style, &shown, kept);
        let shown = window
            .text_system()
            .shape_line(shown, font_size, &runs, None);
        Some((shown, window.line_height()))
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        shown: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some((shown, height)) = shown.take() {
            shown
                .paint_background(bounds.origin, height, window, cx)
                .ok();
            shown.paint(bounds.origin, height, window, cx).ok();
        }
    }
}

fn whole_pixels(width: Pixels, scale: f32) -> Pixels {
    px((f32::from(width) * scale).ceil() / scale)
}

/// How wide `text`, which has no line breaks, is when shaped in `run` at `font_size`, rounded up
/// to whole device pixels.
pub(crate) fn whole_width(text: &str, run: &TextRun, font_size: Pixels, window: &Window) -> Pixels {
    let shaped = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        font_size,
        std::slice::from_ref(run),
        None,
    );
    whole_pixels(shaped.width, window.scale_factor())
}

fn shape(text: SharedString, style: &TextStyle, font_size: Pixels, window: &Window) -> ShapedLine {
    let run = style.to_run(text.len());
    window
        .text_system()
        .shape_line(text, font_size, &[run], None)
}

/// The text as it fits in `room` when shaped in `run` at `font_size`: `None` when it fits
/// whole, else what `elide` keeps of it around "…".
pub(crate) fn fitted(
    text: &SharedString,
    run: &TextRun,
    font_size: Pixels,
    room: Pixels,
    elide: Elide,
    window: &Window,
) -> Option<SharedString> {
    let system = window.text_system();
    let whole = system.shape_line(
        text.clone(),
        font_size,
        &[TextRun {
            len: text.len(),
            ..run.clone()
        }],
        None,
    );
    let ellipsis = system
        .shape_line(
            SharedString::new_static(ELLIPSIS),
            font_size,
            &[TextRun {
                len: ELLIPSIS.len(),
                ..run.clone()
            }],
            None,
        )
        .width;
    kept(text, whole.width, room, ellipsis, elide, |at| {
        whole.x_for_index(at)
    })
    .map(|(head, tail)| SharedString::from(format!("{head}{ELLIPSIS}{tail}")))
}

fn kept(
    text: &str,
    width: Pixels,
    room: Pixels,
    ellipsis: Pixels,
    elide: Elide,
    x_at: impl Fn(usize) -> Pixels,
) -> Option<(&str, &str)> {
    if width <= room {
        return None;
    }
    let left = (room - ellipsis).max(px(0.));
    let tail_room = match elide {
        Elide::End => px(0.),
        Elide::Path => {
            let name = text
                .trim_end_matches(['/', '\\'])
                .rfind(['/', '\\'])
                .map_or(0, |at| at + 1);
            (width - x_at(name)).max(left / 2.).min(left)
        }
    };
    let starts: Vec<usize> = text
        .grapheme_indices(true)
        .map(|(at, _)| at)
        .chain([text.len()])
        .collect();
    let tail_at = match elide {
        Elide::End => text.len(),
        Elide::Path => starts
            .get(starts.partition_point(|at| width - x_at(*at) > tail_room))
            .copied()
            .unwrap_or(text.len()),
    };
    let head_room = left - (width - x_at(tail_at));
    let below = starts.partition_point(|at| *at <= tail_at && x_at(*at) <= head_room);
    let head_at = below.checked_sub(1).map_or(0, |last| starts[last]);
    Some((text[..head_at].trim_end(), text[tail_at..].trim_start()))
}

#[cfg(test)]
#[path = "line.test.rs"]
mod tests;
