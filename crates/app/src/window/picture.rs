//! A picture looked at large, over the whole window on a scrim: one of the pictures that wait in
//! the composer or that went with a message. The owner zooms into it, drags it, goes to the
//! pictures beside it, opens it in another app, and closes it with Escape or a press outside it.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::App;
use gpui::Bounds;
use gpui::ClickEvent;
use gpui::Context;
use gpui::EventEmitter;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::ImageSource;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::ObjectFit;
use gpui::Pixels;
use gpui::Point;
use gpui::RenderImage;
use gpui::ScrollWheelEvent;
use gpui::Size;
use gpui::Task;
use gpui::Transformation;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::img;
use gpui::percentage;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::size;
use gpui::svg;

use crate::window::attach;
use crate::window::chrome::TOP_HEIGHT;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_RIGHT_ICON;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::MINUS_ICON;
use crate::window::icons::OPEN_ICON;
use crate::window::icons::PLUS_ICON;
use crate::window::motion::Animate;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::parts::ICON_BUTTON_ICON;
use crate::window::parts::ICON_BUTTON_SIDE;
use crate::window::parts::icon_button;
use crate::window::parts::tip;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

const SIDE: f32 = 64.;
const FOOT: f32 = 60.;
const EDGE: f32 = 12.;
const MOST: f32 = 4.;
const CLOSER: f32 = 2.;
const ZOOM_STEP: f32 = 1.25;
const FITS_UNDER: f32 = 1.02;
const DRAG_FROM: f32 = 4.;
const LINE: f32 = 20.;

/// The owner closed the picture.
pub(crate) struct Closed;

/// How the owner looks at a picture: `zoom` times as large as it fits the window, its middle
/// `shift` away from where it lies when it fits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    zoom: f32,
    shift: Point<Pixels>,
}

fn frame(room: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(
        room.origin + point(px(SIDE), px(TOP_HEIGHT)),
        size(
            (room.size.width - px(2. * SIDE)).max(px(1.)),
            (room.size.height - px(TOP_HEIGHT + FOOT)).max(px(1.)),
        ),
    )
}

fn fitted(natural: Size<Pixels>, room: Bounds<Pixels>) -> Size<Pixels> {
    let frame = frame(room).size;
    let scale = (frame.width / natural.width)
        .min(frame.height / natural.height)
        .min(1.);
    size(natural.width * scale, natural.height * scale)
}

impl Look {
    pub(crate) const FITTED: Self = Self {
        zoom: 1.,
        shift: Point {
            x: Pixels::ZERO,
            y: Pixels::ZERO,
        },
    };

    /// Whether the picture is larger than it fits.
    pub(crate) fn close(self) -> bool {
        self.zoom > 1.
    }

    fn most(natural: Size<Pixels>, room: Bounds<Pixels>) -> f32 {
        (MOST * (natural.width / fitted(natural, room).width)).max(1.)
    }

    fn closer(natural: Size<Pixels>, room: Bounds<Pixels>) -> f32 {
        (natural.width / fitted(natural, room).width)
            .max(CLOSER)
            .min(Self::most(natural, room))
    }

    /// Where the picture lies in the window.
    pub(crate) fn placed(self, natural: Size<Pixels>, room: Bounds<Pixels>) -> Bounds<Pixels> {
        let fitted = fitted(natural, room);
        Bounds::centered_at(
            frame(room).center() + self.shift,
            size(fitted.width * self.zoom, fitted.height * self.zoom),
        )
    }

    fn kept_in(self, natural: Size<Pixels>, room: Bounds<Pixels>) -> Self {
        if self.zoom < FITS_UNDER {
            return Self::FITTED;
        }
        let frame = frame(room).size;
        let shown = self.placed(natural, room).size;
        let within = |shift: Pixels, shown: Pixels, frame: Pixels| {
            let slack = ((shown - frame) / 2.).max(Pixels::ZERO);
            shift.clamp(-slack, slack)
        };
        Self {
            zoom: self.zoom,
            shift: point(
                within(self.shift.x, shown.width, frame.width),
                within(self.shift.y, shown.height, frame.height),
            ),
        }
    }

