//! dotori's browser in a window of its own: the page as it is now, where dotori clicks, and the
//! owner's own mouse and keys once they take it over. Typed text arrives as the OS input method
//! composed it, so every language is handled the same way.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use dotori_mcp::card::Note;
use dotori_mcp::fetch::Url;
use gpui::AnyElement;
use gpui::App;
use gpui::Bounds;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::ElementInputHandler;
use gpui::Entity;
use gpui::EntityInputHandler;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::ImageSource;
use gpui::KeyDownEvent;
use gpui::Modifiers;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::PathPromptOptions;
use gpui::Pixels;
use gpui::Point;
use gpui::RenderImage;
use gpui::ScrollDelta;
use gpui::ScrollWheelEvent;
use gpui::SharedString;
use gpui::Stateful;
use gpui::Task;
use gpui::UTF16Selection;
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
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::line::line;
use crate::window::parts::ICON_BUTTON_SIDE;
use crate::window::parts::lock;
use crate::window::parts::prose;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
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
        note: Option<Note>,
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
            _pump: pump,
        }
    }

    /// Whether dotori asked the owner to do something in the browser or to log in.
    pub(crate) fn asking(&self) -> bool {
        !self.down
            && (self.asked.is_some()
                || self.asked_login.is_some()
                || self.card.is_some()
                || self.wants_files())
    }

    fn wants_files(&self) -> bool {
        self.picker
            .as_ref()
            .and_then(|picker| picker.get("kind"))
            .and_then(Value::as_str)
            == Some("files")
    }

    /// What dotori asked the owner to do in the browser, if anything, or that the page wants a
    /// file only the owner can pick.
    pub(crate) fn asked(&self) -> Option<SharedString> {
        if self.down {
            return None;
        }
        self.asked.clone().map(|(_, asked)| asked).or_else(|| {
            self.wants_files()
                .then(|| SharedString::new_static(words().screen.files_asked))
        })
    }

    /// The page as dotori's browser shows it now.
    pub(crate) fn picture(&self) -> Option<Arc<RenderImage>> {
        self.picture.clone()
    }

    /// The site that asks the owner to log in, whether the last try failed, and the fields the
    /// owner types into.
    pub(crate) fn login(&self) -> Option<(String, bool, Entity<TextInput>, Entity<TextInput>)> {
        let asked = self.asked_login.as_ref()?;
        let (name, secret) = self.login.clone()?;
        let origin = asked
            .get("origin")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let site = origin
            .split_once("://")
            .map_or(origin, |(_, host)| host)
            .to_owned();
        let again = asked.get("again").and_then(Value::as_bool) == Some(true);
        Some((site, again, name, secret))
    }

    /// The card dotori's browser shows now, with the fields the owner types into, unless the
    /// owner answered it here already.
    pub(crate) fn card(&self) -> Option<CardShown> {
        if self.down {
            return None;
        }
        let card = self.card.as_ref()?;
        let id = card.get("id").and_then(Value::as_u64)?;
        let text = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let named = |value: &Value| {
            Some((
                value.get("ref").and_then(Value::as_u64)?,
                text(value, "label"),
            ))
        };
        let list = |key: &str| {
            card.get(key)
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or_default()
        };
        match card.get("kind").and_then(Value::as_str) {
            Some("fill") => Some(CardShown::Fill {
                id,
                title: text(card, "title"),
                hint: Some(text(card, "hint")).filter(|hint| !hint.is_empty()),
                host: text(card, "host"),
                fields: self
                    .card_inputs
                    .iter()
                    .filter_map(|(at, input)| {
                        let field = list("fields")
                            .iter()
                            .find(|field| field.get("ref").and_then(Value::as_u64) == Some(*at))?;
                        Some((*at, text(field, "label"), input.clone()))
                    })
                    .collect(),
                checks: list("checks")
                    .iter()
                    .filter_map(named)
                    .map(|(at, label)| {
                        let on = self
                            .card_checks
                            .iter()
                            .any(|(check, on)| *check == at && *on);
                        (at, label, on)
                    })
                    .collect(),
                submit: card.get("submit").and_then(named)?,
                links: list("links").iter().filter_map(named).collect(),
                note: card
                    .get("note")
                    .and_then(|note| serde_json::from_value(note.clone()).ok()),
                keep: self.card_keep.clone(),
            }),
            Some("log_in") => Some(CardShown::LogIn {
                id,
                site: text(card, "site"),
                accounts: list("accounts")
                    .iter()
                    .map(|account| {
                        account
                            .as_str()
                            .map_or_else(|| String::from(words().chat.without_id), str::to_owned)
                    })
                    .collect(),
                chosen: self.chosen,
                host: text(card, "host"),
                path: text(card, "path"),
                trust: self.trust,
            }),
            _ => None,
        }
    }

    /// Ticks or clears the checkbox `at` of the card.
    pub(crate) fn toggle_check(&mut self, at: u64, cx: &mut Context<Self>) {
        for (check, on) in &mut self.card_checks {
            if *check == at {
                *on = !*on;
            }
        }
        cx.notify();
    }

    /// Turns keeping the card's account in the vault on or off.
    pub(crate) fn toggle_keep(&mut self, cx: &mut Context<Self>) {
        if let Some(keep) = &mut self.card_keep {
            keep.on = !keep.on;
            cx.notify();
        }
    }

    /// Turns "이 계정은 다음부터 묻지 않기" on or off.
    pub(crate) fn toggle_trust(&mut self, cx: &mut Context<Self>) {
        self.trust = !self.trust;
        cx.notify();
    }

    /// Presses the element `at` of the card: its button, which sends what the owner typed, or
    /// one of its links, which sends nothing typed.
    pub(crate) fn press_card(&mut self, at: u64, cx: &mut Context<Self>) {
        let Some(CardShown::Fill {
            id, submit, keep, ..
        }) = self.card()
        else {
            return;
        };
        let keep = match keep {
            Some(CardKeep { on: true, id }) if at == submit.0 => {
                json!({ "id": id.map(|id| id.read(cx).text().to_owned()) })
            }
            _ => Value::Null,
        };
        let values: Vec<Value> = if at == submit.0 {
            self.card_inputs
                .iter()
                .map(|(at, input)| json!({ "ref": at, "value": input.read(cx).text() }))
                .collect()
        } else {
            Vec::new()
        };
        let checks: Vec<Value> = if at == submit.0 {
            self.card_checks
                .iter()
                .map(|(at, on)| json!({ "ref": at, "on": on }))
                .collect()
        } else {
            Vec::new()
        };
        self.say(
            json!({ "kind": "fill", "id": id, "press": at, "values": values, "checks": checks, "keep": keep }),
        );
        self.close_card(id, cx);
    }

    /// Puts the card off, filling nothing.
    pub(crate) fn card_later(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.card_id() else {
            return;
        };
        self.say(json!({ "kind": "fill", "id": id, "later": true }));
        self.close_card(id, cx);
    }

    /// Puts off what dotori asked the owner to do in the browser, unless they took it already.
    pub(crate) fn put_off_ask(&mut self, cx: &mut Context<Self>) {
        let Some((id, _)) = self.asked else {
            return;
        };
        if matches!(self.mode, Mode::Owner | Mode::Waiting) {
            return;
        }
        self.say(json!({ "kind": "ask", "id": id, "later": true }));
        self.asked = None;
        cx.notify();
    }

    /// Picks the account `chosen` of those the card lists.
    pub(crate) fn choose_account(&mut self, chosen: usize, cx: &mut Context<Self>) {
        self.chosen = chosen;
        cx.notify();
    }

    /// Lets dotori log in with the kept account, or not.
    pub(crate) fn allow_card(&mut self, allow: bool, cx: &mut Context<Self>) {
        let Some(id) = self.card_id() else {
            return;
        };
        self.say(json!({
            "kind": "fill",
            "id": id,
            "allow": allow,
            "trust": allow && self.trust,
            "account": self.chosen,
        }));
        self.close_card(id, cx);
    }

    fn card_id(&self) -> Option<u64> {
        self.card
            .as_ref()
            .and_then(|card| card.get("id"))
            .and_then(Value::as_u64)
    }

    fn close_card(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.answered_cards.len() >= ANSWERED_KEPT {
            self.answered_cards.remove(0);
        }
        self.answered_cards.push(id);
        self.card = None;
        self.card_inputs.clear();
        self.card_checks.clear();
        self.card_keep = None;
        self.trust = false;
        cx.notify();
    }

    fn take_card(&mut self, state: &Value, cx: &mut Context<Self>) {
        let card = state
            .get("card")
            .filter(|card| {
                card.is_object()
                    && !card
                        .get("id")
                        .and_then(Value::as_u64)
                        .is_some_and(|id| self.answered_cards.contains(&id))
            })
            .cloned();
        let id =
            |card: Option<&Value>| card.and_then(|card| card.get("id")).and_then(Value::as_u64);
        if id(card.as_ref()) != self.card_id() {
            let fields = |key: &str| {
                card.as_ref()
                    .and_then(|card| card.get(key))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            };
            self.card_inputs = fields("fields")
                .iter()
                .filter_map(|field| {
                    let at = field.get("ref").and_then(Value::as_u64)?;
                    let label = field
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let input = match field.get("kind").and_then(Value::as_str) {
                        Some("secret") => cx.new(|cx| TextInput::masked("", cx)),
                        Some("code") => cx.new(|cx| TextInput::new(label, cx)),
                        _ => cx.new(|cx| TextInput::new("", cx)),
                    };
                    Some((at, input))
                })
                .collect();
            self.card_checks = fields("checks")
                .iter()
                .filter_map(|check| {
                    Some((
                        check.get("ref").and_then(Value::as_u64)?,
                        check.get("on").and_then(Value::as_bool) == Some(true),
                    ))
                })
                .collect();
            self.card_keep = card
                .as_ref()
                .and_then(|card| card.get("keep"))
                .filter(|keep| keep.is_object())
                .map(|keep| CardKeep {
                    on: keep.get("on").and_then(Value::as_bool) == Some(true),
                    id: keep.get("ask_id").and_then(Value::as_str).map(|known| {
                        cx.new(|cx| {
                            let mut input = TextInput::new("", cx);
                            input.set_text(known, cx);
                            input
                        })
                    }),
                });
            self.trust = false;
            self.chosen = 0;
        }
        self.card = card;
    }

    /// Asks dotori's browser for control, focusing the page in `window`.
    pub(crate) fn take_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.mode, Mode::Owner | Mode::Waiting) || self.down {
            return;
        }
        self.say(json!({ "kind": "take" }));
        self.mode = Mode::Waiting;
        window.focus(&self.focus);
        cx.notify();
    }

    /// Gives the browser back to dotori if the owner has it.
    pub(crate) fn hand_back(&mut self, cx: &mut Context<Self>) {
        if matches!(self.mode, Mode::Owner | Mode::Waiting) {
            self.say(json!({ "kind": "give" }));
            cx.notify();
        }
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
            }) => {
                self.down = false;
                let Some(buffer) = image::RgbaImage::from_raw(width, height, bgra) else {
                    return;
                };
                let frame = image::Frame::new(buffer);
                let old = self
                    .picture
                    .replace(Arc::new(RenderImage::new(vec![frame])));
                if let Some(old) = old
                    && self.painted
                {
                    self.stale.push(old);
                }
                self.painted = false;
                self.page = (page_width, page_height);
            }
            Seen::Pointer { x, y } => {
                self.pointer = Some((x, y, Instant::now()));
                cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(POINTER_SHOWN).await;
                    let _ = view.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
        cx.notify();
    }

    fn open_picker(&mut self, picker: Option<&Value>, cx: &mut Context<Self>) {
        self.typed = None;
        let Some(picker) = picker else {
            return;
        };
        match picker.get("kind").and_then(Value::as_str) {
            Some("value") => {
                let now = picker
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let hint = match picker.get("type").and_then(Value::as_str) {
                    Some("date") => "2026-11-23",
                    Some("time") => "14:30",
                    Some("datetime-local") => "2026-11-23T14:30",
                    Some("month") => "2026-11",
                    Some("week") => "2026-W48",
                    _ => "#8b5a2b",
                };
                self.typed = Some(cx.new(|cx| {
                    let mut input = TextInput::new(hint, cx);
                    input.set_text(&now, cx);
                    input
                }));
            }
            Some("files") if self.mode == Mode::Owner => {
                self.prompted = true;
                let multiple = picker
                    .get("multiple")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let chosen = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple,
                    prompt: Some(SharedString::new_static(words().screen.upload_prompt)),
                });
                cx.spawn(async move |view, cx| {
                    let files: Vec<String> = match chosen.await {
                        Ok(Ok(Some(paths))) => paths
                            .iter()
                            .map(|path| path.display().to_string())
                            .collect(),
                        _ => Vec::new(),
                    };
                    let _ = view.update(cx, |view, _| {
                        if files.is_empty() {
                            view.say(json!({ "kind": "pick", "cancel": true }));
                        } else {
                            view.say(json!({ "kind": "pick", "files": files }));
                        }
                    });
                })
                .detach();
            }
            _ => {}
        }
    }

    fn pick(&mut self, chosen: Value, cx: &mut Context<Self>) {
        self.say(json!({ "kind": "pick", "value": chosen }));
        self.picker = None;
        self.typed = None;
        cx.notify();
    }

    fn picker_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.picker.as_ref()?;
        let kind = picker.get("kind").and_then(Value::as_str)?;
        let title = match kind {
            "select" => words().screen.select_title,
            "value" => words().screen.value_title,
            _ => words().screen.files_title,
        };
        let body = match kind {
            "select" => {
                let selected = picker.get("selected").and_then(Value::as_i64).unwrap_or(-1);
                let options = picker
                    .get("options")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                div()
                    .id("options")
                    .flex()
                    .flex_col()
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .children(options.into_iter().enumerate().map(|(index, option)| {
                        let label = option
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let disabled = option
                            .get("disabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let chosen = index as i64 == selected;
                        div()
                            .id(("option", index))
                            .px_3()
                            .py_1p5()
                            .rounded_md()
                            .when(chosen, |row| {
                                row.bg(theme.canvas).font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(disabled, |row| row.text_color(theme.muted))
                            .when(!disabled, |row| {
                                row.cursor_pointer()
                                    .hover(|row| row.bg(theme.canvas))
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.pick(json!(index), cx)
                                    }))
                            })
                            .child(SharedString::from(label))
                    }))
                    .into_any_element()
            }
            "value" => div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id("typed")
                        .flex_1()
                        .px_3()
                        .py_1p5()
                        .rounded_lg()
                        .bg(theme.canvas)
                        .border_1()
                        .border_color(theme.primary)
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|view, _, window, cx| {
                                if let Some(typed) = &view.typed {
                                    window.focus(&typed.focus_handle(cx));
                                }
                                cx.stop_propagation();
                            }),
                        )
                        .children(self.typed.clone()),
                )
                .child(
                    div()
                        .id("put")
                        .px_3()
                        .py_1p5()
                        .rounded_lg()
                        .cursor_pointer()
                        .main_button(theme)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(words().screen.put)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| {
                            let text = view
                                .typed
                                .as_ref()
                                .map(|typed| typed.read(cx).text().to_owned())
                                .unwrap_or_default();
                            view.pick(json!(text), cx);
                        })),
                )
                .into_any_element(),
            _ => div()
                .text_color(theme.muted)
                .child(if self.mode == Mode::Owner {
                    words().screen.files_owner
                } else {
                    words().screen.files_agent
                })
                .into_any_element(),
        };
        Some(
            div()
                .id("picker")
                .occlude()
                .absolute()
                .top(px(16.))
                .left(px(16.))
                .right(px(16.))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_xl()
                .bg(theme.surface)
                .border_1()
                .border_color(theme.line)
                .shadow_lg()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .id("cancel-pick")
                                .px_2()
                                .py_0p5()
                                .rounded_md()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(theme.muted)
                                .hover(|cancel| cancel.bg(theme.canvas))
                                .child(words().screen.close)
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.say(json!({ "kind": "pick", "cancel": true }));
                                    view.picker = None;
                                    view.typed = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(body)
                .into_any_element(),
        )
    }

    fn login_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let asked = self.asked_login.as_ref()?;
        let again = asked.get("again").and_then(Value::as_bool) == Some(true);
        let origin = asked
            .get("origin")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let site = origin
            .split_once("://")
            .map_or(origin, |(_, host)| host)
            .to_owned();
        let realm = asked
            .get("realm")
            .and_then(Value::as_str)
            .filter(|realm| !realm.is_empty())
            .map(|realm| {
                div()
                    .px_1p5()
                    .rounded_sm()
                    .bg(theme.bubble)
                    .text_xs()
                    .text_color(theme.muted)
                    .child(SharedString::from(realm.to_owned()))
            });
        let (name, secret) = match &self.login {
            Some((name, secret)) => (Some(name.clone()), Some(secret.clone())),
            None => (None, None),
        };
        let field = |id: &'static str, label: &'static str, input: Option<Entity<TextInput>>| {
            let target = input.clone();
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(
                    div()
                        .id(id)
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(theme.canvas)
                        .border_1()
                        .border_color(theme.line)
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            if let Some(input) = &target {
                                window.focus(&input.focus_handle(cx));
                            }
                            cx.stop_propagation();
                        })
                        .children(input),
                )
        };
        let next = secret.clone();
        div()
            .id("login")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x0000_0033))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .w(px(340.))
                    .p_5()
                    .rounded_2xl()
                    .bg(theme.surface)
                    .border_1()
                    .border_color(theme.line)
                    .shadow_lg()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(36.))
                                    .rounded_full()
                                    .bg(theme.selection)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .child(
                                                div()
                                                    .w(px(12.))
                                                    .h(px(10.))
                                                    .border_2()
                                                    .border_b_0()
                                                    .border_color(theme.primary)
                                                    .rounded_t_full(),
                                            )
                                            .child(
                                                div()
                                                    .w(px(18.))
                                                    .h(px(13.))
                                                    .rounded_sm()
                                                    .bg(theme.primary),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(words().screen.login_title),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted)
                                                    .child(line(SharedString::from(site))),
                                            )
                                            .children(realm),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                field("login-name", words().screen.login_name, name).on_action(
                                    move |_: &Submit, window, cx| {
                                        if let Some(next) = &next {
                                            window.focus(&next.focus_handle(cx));
                                        }
                                    },
                                ),
                            )
                            .child(
                                field("login-secret", words().screen.login_secret, secret)
                                    .on_action(cx.listener(|view, _: &Submit, window, cx| {
                                        view.log_in(window, cx)
                                    })),
                            ),
                    )
                    .when(again, |card| {
                        card.child(
                            div()
                                .px_3()
                                .py_1p5()
                                .rounded_lg()
                                .bg(theme.danger_soft)
                                .text_color(theme.danger)
                                .text_xs()
                                .child(words().screen.login_failed),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(words().screen.login_kept),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                div()
                                    .id("login-cancel")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_lg()
                                    .cursor_pointer()
                                    .text_color(theme.muted)
                                    .hover(|cancel| cancel.bg(theme.canvas))
                                    .child(words().screen.cancel)
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.answer_login(None, window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("login-go")
                                    .px_4()
                                    .py_1p5()
                                    .rounded_lg()
                                    .cursor_pointer()
                                    .main_button(theme)
                                    .hover(|go| go.opacity(0.9))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(words().screen.log_in)
                                    .in_tab_order(theme)
                                    .on_click(
                                        cx.listener(|view, _, window, cx| view.log_in(window, cx)),
                                    ),
                            ),
                    ),
            )
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    view.answer_login(None, window, cx);
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
            .into()
    }

    pub(crate) fn log_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, secret)) = &self.login else {
            return;
        };
        let given = (
            name.read(cx).text().to_owned(),
            secret.read(cx).text().to_owned(),
        );
        self.answer_login(Some(given), window, cx);
    }

    pub(crate) fn answer_login(
        &mut self,
        given: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self
            .asked_login
            .as_ref()
            .and_then(|login| login.get("id"))
            .and_then(Value::as_u64)
        else {
            return;
        };
        self.say(match given {
            Some((username, password)) => {
                json!({ "kind": "auth", "id": id, "username": username, "password": password })
            }
            None => json!({ "kind": "auth", "id": id, "cancel": true }),
        });
        if self.answered.len() >= ANSWERED_KEPT {
            self.answered.remove(0);
        }
        self.answered.push(id);
        self.asked_login = None;
        self.login = None;
        if self.mode == Mode::Owner {
            window.focus(&self.focus);
        }
        cx.notify();
    }

    fn say(&self, value: Value) {
        let _ = self.send.send(value);
    }

    fn take(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.take_over(window, cx);
    }

    fn done(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.hand_back(cx);
        window.remove_window();
    }

    fn on_page(&self, at: Point<Pixels>) -> Option<(f64, f64)> {
        let shown = fitted(self.area.get(), self.page);
        let x =
            f64::from(f32::from(at.x - shown.origin.x)) / f64::from(f32::from(shown.size.width));
        let y =
            f64::from(f32::from(at.y - shown.origin.y)) / f64::from(f32::from(shown.size.height));
        ((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y))
            .then_some((x * self.page.0, y * self.page.1))
    }

    fn mouse(
        &self,
        event: &str,
        at: Point<Pixels>,
        button: MouseButton,
        clicks: usize,
        modifiers: Modifiers,
    ) {
        if self.mode != Mode::Owner {
            return;
        }
        let Some((x, y)) = self.on_page(at) else {
            return;
        };
        let button = match button {
            MouseButton::Right => "right",
            MouseButton::Middle => "middle",
            _ => "left",
        };
        self.say(json!({
            "kind": "mouse", "event": event, "x": x, "y": y, "button": button,
            "clicks": clicks, "modifiers": bits(modifiers)
        }));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Owner || self.composing || !self.focus.is_focused(window) {
            return;
        }
        let stroke = &event.keystroke;
        let held = stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform;
        if held && stroke.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.say(json!({ "kind": "text", "text": text }));
            }
            cx.stop_propagation();
            return;
        }
        let Some((key, code, typed)) = dom_key(&stroke.key) else {
            return;
        };
        if typed.is_some() && !held {
            return;
        }
        let modifiers = bits(stroke.modifiers);
        let text = if held { None } else { typed };
        self.say(json!({ "kind": "key", "event": "down", "key": key, "code": code, "text": text.unwrap_or_default(), "modifiers": modifiers }));
        self.say(json!({ "kind": "key", "event": "up", "key": key, "code": code, "modifiers": modifiers }));
        cx.stop_propagation();
    }

    fn wheel(&mut self, event: &ScrollWheelEvent, _: &mut Window, _: &mut Context<Self>) {
        if self.mode != Mode::Owner {
            return;
        }
        let Some((x, y)) = self.on_page(event.position) else {
            return;
        };
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(delta) => (delta.x * 40.0, delta.y * 40.0),
        };
        self.say(json!({ "kind": "wheel", "x": x, "y": y, "dx": -dx, "dy": -dy }));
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
    Some(json!({ "kind": "size", "width": now.width, "height": now.height, "scale": now.scale }))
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

