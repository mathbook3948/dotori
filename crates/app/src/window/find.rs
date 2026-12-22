//! The search of the conversation: a card over it with one field, and under the field the lines
//! that hold every word typed there, newest first. It looks through the whole raw record, off the
//! drawing thread, and draws only the rows in sight, so neither typing nor scrolling waits on how
//! long the record is.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use dotori_core::record::RecordError;
use dotori_link::window::ToWindow;
use gpui::AnyElement;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Entity;
use gpui::EventEmitter;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::KeyDownEvent;
use gpui::ListAlignment;
use gpui::ListState;
use gpui::MouseButton;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::list;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use unicode_segmentation::UnicodeSegmentation;

use crate::notices;
use crate::past;
use crate::past::Found;
use crate::past::Past;
use crate::past::Said;
use crate::query::Query;
use crate::routines::ROUTINE;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::CLOSE_ICON;
use crate::window::icons::SEARCH_ICON;
use crate::window::icons::channel_icon;
use crate::window::identity;
use crate::window::input::Down;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::input::Up;
use crate::window::line::line;
use crate::window::parts::icon_button;
use crate::window::parts::typeface;
use crate::window::surface::SurfaceExt;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::tokens::FIND;
use crate::window::wheel::Track;
use crate::window::wheel::Wheel;
use crate::window::when::near_day;
use crate::window::when::said_at;
use crate::window::when::today;
use crate::words::words;

const MARGIN: f32 = 40.;
const ROW: f32 = 59.;
const LIST_EDGE: f32 = 8.;
const OVERDRAW: f32 = 400.;
const PAGE: usize = 50;
const NEAR: usize = 30;
const LEAD: usize = 12;
const AHEAD: usize = 28;
const ICON: f32 = 12.;

/// Sent when the owner leaves the search without picking a line.
pub(crate) struct Closed;

/// Sent when the owner picks a line, with what they searched for.
pub(crate) struct Picked(pub(crate) Said, pub(crate) Query);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Quiet,
    Looking,
    Failed,
}

/// The search card. It keeps what was typed and found while it is closed.
pub(crate) struct FindView {
    record: PathBuf,
    zone: TimeZone,
    input: Entity<TextInput>,
    focus: FocusHandle,
    query: Query,
    found_for: Query,
    found: Vec<Said>,
    next: Option<String>,
    chosen: usize,
    state: State,
    wanted: Arc<AtomicBool>,
    looking: Option<Task<()>>,
    list: ListState,
    wheel: Wheel<ListState>,
}

impl EventEmitter<Closed> for FindView {}
impl EventEmitter<Picked> for FindView {}