    /// The picture `by` times as large, with what is under `around` staying there. It gets no
    /// smaller than it fits and no larger than a few times its own pixels.
    pub(crate) fn zoomed(
        self,
        by: f32,
        around: Point<Pixels>,
        natural: Size<Pixels>,
        room: Bounds<Pixels>,
    ) -> Self {
        let zoom = (self.zoom * by).clamp(1., Self::most(natural, room));
        let middle = frame(room).center();
        let from = around - middle - self.shift;
        let grown = zoom / self.zoom;
        Self {
            zoom,
            shift: around - middle - point(from.x * grown, from.y * grown),
        }
        .kept_in(natural, room)
    }

    /// The picture dragged `by`, never so far that it leaves room it could fill.
    pub(crate) fn moved(
        self,
        by: Point<Pixels>,
        natural: Size<Pixels>,
        room: Bounds<Pixels>,
    ) -> Self {
        Self {
            zoom: self.zoom,
            shift: self.shift + by,
        }
        .kept_in(natural, room)
    }

    /// What a press on the picture turns to: closer in around `at` while the picture fits, and
    /// back to fitting once it is closer.
    pub(crate) fn pressed(
        self,
        at: Point<Pixels>,
        natural: Size<Pixels>,
        room: Bounds<Pixels>,
    ) -> Self {
        if self.close() {
            Self::FITTED
        } else {
            self.zoomed(Self::closer(natural, room), at, natural, room)
        }
    }
}

struct Held {
    from: Point<Pixels>,
    look: Look,
    dragged: bool,
}

/// The pictures the owner looks at, one at a time.
pub(crate) struct PictureView {
    pictures: Vec<PathBuf>,
    at: usize,
    shown: Option<(usize, Arc<RenderImage>)>,
    spent: Vec<Arc<RenderImage>>,
    look: Look,
    held: Option<Held>,
    room: Bounds<Pixels>,
    focus: FocusHandle,
    _reading: Option<Task<()>>,
}

impl EventEmitter<Closed> for PictureView {}

