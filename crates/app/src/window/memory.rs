//! The memory part of the settings: the facts dotori remembers, the records they rest on, and
//! the facts they replaced. A fact opens where it sits, and erasing it asks the owner in a
//! modal. Nothing here writes the graph.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dotori_memory::Evidence;
use dotori_memory::FactDetail;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use dotori_memory::MemoryOverview;
use gpui::AnimationExt;
use gpui::AnyElement;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::Global;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::window::focus::TabStopExt;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::parts::CHEVRON_ICON;
use crate::window::parts::CHEVRON_UP_ICON;
use crate::window::parts::SEARCH_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::empty_state;
use crate::window::parts::prose;
use crate::window::settings::FIELD_RADIUS;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::words::words;

const LIST: u64 = 60;
const SEARCH: u64 = 60;
const REFRESH: Duration = Duration::from_secs(3);

/// Asks the settings to offer the chosen fact for erasing in a modal: its number and what it
/// says.
#[derive(Clone)]
pub(crate) struct ForgetFact {
    pub(crate) id: String,
    pub(crate) text: String,
}

impl gpui::EventEmitter<ForgetFact> for MemoryView {}

/// The memory part. It reads the graph in the window, beside the daemon that writes it, and
/// loads off the drawing thread. One fact opens in place, so the part reads like the rest of the
/// settings instead of a screen of its own.
pub(crate) struct MemoryView {
    memory: Arc<Memory>,
    can_forget: bool,
    overview: Option<MemoryOverview>,
    facts: Vec<FoundFact>,
    chosen: Option<String>,
    detail: Option<FactDetail>,
    query: Entity<TextInput>,
    searching: bool,
    loading: bool,
    failed: Option<SharedString>,
    load_seq: usize,
    detail_seq: usize,
    detail_height: Rc<Cell<f32>>,
    head_height: Rc<Cell<f32>>,
    expanded_seq: usize,
    closing: Option<String>,
    close_task: Option<Task<()>>,
    shown: bool,
    expand_first: bool,
    _refresh: Task<()>,
}

// ast-grep-ignore
// rhizodb lets a process open a database file only once, so the windows keep one read handle per graph.
#[derive(Default)]
struct Shared(HashMap<PathBuf, Arc<Memory>>);

impl Global for Shared {}

/// The memory of `home`, read beside the daemon that writes it, through the one handle this
/// process keeps for it.
pub(crate) fn shared(home: &Home, cx: &mut App) -> Arc<Memory> {
    let graph = home.graph();
    let held = &mut cx.default_global::<Shared>().0;
    Arc::clone(held.entry(graph).or_insert_with(|| {
        Memory::read_only(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: true,
        })
    }))
}

