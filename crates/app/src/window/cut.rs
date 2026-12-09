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

const ELLIPSIS: &str = "…";

/// `text` laid out as [`prose`], with room kept at the end of every line for a "…" that follows
/// the last word of the first line when the text goes on past it. Clip it to one line to show a
/// cut line whose words sit exactly where they sit when the whole text shows, so the two never
/// part while one turns into the other. `mark` is how strongly the "…" shows, from 0 to 1.
pub(crate) fn cut(text: &str, mark: f32) -> Cut {
    Cut {
        child: prose(text).into_any_element(),
        mark,
    }
}

/// See [`cut`].
pub(crate) struct Cut {
    child: AnyElement,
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
        let (end, top) = first_line_end(&words)?;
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

fn first_line_end(words: &[[f32; 4]]) -> Option<(f32, f32)> {
    let top = words.iter().map(|[_, y, _, _]| *y).reduce(f32::min)?;
    let on_first = |y: f32| y <= top + LINE_SLACK;
    if words.iter().all(|[_, y, _, _]| on_first(*y)) {
        return None;
    }
    let end = words
        .iter()
        .filter(|[_, y, _, _]| on_first(*y))
        .map(|[x, _, width, _]| x + width)
        .fold(0., f32::max);
    Some((end, top))
}

const LINE_SLACK: f32 = 0.5;

#[cfg(test)]
#[path = "cut.test.rs"]
mod tests;
