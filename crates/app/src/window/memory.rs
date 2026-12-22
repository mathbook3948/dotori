//! The memory page: the facts dotori remembers, the records they rest on, and
//! the facts they replaced. A fact opens where it sits, and erasing it asks the owner in a
//! modal. Nothing here writes the graph.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dotori_memory::FactDetail;
use dotori_memory::FoundFact;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use dotori_memory::MemoryOverview;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Global;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use crate::home::Home;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folding;
use crate::window::icons::GRAPH_ICON;
use crate::window::icons::LIST_ICON;
use crate::window::icons::NOTEBOOK_ICON;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::memory_map::ChoseEntity;
use crate::window::memory_map::ChoseFact;
use crate::window::memory_map::ChoseGroup;
use crate::window::memory_map::GroupPicked;
use crate::window::memory_map::MapView;
use crate::window::memory_map::Named;
use crate::window::pages::SearchField;
use crate::window::pages::search_field;
use crate::window::parts::empty_state;
use crate::window::parts::icon_button;
use crate::window::parts::prose;
use crate::window::table::Column;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::window::wheel::Wheels;
use crate::words::words;

mod facts;
mod picked;
mod worded;

pub(crate) use worded::listed;
pub(crate) use worded::shown;

const LIST: u64 = 60;
const SEARCH: u64 = 60;
const REFRESH: Duration = Duration::from_secs(3);
const LEARNED: f32 = 84.;
const PANEL: f32 = 300.;

/// How the memory page shows the facts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    #[default]
    List,
    Map,
}

/// Asks the page to offer the chosen fact for erasing in a modal: its number and what it
/// says.
#[derive(Clone)]
pub(crate) struct ForgetFact {
    pub(crate) id: String,
    pub(crate) text: String,
}

impl gpui::EventEmitter<ForgetFact> for MemoryView {}

/// Asks the daemon to take the fact `id` back out of the fact that absorbed it.
pub(crate) struct SplitFact {
    pub(crate) id: String,
}

impl gpui::EventEmitter<SplitFact> for MemoryView {}

/// Asks the daemon to split the alias `id` back off into the entity it was.
pub(crate) struct SplitAlias {
    pub(crate) id: String,
}

impl gpui::EventEmitter<SplitAlias> for MemoryView {}

/// Asks the daemon to take the entity `entity` out of the group named `group`.
pub(crate) struct LeaveGroup {
    pub(crate) entity: String,
    pub(crate) group: String,
}

impl gpui::EventEmitter<LeaveGroup> for MemoryView {}

/// Asks the daemon to split the other name `id` of a group back off into the group it was.
pub(crate) struct SplitGroupName {
    pub(crate) id: String,
}

impl gpui::EventEmitter<SplitGroupName> for MemoryView {}

/// The memory page's list. It reads the graph in the window, beside the daemon that writes it,
/// and loads off the drawing thread. One fact opens in place in the list.
pub(crate) struct MemoryView {
    memory: Arc<Memory>,
    can_forget: bool,
    overview: Option<MemoryOverview>,
    facts: Vec<FoundFact>,
    open: Folding<Open>,
    query: Entity<TextInput>,
    searching: bool,
    loading: bool,
    failed: Option<SharedString>,
    load_seq: usize,
    detail_seq: usize,
    shown: bool,
    wanted: Option<Wanted>,
    as_shown: Shown,
    map: Option<Entity<MapView>>,
    picked: Option<Open>,
    picked_entity: Option<Named>,
    picked_group: Option<GroupPicked>,
    wheels: Wheels,
    _refresh: Task<()>,
}

enum Wanted {
    Newest,
    Fact(String),
}

struct Open {
    id: String,
    detail: Option<FactDetail>,
    head: Rc<Cell<f32>>,
}