impl MemoryView {
    pub(crate) fn new(home: Home, can_forget: bool, cx: &mut Context<Self>) -> Self {
        let memory = shared(&home, cx);
        let query = cx.new(|cx| TextInput::new(words().memory.search, cx));
        #[cfg(debug_assertions)]
        let expand_first = std::env::var_os("DOTORI_OPEN_MEMORY")
            .is_some_and(|asked| asked.to_string_lossy() == "first");
        #[cfg(not(debug_assertions))]
        let expand_first = false;
        let refresh = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                let keep = view.update(cx, |view, cx| {
                    if view.shown && !view.loading && view.closing.is_none() {
                        view.reload(cx);
                    }
                });
                if keep.is_err() {
                    return;
                }
            }
        });
        let mut view = Self {
            memory,
            can_forget,
            overview: None,
            facts: Vec::new(),
            chosen: None,
            detail: None,
            query,
            searching: false,
            loading: false,
            failed: None,
            load_seq: 0,
            detail_seq: 0,
            detail_height: Rc::new(Cell::new(0.)),
            head_height: Rc::new(Cell::new(0.)),
            expanded_seq: 0,
            closing: None,
            close_task: None,
            shown: true,
            expand_first,
            _refresh: refresh,
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.closing = None;
        self.close_task = None;
        self.load_seq += 1;
        let seq = self.load_seq;
        let memory = Arc::clone(&self.memory);
        let chosen = self.chosen.clone();
        let query = self.query.read(cx).text().trim().to_owned();
        let searching = !query.is_empty();
        self.searching = searching;
        self.loading = true;
        self.failed = None;
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let overview = memory.overview();
                    let facts = if searching {
                        memory
                            .search_facts_by_words(&query, SEARCH)
                            .map(|found| found.facts)
                    } else {
                        memory.latest_facts(LIST)
                    };
                    (overview, facts)
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.load_seq != seq {
                    return;
                }
                view.loading = false;
                match loaded {
                    (Ok(overview), Ok(facts)) => {
                        view.overview = Some(overview);
                        let kept = chosen.filter(|id| facts.iter().any(|fact| &fact.id == id));
                        view.chosen = kept;
                        view.facts = facts;
                        if view.expand_first {
                            view.expand_first = false;
                            if view.chosen.is_none() {
                                view.chosen = view.facts.first().map(|fact| fact.id.clone());
                            }
                        }
                        if view.chosen.is_none() {
                            view.detail = None;
                        }
                        if let Some(id) = view.chosen.clone() {
                            view.load_detail(id, cx);
                        }
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        eprintln!("dotori: memory view: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        view.overview = None;
                        view.facts.clear();
                        view.chosen = None;
                        view.detail = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        if self.chosen.as_deref() == Some(id.as_str()) {
            if self.closing.is_none() {
                self.close(cx);
            }
            return;
        }
        self.closing = None;
        self.close_task = None;
        self.expanded_seq += 1;
        self.detail_height.set(0.);
        self.head_height.set(0.);
        self.chosen = Some(id.clone());
        self.failed = None;
        self.load_detail(id, cx);
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_none() {
            return;
        }
        self.expanded_seq += 1;
        self.closing = self.chosen.clone();
        let wait = MESSAGE_ENTER.duration;
        self.close_task = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(wait).await;
            let _ = view.update(cx, |view, cx| {
                view.chosen = None;
                view.detail = None;
                view.closing = None;
                view.detail_height.set(0.);
                view.head_height.set(0.);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn load_detail(&mut self, id: String, cx: &mut Context<Self>) {
        self.detail_seq += 1;
        let seq = self.detail_seq;
        let memory = Arc::clone(&self.memory);
        let wanted = id.clone();
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move { memory.fact_detail(&wanted) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.detail_seq != seq || view.chosen.as_deref() != Some(id.as_str()) {
                    return;
                }
                match loaded {
                    Ok(Some(detail)) => view.detail = Some(detail),
                    Ok(None) => {
                        view.failed = Some(SharedString::from(words().memory.no_match));
                        view.chosen = None;
                        view.detail = None;
                    }
                    Err(error) => {
                        eprintln!("dotori: memory detail: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        view.detail = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        if shown && !self.loading {
            self.reload(cx);
        }
    }

    pub(crate) fn remembers_nothing(&self) -> bool {
        !self.searching && self.overview.is_some() && self.facts.is_empty()
    }

    fn fact_row(
        &self,
        theme: &Theme,
        fact: &FoundFact,
        budget: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = fact.id.clone();
        let said = fact.text.clone();
        let chosen = self.chosen.as_deref() == Some(fact.id.as_str());
        let header = div()
            .id(SharedString::from(format!("memory-fact-head-{}", fact.id)))
            .debug_selector({
                let id = fact.id.clone();
                move || format!("memory-fact-head-{id}")
            })
            .flex()
            .items_start()
            .gap_3()
            .px_3()
            .py_3()
            .cursor_pointer()
            .when(!chosen, |row| {
                row.hover(|row| row.bg(theme.bubble).rounded_lg())
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(15.))
                    .line_height(px(LINE))
                    .map(|text| {
                        let line = SharedString::from(one_line(&fact.text, budget));
                        if chosen {
                            text.child(self.whole_text(&fact.text, line))
                        } else {
                            text.truncate().child(line)
                        }
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(self.can_forget, |right| {
                        let id = fact.id.clone();
                        let selector = format!("memory-forget-{}", fact.id);
                        right.child(
                            div()
                                .id(SharedString::from(selector.clone()))
                                .debug_selector(move || selector.clone())
                                .size(px(24.))
                                .rounded_md()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|button| button.bg(theme.canvas))
                                .child(svg().path(TRASH_ICON).size(px(14.)).text_color(theme.muted))
                                .in_tab_order(theme)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(ForgetFact {
                                        id: id.clone(),
                                        text: said.clone(),
                                    });
                                })),
                        )
                    })
                    .child(
                        svg()
                            .path(if chosen {
                                CHEVRON_UP_ICON
                            } else {
                                CHEVRON_ICON
                            })
                            .size(px(14.))
                            .text_color(if chosen { theme.text } else { theme.muted }),
                    ),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)));
        div()
            .id(SharedString::from(format!("memory-fact-{}", fact.id)))
            .debug_selector({
                let id = fact.id.clone();
                move || format!("memory-fact-{id}")
            })
            .flex()
            .flex_col()
            .rounded_lg()
            .when(chosen, |row| row.bg(theme.bubble))
            .child(header)
            .when(chosen, |row| row.child(self.expanded(theme, cx)))
    }

    fn whole_text(&self, text: &str, line: SharedString) -> AnyElement {
        let measured = self.head_height.get().max(LINE);
        let whole = measured_by(
            &self.head_height,
            div().font_weight(FontWeight::MEDIUM).child(prose(text)),
        );
        if cfg!(test) {
            return self.unfolding("memory-head", whole, |head, _| head);
        }
        let line = self.unfolding(
            "memory-head-line",
            div().h(px(LINE)).truncate().child(line),
            |line, t| line.opacity(1. - t),
        );
        let whole = self.unfolding(
            "memory-head-whole",
            div().mt(px(-LINE)).child(whole),
            |whole, t| whole.opacity(t),
        );
        self.unfolding(
            "memory-head",
            div().h(px(LINE)).overflow_hidden().child(line).child(whole),
            move |head, t| head.h(px(LINE + (measured - LINE) * t)),
        )
    }

    fn unfolding(
        &self,
        name: &'static str,
        element: Div,
        style: impl Fn(Div, f32) -> Div + 'static,
    ) -> AnyElement {
        let seq = self.expanded_seq;
        if self.closing.is_some() {
            element
                .with_animation((name, seq), MESSAGE_ENTER.animation(), move |element, t| {
                    style(element, 1. - t)
                })
                .into_any_element()
        } else {
            element
                .with_animation((name, seq), MESSAGE_ENTER.animation(), style)
                .into_any_element()
        }
    }

    fn expanded(&self, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let said = &words().memory;
        let Some(detail) = &self.detail else {
            let notice = if self.failed.is_some() {
                said.failed
            } else {
                said.loading
            };
            return div()
                .px_3()
                .pb_3()
                .text_xs()
                .text_color(if self.failed.is_some() {
                    theme.danger
                } else {
                    theme.muted
                })
                .child(notice)
                .into_any_element();
        };
        let mut content = div()
            .flex()
            .flex_col()
            .gap_4()
            .px_3()
            .pb_4()
            .child(div().h(px(1.)).bg(theme.line));
        for record in &detail.records {
            content = content.child(evidence_block(theme, record));
        }
        if let Some(previous) = &detail.previous {
            content = content.child(related_row(theme, said.previous, previous, cx));
        }
        if let Some(next) = &detail.next {
            content = content.child(related_row(theme, said.next, next, cx));
        }
        let measured = self.detail_height.get();
        let body = measured_by(&self.detail_height, content);
        if cfg!(test) {
            return self.unfolding("memory-body", body, |body, _| body);
        }
        self.unfolding(
            "memory-body",
            div().h(px(0.)).overflow_hidden().child(body),
            move |body, t| body.h(px(measured * t)).opacity(t),
        )
    }
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let said = &words().memory;
        let budget = one_line_budget(window);
        if self.remembers_nothing() {
            return nothing_yet(&theme).into_any_element();
        }
        let mut part = div().flex().flex_col().gap_5().child(
            search_field(&theme, window, cx, &self.query)
                .flex_1()
                .on_action(cx.listener(|view, _: &Submit, _, cx| view.search(cx))),
        );
        if let Some(overview) = &self.overview
            && overview.records > 0
        {
            part = part.child(
                div()
                    .text_xs()
                    .text_color(theme.muted)
                    .child((said.overview)(overview.records, overview.facts)),
            );
        }
        if self.loading && self.facts.is_empty() {
            part = part.child(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.loading),
            );
        } else if let Some(failed) = &self.failed
            && self.facts.is_empty()
        {
            part = part.child(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(prose(failed)),
            );
        } else if self.facts.is_empty() {
            part = part.child(
                div()
                    .py_2()
                    .text_xs()
                    .text_color(theme.muted)
                    .child(said.no_match),
            );
        }
        for fact in &self.facts {
            part = part.child(self.fact_row(&theme, fact, budget, cx));
        }
        part.into_any_element()
    }
}

fn nothing_yet(theme: &Theme) -> impl IntoElement {
    let said = &words().memory;
    empty_state(theme, said.empty, said.empty_hint).debug_selector(|| String::from("memory-empty"))
}

fn evidence_block(theme: &Theme, record: &Evidence) -> impl IntoElement {
    let mut meta = div()
        .flex()
        .gap_x(px(8.))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(theme.muted);
    if let Some(channel) = record
        .channel
        .as_deref()
        .filter(|channel| *channel != "app")
    {
        meta = meta.child(SharedString::from(channel.to_owned()));
    }
    meta = meta.child(stamp(record.at_ms));
    div()
        .flex()
        .items_start()
        .gap_2()
        .py_1()
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(20.))
                .text_color(theme.muted)
                .child("“"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .child(prose(record.text.as_deref().unwrap_or(""))),
                )
                .child(meta),
        )
}

