use std::cell::RefCell;
use std::hash::DefaultHasher;
use std::hash::Hash;
use std::hash::Hasher;

use gpui::AnyElement;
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
use gpui::Refineable;
use gpui::Style;
use gpui::StyleRefinement;
use gpui::Styled;
use gpui::Window;
use gpui::point;
use gpui::px;
use gpui::relative;
use gpui::size;

use crate::window::topped::Widest;

/// Which edge of its room a [`hug`] keeps to when it is narrower than the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edge {
    Start,
    End,
}

/// `child` drawn only as wide as its longest line, so a bubble whose words wrap ends where its
/// widest line ends and not at the edge of its room. Wrap each word of `child` in [`placed`].
/// Style the room it may take, such as `max_w`, on the hug and every other style, such as its
/// padding and fill, on `child`. `content` is what `child` shows: the width is found again when
/// it, the room or the text scale changes.
///
/// The hug itself always takes the whole room, so its room never depends on `child`: a box as
/// wide as its words is rounded to the display's pixels, and at a scale such as 125% that can
/// round below what the words take, so the last word breaks onto a line of its own.
///
/// `child` is drawn as the window's layout placed it, at the width found, so what follows the hug
/// always starts below all of `child`. The width is found with layouts of `child` alone, and
/// those see the room rounded to the display's pixels, up to half a pixel narrower than the room
/// the window's layout gave: a line that just fits there breaks in them. So the width found only
/// reaches the window's layout in the next frame, and the frame that finds it draws `child` as
/// its layouts placed it.
pub(crate) fn hug(
    id: impl Into<ElementId>,
    content: impl Hash,
    edge: Edge,
    child: impl IntoElement,
) -> Hug {
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    Hug {
        id: id.into(),
        content: hasher.finish(),
        edge,
        fills: false,
        least: px(0.),
        widest: None,
        style: StyleRefinement::default().w_full(),
        child: child.into_any_element(),
    }
}

/// See [`hug`].
pub(crate) struct Hug {
    id: ElementId,
    content: u64,
    edge: Edge,
    fills: bool,
    least: Pixels,
    widest: Option<Widest>,
    style: StyleRefinement,
    child: AnyElement,
}

impl Hug {
    /// Takes the whole room once `child` wraps, and hugs it only while it is one line.
    pub(crate) fn filling_once_wrapped(mut self) -> Self {
        self.fills = true;
        self
    }

    /// Is never narrower than `least`, as far as the room goes.
    pub(crate) fn at_least(mut self, least: Pixels) -> Self {
        self.least = least;
        self
    }

    /// Tells `widest`, each time the hug is drawn, how wide `child` came out.
    pub(crate) fn telling(mut self, widest: &Widest) -> Self {
        self.widest = Some(widest.clone());
        self
    }

    fn tell(&self, width: Pixels) {
        if let Some(widest) = &self.widest {
            widest.take_in(width);
        }
    }
}

impl Edge {
    fn shift(self, room: Pixels, width: Pixels) -> Pixels {
        match self {
            Edge::Start => px(0.),
            Edge::End => room - width,
        }
    }
}

/// What a [`Hug`] asked the window's layout for: the box `child` sits in at the width found last,
/// the pieces placed in `child`, and that width.
pub(crate) struct Laid {
    fit: LayoutId,
    placed: Vec<LayoutId>,
    fitted: Option<Fitted>,
}

#[derive(Clone, Copy, PartialEq)]
struct Fitted {
    content: u64,
    room: Pixels,
    rem: Pixels,
    scale: f32,
    width: Pixels,
}

