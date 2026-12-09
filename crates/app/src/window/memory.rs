//! The memory page: the facts dotori remembers, the records they rest on, and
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
use gpui::AnyElement;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::Global;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::window::focus::TabStopExt;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::line::line;
use crate::window::motion::Fold;
use crate::window::parts::NOTEBOOK_ICON;
use crate::window::parts::empty_state;
use crate::window::parts::prose;
use crate::window::parts::search_field;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::words;

const LIST: u64 = 60;
const SEARCH: u64 = 60;
const REFRESH: Duration = Duration::from_secs(3);
const LEARNED: f32 = 84.;

/// Asks the page to offer the chosen fact for erasing in a modal: its number and what it
/// says.
#[derive(Clone)]
pub(crate) struct ForgetFact {
    pub(crate) id: String,
    pub(crate) text: String,
}

impl gpui::EventEmitter<ForgetFact> for MemoryView {}

/// The memory page's list. It reads the graph in the window, beside the daemon that writes it,
/// and loads off the drawing thread. One fact opens in place in the list.
pub(crate) struct MemoryView {
    memory: Arc<Memory>,
    can_forget: bool,
    overview: Option<MemoryOverview>,
    facts: Vec<FoundFact>,
    open: Option<Open>,
    leaving: Option<Open>,
    query: Entity<TextInput>,
    searching: bool,
    loading: bool,
    failed: Option<SharedString>,
    load_seq: usize,
    detail_seq: usize,
    shown: bool,
    expand_first: bool,
    _refresh: Task<()>,
}

struct Open {
    id: String,
    detail: Option<FactDetail>,
    head: Rc<Cell<f32>>,
    body: Rc<Cell<f32>>,
    fold: Option<Fold>,
}

impl Open {
    fn new(id: String) -> Self {
        Self {
            id,
            detail: None,
            head: Rc::new(Cell::new(0.)),
            body: Rc::new(Cell::new(0.)),
            fold: None,
        }
    }

    fn shown(&self) -> f32 {
        self.fold.map_or(0., |fold| fold.shown())
    }

    fn opens(&self) -> bool {
        self.fold.is_none_or(|fold| fold.opens())
    }

