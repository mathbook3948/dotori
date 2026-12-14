use crate::window::zoom::pt;
use gpui::App;
use gpui::AvailableSpace;
use gpui::Bounds;
use gpui::Element;
use gpui::ElementId;
use gpui::GlobalElementId;
use gpui::InspectorElementId;
use gpui::IntoElement;
use gpui::LayoutId;
use gpui::Pixels;
use gpui::ShapedLine;
use gpui::SharedString;
use gpui::Style;
use gpui::TextStyle;
use gpui::Window;
use gpui::px;
use gpui::size;

const ELLIPSIS: &str = "…";

/// The text on one line, with its line breaks read as spaces, in the text style around it.
/// It ends in "…" when it is wider than the width it is laid out at. The line is cut when it is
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
    Line { text }
}

/// See [`line`].
pub(crate) struct Line {
    text: SharedString,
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
                    AvailableSpace::MinContent => pt(0.),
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
        let whole = shape(self.text.clone(), &style, font_size, window);
        let ellipsis = shape(
            SharedString::new_static(ELLIPSIS),
            &style,
            font_size,
            window,
        )
        .width;
        let shown = match kept(&self.text, whole.width, bounds.size.width, ellipsis, |x| {
            whole.index_for_x(x).unwrap_or(whole.len())
        }) {
            None => whole,
            Some(kept) => shape(
                format!("{kept}{ELLIPSIS}").into(),
                &style,
                font_size,
                window,
            ),
        };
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
            shown.paint(bounds.origin, height, window, cx).ok();
        }
    }
}

fn whole_pixels(width: Pixels, scale: f32) -> Pixels {
    px((f32::from(width) * scale).ceil() / scale)
}

fn shape(text: SharedString, style: &TextStyle, font_size: Pixels, window: &Window) -> ShapedLine {
    let run = style.to_run(text.len());
    window
        .text_system()
        .shape_line(text, font_size, &[run], None)
}

fn kept(
    text: &str,
    width: Pixels,
    room: Pixels,
    ellipsis: Pixels,
    index_at: impl Fn(Pixels) -> usize,
) -> Option<&str> {
    if width <= room {
        return None;
    }
    let at = index_at((room - ellipsis).max(pt(0.)));
    let at = (0..=at.min(text.len()))
        .rev()
        .find(|at| text.is_char_boundary(*at))
        .unwrap_or(0);
    Some(text[..at].trim_end())
}

#[cfg(test)]
#[path = "line.test.rs"]
mod tests;