impl Styled for Hug {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for Hug {
    type RequestLayoutState = Laid;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let (child, placed) = placing(|| self.child.request_layout(window, cx));
        let id = id.expect("a hug has an id");
        let fitted = window.with_element_state(id, |kept: Option<Option<Fitted>>, _| {
            let fitted = kept.flatten();
            (fitted, fitted)
        });
        let mut fit = Style::default();
        if let Some(fitted) = fitted {
            fit.size.width = fitted.width.max(self.least).into();
            fit.max_size.width = relative(1.).into();
        }
        let fit = window.request_layout(fit, [child], cx);
        let mut style = Style::default();
        style.refine(&self.style);
        let laid = Laid {
            fit,
            placed,
            fitted,
        };
        (window.request_layout(style, [fit], cx), laid)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let room = bounds.size.width;
        let content = self.content;
        let rem = window.rem_size();
        let scale = window.scale_factor();
        let key = (content, room, rem, scale);
        if let Some(fitted) = laid.fitted
            && (fitted.content, fitted.room, fitted.rem, fitted.scale) == key
        {
            let width = window.layout_bounds(laid.fit).size.width;
            self.tell(width);
            window.with_element_offset(point(self.edge.shift(room, width), px(0.)), |window| {
                self.child.prepaint(window, cx);
            });
            return;
        }
        let placed = &laid.placed;
        let child = &mut self.child;
        let mut layout_at = |width: f32, window: &mut Window, cx: &mut App| {
            let space = size(
                AvailableSpace::Definite(px(width)),
                AvailableSpace::MaxContent,
            );
            child.layout_as_root(space, window, cx);
            let origin = bounds.origin;
            placed
                .iter()
                .map(|id| {
                    let at = window.layout_bounds(*id);
                    let from = at.origin - origin;
                    [from.x, from.y, at.size.width, at.size.height].map(f32::from)
                })
                .collect::<Vec<_>>()
        };
        let wide = layout_at(f32::from(room), window, cx);
        let width = if self.fills && !one_row(&wide) {
            room
        } else {
            let reach = wide.iter().map(|[x, _, w, _]| x + w).fold(0., f32::max);
            px(narrowest(f32::from(room), reach, |width| {
                same(&layout_at(width, window, cx), &wide)
            }))
        };
        let id = id.expect("a hug has an id");
        window.with_element_state(id, |_: Option<Option<Fitted>>, _| {
            let fitted = Fitted {
                content,
                room,
                rem,
                scale,
                width,
            };
            ((), Some(fitted))
        });
        let width = width.max(self.least).min(room);
        layout_at(f32::from(width), window, cx);
        self.tell(width);
        window.with_element_offset(point(self.edge.shift(room, width), px(0.)), |window| {
            self.child.prepaint(window, cx);
        });
        window.defer(cx, |window, _| window.refresh());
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
        self.child.paint(window, cx);
    }
}

/// `element` as one of the pieces a [`hug`] around it keeps on their lines: the hug is as narrow
/// as it can be while no placed piece moves. Place each word of wrapped text.
pub(crate) fn placed(element: impl IntoElement) -> Placed {
    Placed {
        child: element.into_any_element(),
    }
}

/// See [`placed`].
pub(crate) struct Placed {
    child: AnyElement,
}

impl Element for Placed {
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
        let id = self.child.request_layout(window, cx);
        PLACED.with_borrow_mut(|placed| {
            if let Some(open) = placed.last_mut() {
                open.push(id);
            }
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.child.prepaint(window, cx);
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
        self.child.paint(window, cx);
    }
}

/// Lays out what `layout` asks for and gives the pieces [`placed`] in it, for an element that
/// reads where the words of its child landed.
pub(crate) fn placing(layout: impl FnOnce() -> LayoutId) -> (LayoutId, Vec<LayoutId>) {
    PLACED.with_borrow_mut(|placed| placed.push(Vec::new()));
    let id = layout();
    let placed = PLACED
        .with_borrow_mut(Vec::pop)
        .expect("the list is open while the child asks for layout");
    (id, placed)
}

thread_local! {
    static PLACED: RefCell<Vec<Vec<LayoutId>>> = const { RefCell::new(Vec::new()) };
}

fn same(these: &[[f32; 4]], those: &[[f32; 4]]) -> bool {
    these.len() == those.len()
        && these
            .iter()
            .flatten()
            .zip(those.iter().flatten())
            .all(|(this, that)| (this - that).abs() <= FLOAT_SLACK)
}

fn one_row(pieces: &[[f32; 4]]) -> bool {
    let lowest_top = pieces.iter().map(|[_, y, _, _]| *y).fold(0., f32::max);
    pieces.iter().all(|[_, y, _, h]| y + h > lowest_top)
}

/// The narrowest width, at most `room`, at which something that wraps is laid out as it is at
/// `room`, which `same_at` tells: the width of its longest line. Laid out any narrower, that line
/// breaks. `reach` is where its rightmost piece ends at `room`, so it breaks at any width short
/// of it. Whole widths are tried up from there, in growing steps, since the answer is `reach`
/// and the padding after it.
pub(crate) fn narrowest(room: f32, reach: f32, mut same_at: impl FnMut(f32) -> bool) -> f32 {
    let widest = room.ceil() - 1.;
    let mut low = (reach.ceil() - 1.).max(0.);
    let mut step = 1.;
    let mut high = loop {
        let tried = (low + step).min(widest);
        if tried <= low {
            return room;
        }
        if same_at(tried) {
            break tried;
        }
        low = tried;
        step *= 2.;
    };
    while high - low > 1. {
        let middle = ((low + high) / 2.).floor();
        if same_at(middle) {
            high = middle;
        } else {
            low = middle;
        }
    }
    high
}

const FLOAT_SLACK: f32 = 0.01;

#[cfg(test)]
#[path = "hug.test.rs"]
mod tests;