fn bits(modifiers: Modifiers) -> i64 {
    i64::from(modifiers.alt)
        | i64::from(modifiers.control) << 1
        | i64::from(modifiers.platform) << 2
        | i64::from(modifiers.shift) << 3
}

/// The DOM key, its Windows key code, and the text it types, for a GPUI key name.
pub(crate) fn dom_key(key: &str) -> Option<(String, i64, Option<String>)> {
    let named = match key {
        "enter" => ("Enter", 13, Some("\r")),
        "tab" => ("Tab", 9, None),
        "escape" => ("Escape", 27, None),
        "backspace" => ("Backspace", 8, None),
        "delete" => ("Delete", 46, None),
        "left" => ("ArrowLeft", 37, None),
        "right" => ("ArrowRight", 39, None),
        "up" => ("ArrowUp", 38, None),
        "down" => ("ArrowDown", 40, None),
        "home" => ("Home", 36, None),
        "end" => ("End", 35, None),
        "pageup" => ("PageUp", 33, None),
        "pagedown" => ("PageDown", 34, None),
        "space" => (" ", 32, Some(" ")),
        _ => {
            let mut chars = key.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return None;
            };
            let code = i64::from(u32::from(c.to_ascii_uppercase()));
            return Some((c.to_string(), code, Some(c.to_string())));
        }
    };
    Some((named.0.to_owned(), named.1, named.2.map(str::to_owned)))
}

impl EntityInputHandler for ScreenView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composing.then_some(0..0)
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.composing = false;
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if self.mode != Mode::Owner {
            return;
        }
        self.composing = false;
        if text == "\r" || text == "\n" {
            return;
        }
        self.say(json!({ "kind": "text", "text": text }));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if self.mode != Mode::Owner {
            return;
        }
        self.composing = !text.is_empty();
        self.say(json!({ "kind": "compose", "text": text }));
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(bounds.origin, gpui::size(px(1.), px(20.))))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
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
            window.focus(&name.focus_handle(cx));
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
            .filter(|(_, _, at)| at.elapsed() < POINTER_SHOWN)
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
                    .on_scroll_wheel(cx.listener(Self::wheel))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, event: &MouseDownEvent, window, _| {
                            window.focus(&focus);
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

#[cfg(test)]
#[path = "screen.test.rs"]
mod tests;