impl Open {
    fn new(id: String) -> Self {
        Self {
            id,
            detail: None,
            head: Rc::new(Cell::new(0.)),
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
        let asked = std::env::var_os("DOTORI_OPEN_MEMORY")
            .map(|asked| asked.to_string_lossy().into_owned())
            .unwrap_or_default();
        #[cfg(not(debug_assertions))]
        let asked = String::new();
        let wanted = asked.ends_with("first").then_some(Wanted::Newest);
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
            open: Folding::default(),
            query,
            searching: false,
            loading: false,
            failed: None,
            load_seq: 0,
            detail_seq: 0,
            shown: true,
            wanted,
            as_shown: Shown::default(),
            map: None,
            picked: None,
            picked_entity: None,
            picked_group: None,
            wheels: Wheels::default(),
            _refresh: refresh,
        };
        if let Some((_, words)) = asked.split_once('?') {
            view.query.update(cx, |query, cx| query.set_text(words, cx));
        }
        if asked.starts_with("map") {
            view.show_as(Shown::Map, cx);
        } else {
            view.reload(cx);
        }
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
        if let Some(map) = &self.map
            && self.as_shown == Shown::Map
        {
            let query = searching.then(|| query.clone());
            map.update(cx, |map, cx| map.load(query, cx));
        }
        let kept = match &self.wanted {
            Some(Wanted::Fact(id)) => Some(id.clone()),
            Some(Wanted::Newest) => None,
            None => self.open.get().map(|open| open.id.clone()),
        };
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move {
                    let overview = memory.overview();
                    let facts = if searching {
                        memory
                            .search_facts_by_words(&query, SEARCH)
                            .map(|found| found.facts)
                    } else {
                        memory
                            .latest_facts(LIST)
                            .and_then(|facts| with_kept(&memory, facts, kept))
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
                        view.open.retain(listed);
                        view.facts = facts;
                        if searching
                            && let Some(Wanted::Fact(id)) = &view.wanted
                            && !view.facts.iter().any(|fact| &fact.id == id)
                        {
                            view.query.update(cx, |query, cx| query.set_text("", cx));
                            view.reload(cx);
                            return;
                        }
                        let wanted = match view.wanted.take() {
                            Some(Wanted::Newest) => view.facts.first().map(|fact| fact.id.clone()),
                            Some(Wanted::Fact(id)) => Some(id),
                            None => None,
                        };
                        if let Some(id) = wanted {
                            view.open_wanted(id, cx);
                        }
                        if view.as_shown == Shown::List
                            && let Some(id) = view.open.get().map(|open| open.id.clone())
                        {
                            view.load_detail(id, cx);
                        }
                    }
                    (Err(error), _) | (_, Err(error)) => {
                        eprintln!("dotori: memory view: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        view.overview = None;
                        view.facts.clear();
                        view.open.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the fact `id` in the list, or chooses it on the map, as a press from outside the
    /// page asks. A search that leaves the fact out is cleared, and one that lists it is kept.
    pub(crate) fn reveal(&mut self, id: String, cx: &mut Context<Self>) {
        self.wanted = Some(Wanted::Fact(id));
        self.reload(cx);
    }

    fn open_wanted(&mut self, id: String, cx: &mut Context<Self>) {
        if self.as_shown == Shown::Map {
            self.choose(id, cx);
        } else if self.facts.iter().any(|fact| fact.id == id) {
            self.open.open_only_held(id.clone(), || Open::new(id), cx);
        }
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        if self.as_shown == Shown::Map {
            if let Some(map) = &self.map {
                map.update(cx, |map, cx| map.choose_fact(Some(&id), cx));
            }
            self.pick(Some(id), cx);
            return;
        }
        if self.open.opens(&id) {
            self.open.close(&id, cx);
            cx.notify();
            return;
        }
        if !self.facts.iter().any(|fact| fact.id == id) {
            self.reveal(id, cx);
            return;
        }
        self.open
            .open_only_held(id.clone(), || Open::new(id.clone()), cx);
        let loaded = self.open.get().is_some_and(|open| open.detail.is_some());
        self.failed = None;
        if !loaded {
            self.load_detail(id, cx);
        }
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
                if view.detail_seq != seq {
                    return;
                }
                let Some(open) = view.open.get_mut().filter(|open| open.id == id) else {
                    return;
                };
                match loaded {
                    Ok(Some(detail)) => {
                        open.detail = Some(detail);
                        view.open.unfold(&id, cx);
                    }
                    Ok(None) => {
                        view.failed = Some(SharedString::from(words().memory.no_match));
                        view.open.close(&id, cx);
                    }
                    Err(error) => {
                        eprintln!("dotori: memory detail: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        open.detail = None;
                        view.open.unfold(&id, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the facts as a list or as a map.
    pub(crate) fn show_as(&mut self, shown: Shown, cx: &mut Context<Self>) {
        if self.as_shown == shown {
            return;
        }
        self.as_shown = shown;
        if shown == Shown::Map && self.map.is_none() {
            let memory = Arc::clone(&self.memory);
            let map = cx.new(|cx| MapView::new(memory, cx));
            cx.subscribe(&map, |view, _, chose: &ChoseFact, cx| {
                view.pick(chose.0.clone(), cx);
            })
            .detach();
            cx.subscribe(&map, |view, _, chose: &ChoseEntity, cx| {
                view.picked_entity = chose.0.clone();
                cx.notify();
            })
            .detach();
            cx.subscribe(&map, |view, _, chose: &ChoseGroup, cx| {
                view.picked_group = chose.0.clone();
                cx.notify();
            })
            .detach();
            self.map = Some(map);
        }
        self.reload(cx);
        cx.notify();
    }

    pub(crate) fn shown_as(&self) -> Shown {
        self.as_shown
    }

    fn pick(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let Some(id) = id else {
            self.picked = None;
            cx.notify();
            return;
        };
        self.picked = Some(Open::new(id.clone()));
        self.detail_seq += 1;
        let seq = self.detail_seq;
        let memory = Arc::clone(&self.memory);
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move { memory.fact_detail(&id) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.detail_seq != seq {
                    return;
                }
                match loaded {
                    Ok(Some(detail)) => {
                        if let Some(picked) = &mut view.picked {
                            picked.detail = Some(detail);
                        }
                    }
                    Ok(None) => view.picked = None,
                    Err(error) => {
                        eprintln!("dotori: memory detail: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The buttons that show the facts as a list or as a map, the one in use filled in.
    pub(crate) fn switch(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        if self.remembers_nothing() {
            return None;
        }
        let said = &words().memory;
        let button = |id: &'static str, icon: &'static str, name: &'static str, shown: Shown| {
            let on = self.as_shown == shown;
            icon_button(id, icon, name, theme)
                .when(on, |button| button.bg(theme.bubble))
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.show_as(shown, cx)))
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(button(
                    "memory-as-list",
                    LIST_ICON,
                    said.as_list,
                    Shown::List,
                ))
                .child(button("memory-as-map", GRAPH_ICON, said.as_map, Shown::Map)),
        )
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
    pub(crate) fn opened(&self) -> Option<&str> {
        match self.as_shown {
            Shown::Map => self.picked.as_ref(),
            Shown::List => self.open.get(),
        }
        .map(|open| open.id.as_str())
    }

    #[cfg(test)]
    pub(crate) fn is_shown(&self) -> bool {
        self.shown
    }

    pub(crate) fn remembers_nothing(&self) -> bool {
        !self.searching && self.overview.is_some() && self.facts.is_empty()
    }
}

impl MemoryView {
    /// The field that searches what dotori remembers, for the page's head. There is none while it
    /// remembers nothing.
    pub(crate) fn search_box(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<SearchField> {
        (!self.remembers_nothing()).then(|| {
            search_field(theme, window, cx, &self.query)
                .on(cx.listener(|view, _: &Submit, _, cx| view.search(cx)))
        })
    }
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.open.settle(window, cx);
        let theme = Theme::of(window);
        let said = &words().memory;
        if self.remembers_nothing() {
            return nothing_yet(&theme).into_any_element();
        }
        if self.as_shown == Shown::Map
            && let Some(map) = self.map.clone()
        {
            return self.mapped(&theme, map, cx).into_any_element();
        }
        let mut part = div().flex().flex_col().gap_5();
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

fn with_kept(
    memory: &Memory,
    mut facts: Vec<FoundFact>,
    kept: Option<String>,
) -> Result<Vec<FoundFact>, String> {
    if let Some(id) = kept
        && !facts.iter().any(|fact| fact.id == id)
        && let Some(detail) = memory.fact_detail(&id)?
    {
        facts.push(detail.fact);
    }
    Ok(facts)
}

fn nothing_yet(theme: &Theme) -> impl IntoElement {
    let said = &words().memory;
    empty_state(theme, NOTEBOOK_ICON, said.empty, said.empty_hint)
        .debug_selector(|| String::from("memory-empty"))
}

const LINE: f32 = 24.;

#[cfg(test)]
#[path = "memory.test.rs"]
pub(in crate::window) mod tests;