impl Focusable for FindView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl FindView {
    /// The search of the raw record in the folder `record`.
    pub(crate) fn new(record: PathBuf, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new(words().chat.find, cx));
        cx.observe(&input, |view, _, cx| view.typed(cx)).detach();
        let list = ListState::new(0, ListAlignment::Top, px(OVERDRAW));
        Self {
            record,
            zone: TimeZone::system(),
            input,
            focus: cx.focus_handle(),
            query: Query::default(),
            found_for: Query::default(),
            found: Vec::new(),
            next: None,
            chosen: 0,
            state: State::Quiet,
            wanted: Arc::new(AtomicBool::new(false)),
            looking: None,
            wheel: Wheel::over(list.clone()),
            list,
        }
    }

    /// Shows the card again as it was left. What was said since then is looked for too.
    pub(crate) fn reopen(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.select_whole(cx));
        if !self.query.is_empty() {
            self.look(cx);
        }
    }

    /// Says that the line the owner picked could not be read.
    pub(crate) fn fail(&mut self, cx: &mut Context<Self>) {
        self.state = State::Failed;
        cx.notify();
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let query = Query::of(self.input.read(cx).text());
        if query == self.query {
            return;
        }
        self.query = query;
        if self.query.is_empty() {
            self.wanted.store(false, Ordering::Relaxed);
            self.looking = None;
            self.show(Found::default());
            self.state = State::Quiet;
            cx.notify();
        } else {
            self.look(cx);
        }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.search(None, cx, |view, found| {
            let as_before = view.found_for == view.query
                && !found.lines.is_empty()
                && view.found.starts_with(&found.lines);
            if !as_before {
                view.show(found);
            }
        });
    }

    fn look_further(&mut self, cx: &mut Context<Self>) {
        let last = self.list.logical_scroll_top().item_ix + NEAR >= self.found.len();
        if !last || self.state != State::Quiet {
            return;
        }
        if let Some(next) = self.next.clone() {
            self.search(Some(next), cx, |view, found| {
                let had = view.found.len();
                view.list.splice(had..had, found.lines.len());
                if had > 0 {
                    view.list.splice(had - 1..had, 1);
                }
                view.found.extend(found.lines);
                view.next = found.next;
            });
        }
    }

    fn search(
        &mut self,
        before: Option<String>,
        cx: &mut Context<Self>,
        take: impl FnOnce(&mut Self, Found) + 'static,
    ) {
        self.wanted.store(false, Ordering::Relaxed);
        let wanted = Arc::new(AtomicBool::new(true));
        self.wanted = wanted.clone();
        self.state = State::Looking;
        let (record, query) = (self.record.clone(), self.query.clone());
        let found = cx.background_spawn(async move {
            Past::open(&record)?.find(&query, before.as_deref(), PAGE, &wanted)
        });
        self.looking = Some(cx.spawn(async move |view, cx| {
            let found: Result<Found, RecordError> = found.await;
            let _ = view.update(cx, |view, cx| {
                match found {
                    Ok(found) => {
                        view.state = State::Quiet;
                        take(view, found);
                    }
                    Err(error) => {
                        eprintln!("dotori: the record cannot be searched: {error}");
                        view.show(Found::default());
                        view.state = State::Failed;
                    }
                }
                cx.notify();
            });
        }));
    }

    fn show(&mut self, found: Found) {
        self.wheel.stop();
        self.list.reset(found.lines.len());
        self.found_for = self.query.clone();
        self.found = found.lines;
        self.next = found.next;
        self.chosen = 0;
    }

    fn choose(&mut self, n: usize, cx: &mut Context<Self>) {
        if n < self.found.len() {
            self.wheel.stop();
            self.chosen = n;
            self.list.scroll_to_reveal_item(n);
            cx.notify();
        }
    }

    fn pick(&mut self, n: usize, cx: &mut Context<Self>) {
        if let Some(said) = self.found.get(n) {
            cx.emit(Picked(said.clone(), self.found_for.clone()));
            self.chosen = n;
            cx.notify();
        }
    }

    fn row(&self, theme: &Theme, n: usize, today: Date, cx: &mut Context<Self>) -> AnyElement {
        let Some(said) = self.found.get(n) else {
            return div().into_any_element();
        };
        let (who, icon) = speaker(&said.line);
        let (snippet, places) = snippet(&said.line, &self.found_for);
        let day = said_at(&said.line)
            .and_then(|at| Timestamp::from_millisecond(at).ok())
            .map(|at| near_day(at.to_zoned_datetime(self.zone.clone()).date(), today));
        div()
            .px(px(LIST_EDGE))
            .when(n == 0, |row| row.pt(px(LIST_EDGE)))
            .when(n + 1 == self.found.len(), |row| row.pb(px(LIST_EDGE)))
            .child(
                div()
                    .id(("found", n))
                    .debug_selector(move || format!("found-{n}"))
                    .h(px(ROW))
                    .px_3()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap_0p5()
                    .rounded_md()
                    .cursor_pointer()
                    .when(n == self.chosen, |row| row.bg(theme.bubble))
                    .on_hover(cx.listener(move |view, over: &bool, _, cx| {
                        if *over && view.chosen != n {
                            view.chosen = n;
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(theme.muted)
                            .children(icon.map(|icon| {
                                svg()
                                    .path(icon)
                                    .flex_none()
                                    .size(px(ICON))
                                    .text_color(theme.muted)
                            }))
                            .child(div().flex_1().min_w_0().child(line(who)))
                            .children(day.map(|day| div().flex_none().child(day))),
                    )
                    .child(line(snippet).marked(places, theme.selection.into()))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| view.pick(n, cx))),
            )
            .into_any_element()
    }

    fn results(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let said = &words().chat;
        let note = |note: &'static str| {
            div()
                .debug_selector(|| String::from("find-note"))
                .flex_none()
                .flex()
                .justify_center()
                .py_6()
                .px_5()
                .child(line(note))
                .into_any_element()
        };
        if self.state == State::Failed {
            return Some(note(said.find_failed));
        }
        if self.found.is_empty() {
            let none = !self.query.is_empty() && self.state == State::Quiet;
            return none.then(|| note(said.find_none));
        }
        let view = cx.entity().downgrade();
        let today = today(&self.zone);
        Some(
            div()
                .relative()
                .h(px(ROW * self.found.len() as f32 + LIST_EDGE * 2.))
                .min_h_0()
                .child(self.wheel.watch())
                .child(
                    list(self.list.clone(), move |n, window, cx| {
                        let theme = Theme::of(window);
                        view.update(cx, |view, cx| view.row(&theme, n, today, cx))
                            .unwrap_or_else(|_| div().into_any_element())
                    })
                    .size_full(),
                )
                .child(self.wheel.bar(Track::Own))
                .into_any_element(),
        )
    }
}