impl Focusable for PictureView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PictureView {
    /// The view of `pictures`, opened on the one at `at`.
    pub(crate) fn new(pictures: Vec<PathBuf>, at: usize, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            at: at.min(pictures.len().saturating_sub(1)),
            pictures,
            shown: None,
            spent: Vec::new(),
            look: Look::FITTED,
            held: None,
            room: Bounds::default(),
            focus: cx.focus_handle(),
            _reading: None,
        };
        view.read(cx);
        view
    }

    /// The picture the owner is looking at.
    pub(crate) fn picture(&self) -> Option<&Path> {
        self.pictures.get(self.at).map(PathBuf::as_path)
    }

    /// How the owner looks at it.
    #[cfg(test)]
    pub(crate) fn look(&self) -> Look {
        self.look
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let at = self.at;
        let Some(path) = self.pictures.get(at).cloned() else {
            return;
        };
        self._reading = Some(cx.spawn(async move |view, cx| {
            let read = path.clone();
            let whole = cx
                .background_spawn(async move { attach::whole(&read) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.at != at {
                    return;
                }
                match whole {
                    Some(whole) => {
                        view.spent
                            .extend(view.shown.replace((at, whole)).map(|(_, old)| old));
                        view.look = Look::FITTED;
                        view.held = None;
                    }
                    None => {
                        cx.open_with_system(&path);
                        match &view.shown {
                            Some((shown, _)) => view.at = *shown,
                            None => cx.emit(Closed),
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let to = self
            .at
            .saturating_add_signed(by)
            .min(self.pictures.len().saturating_sub(1));
        if to != self.at {
            self.at = to;
            self.read(cx);
            cx.notify();
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(Closed);
    }

    /// Lets the display forget the pictures this view drew, which it otherwise keeps for as
    /// long as the window lives.
    pub(crate) fn forget(&mut self, window: &mut Window) {
        for picture in self
            .spent
            .drain(..)
            .chain(self.shown.take().map(|(_, picture)| picture))
        {
            let _ = window.drop_image(picture);
        }
    }

    fn natural(&self, window: &Window) -> Option<Size<Pixels>> {
        let (_, picture) = self.shown.as_ref()?;
        let pixels = picture.size(0);
        let scale = window.scale_factor();
        Some(size(
            px(pixels.width.0 as f32 / scale),
            px(pixels.height.0 as f32 / scale),
        ))
    }

    fn placed(&self, window: &Window) -> Option<(Size<Pixels>, Bounds<Pixels>)> {
        let natural = self.natural(window)?;
        (self.room.size.width > Pixels::ZERO)
            .then(|| (natural, self.look.placed(natural, self.room)))
    }

    fn zoom(&mut self, by: f32, around: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if let Some(natural) = self.natural(window) {
            self.look = self.look.zoomed(by, around, natural, self.room);
            cx.notify();
        }
    }

    fn down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        match self.placed(window) {
            Some((_, placed)) if placed.contains(&event.position) => {
                self.held = Some(Held {
                    from: event.position,
                    look: self.look,
                    dragged: false,
                });
            }
            _ => self.close(cx),
        }
    }

    fn drag(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(natural) = self.natural(window) else {
            return;
        };
        let Some(held) = &mut self.held else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.held = None;
            return;
        }
        let by = event.position - held.from;
        if !held.dragged && by.x.abs().max(by.y.abs()) < px(DRAG_FROM) {
            return;
        }
        held.dragged = true;
        let look = held.look.moved(by, natural, self.room);
        if look != self.look {
            self.look = look;
            cx.notify();
        }
    }

    fn up(&mut self, event: &MouseUpEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(held) = self.held.take() else {
            return;
        };
        if held.dragged {
            return;
        }
        if let Some(natural) = self.natural(window) {
            self.look = self.look.pressed(event.position, natural, self.room);
            cx.notify();
        }
    }

    fn wheel(&mut self, event: &ScrollWheelEvent, window: &Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(natural) = self.natural(window) else {
            return;
        };
        let delta = event.delta.pixel_delta(px(LINE));
        let turned = !event.delta.precise();
        let look = if turned || event.modifiers.secondary() || event.modifiers.control {
            let by = (f32::from(delta.y) / 240.).exp();
            self.look.zoomed(by, event.position, natural, self.room)
        } else {
            self.look.moved(delta, natural, self.room)
        };
        if look != self.look {
            self.look = look;
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let middle = frame(self.room).center();
        match event.keystroke.key.as_str() {
            "escape" => self.close(cx),
            "left" => self.step(-1, cx),
            "right" => self.step(1, cx),
            "+" | "=" => self.zoom(ZOOM_STEP, middle, window, cx),
            "-" => self.zoom(1. / ZOOM_STEP, middle, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn bar(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let chat = &words().chat;
        let common = &words().common;
        let path = self.picture().map(Path::to_path_buf);
        div()
            .id("picture-bar")
            .occlude()
            .flex()
            .gap_0p5()
            .p_1()
            .rounded_lg()
            .card(theme)
            .child(
                icon_button("picture-zoom-out", MINUS_ICON, common.zoom_out, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        let middle = frame(view.room).center();
                        view.zoom(1. / ZOOM_STEP, middle, window, cx);
                    })),
            )
            .child(
                icon_button("picture-zoom-in", PLUS_ICON, common.zoom_in, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                        let middle = frame(view.room).center();
                        view.zoom(ZOOM_STEP, middle, window, cx);
                    })),
            )
            .child(
                icon_button(
                    "picture-elsewhere",
                    OPEN_ICON,
                    chat.picture_elsewhere,
                    theme,
                )
                .in_tab_order(theme)
                .on_click(move |_: &ClickEvent, _, cx| {
                    if let Some(path) = &path {
                        cx.open_with_system(path);
                    }
                }),
            )
            .child(
                icon_button("picture-close", CLOSE_ICON, words().screen.close, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.close(cx))),
            )
    }

    fn beside(&self, theme: &Theme, by: isize, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let there = if by < 0 {
            self.at > 0
        } else {
            self.at + 1 < self.pictures.len()
        };
        let (id, name) = if by < 0 {
            ("picture-before", words().chat.picture_before)
        } else {
            ("picture-after", words().chat.picture_after)
        };
        let side = ICON_BUTTON_SIDE + 8.;
        there.then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .map(|place| {
                    if by < 0 {
                        place.left(px(EDGE))
                    } else {
                        place.right(px(EDGE))
                    }
                })
                .flex()
                .items_center()
                .child(
                    div()
                        .id(id)
                        .debug_selector(move || id.to_owned())
                        .occlude()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(side))
                        .rounded_full()
                        .card(theme)
                        .cursor_pointer()
                        .hover(|button| button.bg(theme.bubble))
                        .tooltip(tip(vec![name.into()]))
                        .child(
                            svg()
                                .path(CHEVRON_RIGHT_ICON)
                                .size(px(ICON_BUTTON_ICON))
                                .text_color(theme.muted)
                                .when(by < 0, |icon| {
                                    icon.with_transformation(Transformation::rotate(percentage(
                                        0.5,
                                    )))
                                }),
                        )
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            view.step(by, cx);
                        })),
                )
        })
    }
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus);
        }
        for picture in self.spent.drain(..) {
            let _ = window.drop_image(picture);
        }
        let theme = Theme::of(window);
        let placed = self.placed(window);
        let picture = self
            .shown
            .as_ref()
            .map(|(_, picture)| Arc::clone(picture))
            .zip(placed)
            .map(|(picture, (_, placed))| {
                let fits = !self.look.close();
                let top = placed.origin.y - self.room.origin.y;
                div()
                    .debug_selector(|| String::from("picture"))
                    .absolute()
                    .left(placed.origin.x - self.room.origin.x)
                    .top(top)
                    .w(placed.size.width)
                    .h(placed.size.height)
                    .when(fits, |picture| picture.rounded_lg())
                    .lifted(&theme)
                    .cursor_pointer()
                    .child(
                        img(ImageSource::Render(picture))
                            .size_full()
                            .when(fits, |picture| picture.rounded_lg())
                            .object_fit(ObjectFit::Fill),
                    )
                    .animate("picture", MESSAGE_ENTER.animation(), move |picture, t| {
                        picture.opacity(t).top(top + px(RISE * (1. - t)))
                    })
            });
        let this = cx.entity();
        div()
            .id("picture-view")
            .debug_selector(|| String::from("picture-view"))
            .occlude()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .track_focus(&self.focus)
            .holds_tabs(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_move(
                cx.listener(|view, event: &MouseMoveEvent, window, cx| {
                    view.drag(event, window, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, window, cx| view.up(event, window, cx)),
            )
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, window, cx| {
                view.wheel(event, window, cx)
            }))
            .child(div().absolute().inset_0().bg(theme.scrim).animate(
                "picture-scrim",
                MESSAGE_ENTER.animation(),
                |scrim, t| scrim.opacity(t),
            ))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        this.update(cx, |view, cx| {
                            if view.room != bounds {
                                view.room = bounds;
                                cx.notify();
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(picture)
            .children(self.beside(&theme, -1, cx))
            .children(self.beside(&theme, 1, cx))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(EDGE))
                    .flex()
                    .justify_center()
                    .child(self.bar(&theme, cx)),
            )
    }
}

#[cfg(test)]
#[path = "picture.test.rs"]
mod tests;
