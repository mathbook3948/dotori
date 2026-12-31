//! dotori's browser in a window of its own: the page as it is now, where dotori clicks, and the
//! owner's own mouse and keys once they take it over. Typed text arrives as the OS input method
//! composed it, so every language is handled the same way.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use dotori_link::screen::ScreenLine;
use dotori_mcp::fetch::Url;
use gpui::AnyWindowHandle;
use gpui::App;
use gpui::Bounds;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::ElementInputHandler;
use gpui::Entity;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::ImageSource;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::Pixels;
use gpui::RenderImage;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Task;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::img;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;

use crate::screen_link::Picture;
use crate::screen_link::ScreenLink;
use crate::screen_link::Seen;
use crate::window::chrome::Frame;
use crate::window::focus::TabStopExt;
use crate::window::input::TextInput;
use crate::window::line::line;
use crate::window::motion::now;
use crate::window::parts::lock;
use crate::window::parts::prose;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::ICON_BUTTON_SIDE;
use crate::window::wheel::Wheels;
use crate::words::words;

const ANSWERED_KEPT: usize = 16;
const POINTER_SHOWN: Duration = Duration::from_millis(900);

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Idle,
    Agent,
    Waiting,
    Owner,
}

/// A card dotori's browser shows the owner, as the chat window draws it.
pub(crate) enum CardShown {
    Fill {
        id: u64,
        title: String,
        hint: Option<String>,
        host: String,
        fields: Vec<(u64, String, Entity<TextInput>)>,
        checks: Vec<(u64, String, bool)>,
        submit: (u64, String),
        links: Vec<(u64, String)>,
        keep: Option<CardKeep>,
    },
    LogIn {
        id: u64,
        site: String,
        accounts: Vec<String>,
        chosen: usize,
        host: String,
        path: String,
        trust: bool,
    },
}

/// A login card's offer to keep its account: whether the owner has it ticked, and the field for
/// the id to keep it under when the card has no id field of its own.
#[derive(Clone)]
pub(crate) struct CardKeep {
    pub(crate) on: bool,
    pub(crate) id: Option<Entity<TextInput>>,
}

pub(crate) struct ScreenView {
    picture: Option<Arc<RenderImage>>,
    painted: bool,
    view: Option<String>,
    page: (f64, f64),
    mode: Mode,
    url: Option<SharedString>,
    asked: Option<(u64, SharedString)>,
    error: Option<SharedString>,
    picker: Option<Value>,
    prompted: bool,
    typed: Option<Entity<TextInput>>,
    login: Option<(Entity<TextInput>, Entity<TextInput>)>,
    asked_login: Option<Value>,
    card: Option<Value>,
    card_inputs: Vec<(u64, Entity<TextInput>)>,
    card_checks: Vec<(u64, bool)>,
    card_keep: Option<CardKeep>,
    trust: bool,
    chosen: usize,
    answered: Vec<u64>,
    answered_cards: Vec<u64>,
    focus_login: bool,
    down: bool,
    pointer: Option<(f64, f64, Instant)>,
    composing: bool,
    area: Rc<Cell<Bounds<Pixels>>>,
    fit: Rc<Cell<Option<Fit>>>,
    send: mpsc::UnboundedSender<Value>,
    focus: FocusHandle,
    stale: Vec<Arc<RenderImage>>,
    drawn_in: Option<AnyWindowHandle>,
    wheels: Wheels,
    _pump: Task<()>,
}

impl ScreenView {
    pub(crate) fn new(link: ScreenLink, cx: &mut Context<Self>) -> Self {
        let ScreenLink { mut seen, send } = link;
        let pump = cx.spawn(async move |view, cx| {
            while let Some(item) = seen.recv().await {
                if view.update(cx, |view, cx| view.apply(item, cx)).is_err() {
                    return;
                }
            }
        });
        Self {
            picture: None,
            painted: false,
            view: None,
            page: (1280.0, 800.0),
            mode: Mode::Idle,
            url: None,
            asked: None,
            error: None,
            picker: None,
            prompted: false,
            typed: None,
            login: None,
            asked_login: None,
            card: None,
            card_inputs: Vec::new(),
            card_checks: Vec::new(),
            card_keep: None,
            trust: false,
            chosen: 0,
            answered: Vec::new(),
            answered_cards: Vec::new(),
            focus_login: false,
            down: true,
            pointer: None,
            composing: false,
            area: Rc::new(Cell::new(Bounds::default())),
            fit: Rc::default(),
            send,
            focus: cx.focus_handle(),
            stale: Vec::new(),
            drawn_in: None,
            wheels: Wheels::default(),
            _pump: pump,
        }
    }