    fn unfold(&mut self) {
        if self.fold.is_none() {
            self.fold = Some(Fold::opening());
        }
    }
}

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
                    if view.shown && !view.loading {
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
            open: None,
            leaving: None,
            query,
            searching: false,
            loading: false,
            failed: None,
            load_seq: 0,
            detail_seq: 0,
            shown: true,
            expand_first,
            _refresh: refresh,
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_seq += 1;
        let seq = self.load_seq;
        let memory = Arc::clone(&self.memory);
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
                        let listed = |open: &Open| facts.iter().any(|fact| fact.id == open.id);
                        view.open = view.open.take().filter(listed);
                        view.leaving = view.leaving.take().filter(listed);
                        view.facts = facts;
                        if view.expand_first {
                            view.expand_first = false;
                            if view.open.is_none() {
                                view.open =
                                    view.facts.first().map(|fact| Open::new(fact.id.clone()));
                            }
                        }
                        if let Some(id) = view.open.as_ref().map(|open| open.id.clone()) {
                            view.load_detail(id, cx);
                        }
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        eprintln!("dotori: memory view: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        view.overview = None;
                        view.facts.clear();
                        view.open = None;
                        view.leaving = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(open) = self.open.as_mut().filter(|open| open.id == id) {
            match &mut open.fold {
                Some(fold) => {
                    let opens = fold.opens();
                    fold.turn(!opens);
                }
                None => self.open = None,
            }
            cx.notify();
            return;
        }
        let was = self.open.take().filter(|was| was.fold.is_some());
        let mut open = match self.leaving.take() {
            Some(leaving) if leaving.id == id => leaving,
            _ => Open::new(id.clone()),
        };
        if let Some(fold) = &mut open.fold {
            fold.turn(true);
        }
        self.leaving = was.map(|mut was| {
            if let Some(fold) = &mut was.fold {
                fold.turn(false);
            }
            was
        });
        let loaded = open.detail.is_some();
        self.open = Some(open);
        self.failed = None;
        if !loaded {
            self.load_detail(id, cx);
        }
        cx.notify();
    }

    fn settle(&mut self, window: &mut Window) {
        for slot in [&mut self.open, &mut self.leaving] {
            let Some(fold) = slot.as_ref().and_then(|open| open.fold) else {
                continue;
            };
            if fold.shut() {
                *slot = None;
            } else if fold.moving() {
                fold.seen();
                window.request_animation_frame();
            }
        }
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
                if view.detail_seq != seq {
                    return;
                }
                let Some(open) = view.open.as_mut().filter(|open| open.id == id) else {
                    return;
                };
                match loaded {
                    Ok(Some(detail)) => {
                        open.detail = Some(detail);
                        open.unfold();
                    }
                    Ok(None) => {
                        view.failed = Some(SharedString::from(words().memory.no_match));
                        view.open = None;
                    }
                    Err(error) => {
                        eprintln!("dotori: memory detail: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        open.detail = None;
                        open.unfold();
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

    #[cfg(test)]
    pub(crate) fn is_shown(&self) -> bool {
        self.shown
    }

    pub(crate) fn remembers_nothing(&self) -> bool {
        !self.searching && self.overview.is_some() && self.facts.is_empty()
    }

    fn fact_row(&self, theme: &Theme, fact: &FoundFact, cx: &mut Context<Self>) -> Row {
        let said = &words().memory;
        let id = fact.id.clone();
        let open = [&self.open, &self.leaving]
            .into_iter()
            .flatten()
            .find(|open| open.id == fact.id);
        let text = div()
            .flex_1()
            .min_w_0()
            .text_size(px(15.))
            .line_height(px(LINE))
            .map(|text| {
                if let Some(open) = open {
                    text.child(whole_text(open, &fact.text))
                } else {
                    text.child(line(fact.text.clone()))
                }
            })
            .into_any_element();
        let row = Row::new(
            format!("memory-fact-{}", fact.id),
            vec![
                text,
                table::said(stamp_with(fact.created_ms, "%Y-%m-%d"), theme.muted),
            ],
        )
        .opens(cx.listener({
            let id = id.clone();
            move |view, _, _, cx| view.choose(id.clone(), cx)
        }))
        .folds(
            open.is_some_and(Open::opens),
            open.map(|open| expanded(theme, open, self.failed.is_some(), cx)),
        );
        if !self.can_forget {
            return row;
        }
        let text = fact.text.clone();
        row.removed_by(
            table::remove(
                theme,
                SharedString::from(format!("memory-forget-{}", fact.id)),
                said.erase,
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ForgetFact {
                    id: id.clone(),
                    text: text.clone(),
                });
            })),
        )
    }
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle(window);
        let theme = Theme::of(window);
        let said = &words().memory;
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
        if !self.facts.is_empty() {
            let rows = self
                .facts
                .iter()
                .map(|fact| self.fact_row(&theme, fact, cx))
                .collect();
            part = part.child(table(
                &theme,
                &[
                    Column {
                        name: said.fact_column,
                        width: Width::Rest,
                    },
                    Column {
                        name: said.learned_column,
                        width: Width::Fixed(LEARNED),
                    },
                ],
                rows,
            ));
        }
        part.into_any_element()
    }
}

fn whole_text(open: &Open, text: &str) -> AnyElement {
    let measured = open.head.get().max(LINE);
    let shown = if measured > LINE + 0.5 {
        open.shown()
    } else {
        0.
    };
    let whole = measured_by(&open.head, div().child(prose(text)));
    div()
        .h(px(LINE + (measured - LINE) * shown))
        .overflow_hidden()
        .child(
            div()
                .h(px(LINE))
                .opacity(1. - shown)
                .child(line(text.to_owned())),
        )
        .child(div().mt(px(-LINE)).opacity(shown).child(whole))
        .into_any_element()
}

fn expanded(theme: &Theme, open: &Open, failed: bool, cx: &mut Context<MemoryView>) -> AnyElement {
    let said = &words().memory;
    let content = match &open.detail {
        Some(detail) => {
            let mut content = div().flex().flex_col().gap_4();
            for record in &detail.records {
                content = content.child(evidence_block(theme, record));
            }
            if let Some(previous) = &detail.previous {
                content = content.child(related_row(theme, said.previous, previous, cx));
            }
            if let Some(next) = &detail.next {
                content = content.child(related_row(theme, said.next, next, cx));
            }
            content
        }
        None => div()
            .text_xs()
            .text_color(if failed { theme.danger } else { theme.muted })
            .child(if failed { said.failed } else { said.loading }),
    };
    let shown = open.shown();
    div()
        .h(px(open.body.get() * shown))
        .overflow_hidden()
        .opacity(shown)
        .child(measured_by(&open.body, content.pb_4()))
        .into_any_element()
}

fn nothing_yet(theme: &Theme) -> impl IntoElement {
    let said = &words().memory;
    empty_state(theme, NOTEBOOK_ICON, said.empty, said.empty_hint)
        .debug_selector(|| String::from("memory-empty"))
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