fn related_row(
    theme: &Theme,
    label: &'static str,
    fact: &FoundFact,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let id = fact.id.clone();
    let when = match fact.valid_to_ms {
        Some(end) => format!("{} ~ {}", date(fact.valid_from_ms), date(end)),
        None => date(fact.valid_from_ms),
    };
    div()
        .id(SharedString::from(format!("memory-related-{}", fact.id)))
        .debug_selector({
            let id = fact.id.clone();
            move || format!("memory-related-{id}")
        })
        .flex()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .cursor_pointer()
        .hover(|row| row.bg(theme.bubble))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text)
                .child(prose(&fact.text)),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(SharedString::from(when)),
        )
        .in_tab_order(theme)
        .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)))
}

fn search_field(theme: &Theme, window: &Window, cx: &App, input: &Entity<TextInput>) -> Div {
    let focus = input.focus_handle(cx);
    let ring =
        (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into());
    let width = hairline(window);
    framed(
        ring,
        FIELD_RADIUS - width,
        width,
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1p5()
            .rounded(px(FIELD_RADIUS - width))
            .bg(theme.canvas)
            .text_size(px(13.))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(
                svg()
                    .path(SEARCH_ICON)
                    .size(px(15.))
                    .text_color(theme.muted),
            )
            .child(div().flex_1().min_w_0().child(input.clone())),
    )
}

