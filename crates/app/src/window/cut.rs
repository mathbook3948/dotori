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
use gpui::Point;
use gpui::ShapedLine;
use gpui::SharedString;
use gpui::Style;
use gpui::Window;
use gpui::point;
use gpui::px;

use crate::window::hug::placing;
use crate::window::parts::prose;
use crate::window::parts::words_keeping_spaces;

const ELLIPSIS: &str = "…";
const LINE_SLACK: f32 = 0.5;

/// `text` laid out as [`prose`], with room kept at the end of every line for a "…" that follows
/// the last word of the first line when the text goes on past it. Clip it to one line to show a
/// cut line whose words sit exactly where they sit when the whole text shows, so the two never
/// part while one turns into the other. `mark` is how strongly the "…" shows, from 0 to 1.
pub(crate) fn cut(text: &str, mark: f32) -> Cut {
    Cut {
        child: prose(text).into_any_element(),
        words: text
            .split('\n')
            .map(|paragraph| paragraph.replace('\t', "    "))
            .filter(|paragraph| !paragraph.trim().is_empty())
            .flat_map(|paragraph| words_keeping_spaces(&paragraph))
            .collect(),
        mark,
    }
}

/// See [`cut`].
pub(crate) struct Cut {
    child: AnyElement,
    words: Vec<String>,
    mark: f32,
}

impl IntoElement for Cut {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Cut {
    type RequestLayoutState = Vec<LayoutId>;
    type PrepaintState = Option<(ShapedLine, Point<Pixels>)>;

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
        let room = ellipsis(window, 1.).width;
        let (child, placed) = placing(|| self.child.request_layout(window, cx));
        let mut style = Style::default();
        style.padding.right = room.into();
        (window.request_layout(style, [child], cx), placed)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        placed: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.child.prepaint(window, cx);
        if self.mark <= 0. {
            return None;
        }
        let words: Vec<[f32; 4]> = placed
            .iter()
            .map(|id| {
                let at = window.layout_bounds(*id);
                let from = at.origin - bounds.origin;
                [from.x, from.y, at.size.width, at.size.height].map(f32::from)
            })
            .collect();
        let (last, top) = first_line(&words, f32::from(window.line_height()))?;
        let [x, _, width, height] = words[last];
        let end = if height > f32::from(window.line_height()) + LINE_SLACK {
            x + self
                .words
                .get(last)
                .map_or(width, |word| first_line_width(word, width, window))
        } else {
            x + width
        };
        Some((
            ellipsis(window, self.mark),
            bounds.origin + point(px(end), px(top)),
        ))
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        mark: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        if let Some((mark, at)) = mark.take() {
            mark.paint(at, window.line_height(), window, cx).ok();
        }
    }
}

fn ellipsis(window: &Window, strength: f32) -> ShapedLine {
    let mut style = window.text_style();
    style.color = style.color.opacity(strength);
    let font_size = style.font_size.to_pixels(window.rem_size());
    let run = style.to_run(ELLIPSIS.len());
    window
        .text_system()
        .shape_line(SharedString::new_static(ELLIPSIS), font_size, &[run], None)
}

fn first_line_width(word: &str, room: f32, window: &Window) -> f32 {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let run = style.to_run(word.len());
    let Ok(lines) = window.text_system().shape_text(
        SharedString::from(word.to_owned()),
        font_size,
        &[run],
        Some(px(room)),
        None,
    ) else {
        return room;
    };
    lines
        .first()
        .and_then(|line| {
            let boundary = line.wrap_boundaries.first()?;
            let glyph = line
                .unwrapped_layout
                .runs
                .get(boundary.run_ix)?
                .glyphs
                .get(boundary.glyph_ix)?;
            Some(f32::from(glyph.position.x))
        })
        .unwrap_or(room)
}

fn first_line(words: &[[f32; 4]], line: f32) -> Option<(usize, f32)> {
    let top = words.iter().map(|[_, y, _, _]| *y).reduce(f32::min)?;
    let on_first = |y: f32| y <= top + LINE_SLACK;
    let one_line = |[_, y, _, height]: &[f32; 4]| on_first(*y) && *height <= line + LINE_SLACK;
    if words.iter().all(one_line) {
        return None;
    }
    let last = words
        .iter()
        .enumerate()
        .filter(|(_, [_, y, _, _])| on_first(*y))
        .max_by(|(_, [a, ..]), (_, [b, ..])| a.total_cmp(b))
        .map(|(at, _)| at)?;
    Some((last, top))
}

#[cfg(test)]
#[path = "cut.test.rs"]
mod tests;