    /// Whether dotori asked the owner to do something in the browser or to log in.
    pub(crate) fn asking(&self) -> bool {
        !self.down && (self.asked.is_some() || self.asked_login.is_some() || self.card.is_some())
    }

    /// What dotori asked the owner to do in the browser, if anything.
    pub(crate) fn asked(&self) -> Option<SharedString> {
        if self.down {
            return None;
        }
        self.asked.clone().map(|(_, asked)| asked)
    }

    /// The page as dotori's browser shows it now.
    pub(crate) fn picture(&self) -> Option<Arc<RenderImage>> {
        self.picture.clone()
    }

    /// Asks dotori's browser for control, focusing the page in `window`.
    pub(crate) fn take_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.mode, Mode::Owner | Mode::Waiting) || self.down {
            return;
        }
        self.say(ScreenLine::Take.line(json!({})));
        self.mode = Mode::Waiting;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Tells dotori the owner is done with the browser's window, however it closed: the browser
    /// goes back when they hold it or are taking it, and the ask the window was opened for ends.
    pub(crate) fn window_closed(&self) {
        let ask = self.asked.as_ref().map(|(ask, _)| *ask);
        if !matches!(self.mode, Mode::Owner | Mode::Waiting) && ask.is_none() {
            return;
        }
        let mut give = ScreenLine::Give.line(json!({}));
        if let Some(ask) = ask {
            give["ask"] = json!(ask);
        }
        self.say(give);
    }

    fn drop_picture(&mut self) {
        if let Some(old) = self.picture.take()
            && self.painted
        {
            self.stale.push(old);
        }
        self.painted = false;
    }

    fn apply(&mut self, item: Seen, cx: &mut Context<Self>) {
        match item {
            Seen::Down => {
                self.down = true;
                self.mode = Mode::Idle;
            }
            Seen::State(state) => {
                self.down = false;
                let text = |name: &str| {
                    state
                        .get(name)
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .map(|text| SharedString::from(text.to_owned()))
                };
                self.mode = match state.get("mode").and_then(Value::as_str) {
                    Some("agent") => Mode::Agent,
                    Some("waiting") => Mode::Waiting,
                    Some("owner") => Mode::Owner,
                    _ => Mode::Idle,
                };
                if self.mode != Mode::Owner {
                    self.fit.set(None);
                }
                let view = state.get("view").and_then(Value::as_str);
                if let Some(view) = view
                    && self.view.as_deref() != Some(view)
                {
                    self.view = Some(view.to_owned());
                    self.drop_picture();
                }
                self.url = text("url").or(self.url.take());
                self.asked = state.get("ask").and_then(Value::as_u64).zip(text("asked"));
                self.error = text("error");
                let picker = state
                    .get("picker")
                    .filter(|picker| picker.is_object())
                    .cloned();
                let files = picker
                    .as_ref()
                    .and_then(|picker| picker.get("kind"))
                    .and_then(Value::as_str)
                    == Some("files");
                if picker != self.picker || (files && self.mode == Mode::Owner && !self.prompted) {
                    self.prompted = false;
                    self.open_picker(picker.as_ref(), cx);
                }
                self.picker = picker;
                let login = state
                    .get("login")
                    .filter(|login| {
                        login.is_object()
                            && !login
                                .get("id")
                                .and_then(Value::as_u64)
                                .is_some_and(|id| self.answered.contains(&id))
                    })
                    .cloned();
                let id = |login: &Option<Value>| {
                    login
                        .as_ref()
                        .and_then(|login| login.get("id"))
                        .and_then(Value::as_u64)
                };
                if id(&login) != id(&self.asked_login) {
                    self.login = login.as_ref().map(|_| {
                        (
                            cx.new(|cx| TextInput::new("", cx)),
                            cx.new(|cx| TextInput::masked("", cx)),
                        )
                    });
                    self.focus_login = login.is_some();
                }
                self.asked_login = login;
                self.take_card(&state, cx);
            }
            Seen::Frame(Picture {
                width,
                height,
                bgra,
                page_width,
                page_height,
                view,
            }) => {
                self.down = false;
                if view.is_some() && view != self.view {
                    return;
                }
                let Some(buffer) = image::RgbaImage::from_raw(width, height, bgra) else {
                    return;
                };
                let frame = image::Frame::new(buffer);
                self.drop_picture();
                self.picture = Some(Arc::new(RenderImage::new(vec![frame])));
                self.page = (page_width, page_height);
            }
            Seen::Pointer { x, y } => {
                self.pointer = Some((x, y, now(cx)));
                cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(POINTER_SHOWN).await;
                    let _ = view.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn say(&self, value: Value) {
        let _ = self.send.send(value);
    }

    fn take(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.take_over(window, cx);
    }

    fn done(&mut self, _: &ClickEvent, window: &mut Window, _: &mut Context<Self>) {
        window.remove_window();
    }

    fn pill(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        let action = self.action(theme, cx)?;
        Some(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .py_3()
                .px_5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .max_w_full()
                        .min_w_0()
                        .pl_4()
                        .pr_1()
                        .py_1()
                        .rounded_full()
                        .bg(theme.surface)
                        .lifted(theme)
                        .child(self.site(theme))
                        .child(action),
                ),
        )
    }

    fn site(&self, theme: &Theme) -> Div {
        let address = self.url.as_ref().map_or("", SharedString::as_str);
        let url = Url::parse(address).ok();
        let shown = url
            .as_ref()
            .and_then(Url::host_str)
            .map_or(address, |host| host.trim_start_matches("www."));
        div()
            .flex()
            .items_center()
            .gap_1p5()
            .min_w_0()
            .text_size(px(13.))
            .text_color(theme.muted)
            .when(
                url.as_ref().is_some_and(|url| url.scheme() == "https"),
                |site| site.child(lock(theme, 12.)),
            )
            .child(line(SharedString::from(shown.to_owned())))
    }

    fn action(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (id, label, owner) = match self.mode {
            _ if self.down => return None,
            Mode::Waiting => return None,
            Mode::Owner => ("done", words().screen.done, true),
            Mode::Agent | Mode::Idle => ("take", words().screen.take, false),
        };
        let button = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .flex()
            .flex_none()
            .items_center()
            .h(px(ICON_BUTTON_SIDE))
            .px_3()
            .rounded_full()
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD);
        Some(if owner {
            button
                .main_button(theme)
                .hover(|button| button.opacity(0.9))
                .child(label)
                .in_tab_order(theme)
                .on_click(cx.listener(Self::done))
        } else {
            button
                .text_color(theme.text)
                .hover(|button| button.bg(theme.bubble))
                .child(label)
                .in_tab_order(theme)
                .on_click(cx.listener(Self::take))
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    width: u32,
    height: u32,
    scale: f32,
}

fn refit(fit: &Cell<Option<Fit>>, size: gpui::Size<Pixels>, scale: f32) -> Option<Value> {
    let now = Fit {
        width: f32::from(size.width).round().max(0.0) as u32,
        height: f32::from(size.height).round().max(0.0) as u32,
        scale,
    };
    if now.width == 0 || now.height == 0 || fit.get() == Some(now) {
        return None;
    }
    fit.set(Some(now));
    Some(
        ScreenLine::Size
            .line(json!({ "width": now.width, "height": now.height, "scale": now.scale })),
    )
}

fn fitted(area: Bounds<Pixels>, page: (f64, f64)) -> Bounds<Pixels> {
    let (wide, tall) = (f32::from(area.size.width), f32::from(area.size.height));
    if page.0 <= 0.0 || page.1 <= 0.0 || wide <= 0.0 || tall <= 0.0 {
        return area;
    }
    let scale = (wide / page.0 as f32).min(tall / page.1 as f32);
    let (w, h) = (page.0 as f32 * scale, page.1 as f32 * scale);
    Bounds::new(
        point(
            area.origin.x + px((wide - w) / 2.),
            area.origin.y + px((tall - h) / 2.),
        ),
        gpui::size(px(w), px(h)),
    )
}

impl Focusable for ScreenView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ScreenView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old in self.stale.drain(..) {
            let _ = window.drop_image(old);
        }
        self.drawn_in = Some(window.window_handle());
        let theme = Theme::of(window);
        let area = Rc::clone(&self.area);
        let fit = Rc::clone(&self.fit);
        let send = self.send.clone();
        let scale = window.scale_factor();
        let entity: Entity<Self> = cx.entity();
        let focus = self.focus.clone();
        let owner = self.mode == Mode::Owner;
        if self.focus_login
            && let Some((name, _)) = &self.login
        {
            self.focus_login = false;
            window.focus(&name.focus_handle(cx), cx);
        }
        let picker = self.picker_card(&theme, cx);
        let login = self.login_card(&theme, cx);
        self.painted |= self.picture.is_some();
        let screen = match &self.picture {
            Some(picture) => img(ImageSource::Render(Arc::clone(picture)))
                .size_full()
                .into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted)
                .child(prose(&if self.down {
                    (words().screen.page_connecting)()
                } else {
                    (words().screen.page_empty)()
                }))
                .into_any_element(),
        };
        let marker = self
            .pointer
            .filter(|(_, _, at)| now(cx).saturating_duration_since(*at) < POINTER_SHOWN)
            .map(|(x, y, _)| {
                let shown = fitted(self.area.get(), self.page);
                let local = self.area.get().origin;
                let left = shown.origin.x - local.x
                    + px((x / self.page.0) as f32 * f32::from(shown.size.width))
                    - px(9.);
                let top = shown.origin.y - local.y
                    + px((y / self.page.1) as f32 * f32::from(shown.size.height))
                    - px(9.);
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .size(px(18.))
                    .rounded_full()
                    .border_2()
                    .border_color(theme.primary)
                    .bg(gpui::Rgba {
                        a: 0.25,
                        ..theme.primary
                    })
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(Frame::of(window).strip(&theme, div(), div()))
            .children(self.asked.clone().filter(|_| !owner).map(|(_, asked)| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .bg(theme.ok_soft)
                    .text_sm()
                    .child(div().flex_1().child(prose(&(words().screen.asks)(&asked))))
            }))
            .children(self.error.clone().map(|error| {
                div()
                    .px_4()
                    .py_1p5()
                    .bg(theme.danger_soft)
                    .text_color(theme.danger)
                    .text_xs()
                    .child(prose(&error))
            }))
            .child(
                div()
                    .id("screen")
                    .relative()
                    .flex_1()
                    .overflow_hidden()
                    .bg(theme.canvas)
                    .track_focus(&self.focus)
                    .when(owner, |screen| screen.cursor_pointer())
                    .on_key_down(cx.listener(Self::key))
                    .on_scroll(cx.listener(Self::wheel))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            window.focus(&focus, cx);
                            view.mouse(
                                "down",
                                event.position,
                                event.button,
                                event.click_count,
                                event.modifiers,
                            );
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|view, event: &MouseDownEvent, _, _| {
                            view.mouse(
                                "down",
                                event.position,
                                event.button,
                                event.click_count,
                                event.modifiers,
                            );
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|view, event: &MouseUpEvent, _, _| {
                            view.mouse(
                                "up",
                                event.position,
                                event.button,
                                event.click_count,
                                event.modifiers,
                            );
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|view, event: &MouseUpEvent, _, _| {
                            view.mouse(
                                "up",
                                event.position,
                                event.button,
                                event.click_count,
                                event.modifiers,
                            );
                        }),
                    )
                    .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, _| {
                        view.mouse(
                            "move",
                            event.position,
                            MouseButton::Left,
                            0,
                            event.modifiers,
                        );
                    }))
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                area.set(bounds);
                                if owner && let Some(line) = refit(&fit, bounds.size, scale) {
                                    let _ = send.send(line);
                                }
                            },
                            move |bounds, (), window, cx| {
                                let focus = entity.read(cx).focus.clone();
                                window.handle_input(
                                    &focus,
                                    ElementInputHandler::new(bounds, entity),
                                    cx,
                                );
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(screen)
                    .children(marker)
                    .children(picker)
                    .children(login),
            )
            .children(self.pill(&theme, cx))
    }
}

mod cards;
mod login;
mod owner_input;
mod picker;

#[cfg(test)]
#[path = "screen.test.rs"]
mod tests;