impl Render for FindView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.input.focus_handle(cx));
        }
        self.look_further(cx);
        let theme = Theme::of(window);
        let results = self.results(cx);
        let field = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .pl_5()
            .pr_3()
            .py_2()
            .child(
                svg()
                    .path(SEARCH_ICON)
                    .flex_none()
                    .size(px(15.))
                    .text_color(theme.muted),
            )
            .child(div().flex_1().min_w_0().child(self.input.clone()))
            .child(
                icon_button("find-close", CLOSE_ICON, words().screen.close, &theme)
                    .in_tab_order(&theme)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(Closed))),
            );
        let card = div()
            .id("find-card")
            .debug_selector(|| String::from("find-card"))
            .occlude()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(FIND))
            .max_h_full()
            .rounded_xl()
            .card(&theme)
            .overflow_hidden()
            .track_focus(&self.focus)
            .holds_tabs(&self.focus)
            .capture_action(cx.listener(|view, _: &Up, _, cx| {
                if let Some(n) = view.chosen.checked_sub(1) {
                    view.choose(n, cx);
                }
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|view, _: &Down, _, cx| {
                view.choose(view.chosen + 1, cx);
                cx.stop_propagation();
            }))
            .on_action(cx.listener(|view, _: &Submit, _, cx| {
                if view.found_for == view.query && !view.input.read(cx).composing() {
                    view.pick(view.chosen, cx);
                }
            }))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(Closed);
                    cx.stop_propagation();
                }
            }))
            .child(field)
            .children(results.map(|results| {
                div()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .border_t(px(hairline(window)))
                    .border_color(theme.line)
                    .child(results)
            }));
        div()
            .keyboard_root()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .p(px(MARGIN))
            .font(typeface())
            .text_color(theme.text)
            .text_sm()
            .line_height(px(21.))
            .child(
                div()
                    .id("find-scrim")
                    .debug_selector(|| String::from("find-scrim"))
                    .occlude()
                    .absolute()
                    .inset_0()
                    .bg(theme.scrim)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.emit(Closed)),
                    ),
            )
            .child(card)
    }
}

fn speaker(said: &ToWindow) -> (String, Option<&'static str>) {
    match said {
        ToWindow::Traffic { channel, place, .. } if channel == ROUTINE => {
            (place.clone(), Some(CLOCK_ICON))
        }
        ToWindow::Traffic { channel, who, .. } if who == "dotori" => {
            (identity::name(), channel_icon(channel))
        }
        ToWindow::Traffic { channel, .. } => (String::from(words().chat.me), channel_icon(channel)),
        ToWindow::Owner { .. } => (String::from(words().chat.me), None),
        _ => (identity::name(), None),
    }
}

fn snippet(said: &ToWindow, query: &Query) -> (String, Vec<Range<usize>>) {
    let text = past::text_of(said).unwrap_or_default();
    let by_owner = match said {
        ToWindow::Owner { .. } => true,
        ToWindow::Traffic { who, .. } => who != "dotori",
        _ => false,
    };
    let whole = if by_owner {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        notices::flat(text)
    };
    let first = query.places(&whole).into_iter().next();
    let from = first.map_or(0, |place| start_near(&whole, &place));
    let shown = if from == 0 {
        whole
    } else {
        format!("…{}", &whole[from..])
    };
    let places = query.places(&shown);
    (shown, places)
}

fn start_near(text: &str, place: &Range<usize>) -> usize {
    if text[..place.end].graphemes(true).count() <= AHEAD {
        return 0;
    }
    let lead = text[..place.start]
        .grapheme_indices(true)
        .rev()
        .take(LEAD)
        .last()
        .map_or(place.start, |(at, _)| at);
    text[lead..place.start]
        .find(' ')
        .map_or(lead, |blank| lead + blank + 1)
}

#[cfg(test)]
#[path = "find.test.rs"]
mod tests;