const LINE: f32 = 24.;

fn measured_by(height: &Rc<Cell<f32>>, content: Div) -> Div {
    let height = Rc::clone(height);
    div().relative().flex_none().child(content).child(
        canvas(
            move |bounds, window, _| {
                let seen: f32 = bounds.size.height.into();
                if (height.get() - seen).abs() > 0.5 {
                    height.set(seen);
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

fn one_line_budget(window: &Window) -> f32 {
    (f32::from(window.viewport_size().width) - 390.).max(160.)
}

fn one_line(text: &str, budget: f32) -> String {
    let text = text.replace('\n', " ");
    let mut used = 0.0;
    let mut line = String::new();
    for ch in text.chars() {
        let width = char_width(ch);
        if used + width > budget - 13. {
            line.push('…');
            return line;
        }
        used += width;
        line.push(ch);
    }
    line
}

fn char_width(ch: char) -> f32 {
    if ch.is_ascii() { 7.5 } else { 13.5 }
}

fn date(at_ms: i64) -> String {
    stamp_with(at_ms, "%Y-%m-%d")
}

fn stamp(at_ms: i64) -> String {
    stamp_with(at_ms, "%Y-%m-%d %H:%M")
}

fn stamp_with(at_ms: i64, format: &str) -> String {
    Timestamp::from_millisecond(at_ms)
        .map(|at| {
            at.to_zoned_datetime(TimeZone::system())
                .strftime(format)
                .to_string()
        })
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "memory.test.rs"]
pub(in crate::window) mod tests;
