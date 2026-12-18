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
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::window::cut::cut;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::fold::Folding;
use crate::window::fold::measured;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::line::line;
use crate::window::memory_map::ChoseEntity;
use crate::window::memory_map::ChoseFact;
use crate::window::memory_map::ChoseGroup;
use crate::window::memory_map::GroupPicked;
use crate::window::memory_map::MapView;
use crate::window::memory_map::Named;
use crate::window::pages::SearchField;
use crate::window::pages::search_field;
use crate::window::parts::CLOSE_ICON;
use crate::window::parts::GRAPH_ICON;
use crate::window::parts::LIST_ICON;
use crate::window::parts::NOTEBOOK_ICON;
use crate::window::parts::TRASH_ICON;
use crate::window::parts::UNDO_ICON;
use crate::window::parts::empty_state;
use crate::window::parts::icon_button;
use crate::window::parts::prose;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::window::wheel::Wheels;
use crate::words::words;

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
    expand_first: bool,
    as_shown: Shown,
    map: Option<Entity<MapView>>,
    picked: Option<Open>,
    picked_entity: Option<Named>,
    picked_group: Option<GroupPicked>,
    wheels: Wheels,
    _refresh: Task<()>,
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
        let expand_first = asked.ends_with("first");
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
            expand_first,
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
                        view.open.retain(listed);
                        view.facts = facts;
                        if view.expand_first {
                            view.expand_first = false;
                            if view.as_shown == Shown::Map {
                                if let Some(id) = view.facts.first().map(|fact| fact.id.clone()) {
                                    view.choose(id, cx);
                                }
                            } else if view.open.get().is_none()
                                && let Some(id) = view.facts.first().map(|fact| fact.id.clone())
                            {
                                view.open.open_only_held(id.clone(), || Open::new(id), cx);
                            }
                        }
                        if let Some(id) = view.open.get().map(|open| open.id.clone()) {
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

    fn mapped(&self, theme: &Theme, map: Entity<MapView>, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap_4()
            .size_full()
            .child(div().flex_1().min_w_0().h_full().child(map))
            .children(
                self.picked
                    .as_ref()
                    .map(|picked| self.panel(theme, picked, cx)),
            )
            .children(
                self.picked_entity
                    .as_ref()
                    .map(|named| self.entity_panel(theme, named, cx)),
            )
            .children(
                self.picked_group
                    .as_ref()
                    .map(|group| self.group_panel(theme, group, cx)),
            )
    }

    fn group_panel(&self, theme: &Theme, group: &GroupPicked, cx: &mut Context<Self>) -> Div {
        let said = &words().memory;
        let close = icon_button("memory-map-close-group", CLOSE_ICON, said.close_fact, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(map) = &view.map {
                    map.update(cx, |map, cx| map.choose_fact(None, cx));
                }
                view.picked_group = None;
                cx.notify();
            }));
        let mut names = boxed(theme, said.alias);
        for (id, name) in &group.names {
            let mut row = div()
                .id(SharedString::from(format!("memory-group-name-row-{id}")))
                .debug_selector({
                    let selector = format!("memory-group-name-{id}");
                    move || selector.clone()
                })
                .w_full()
                .flex()
                .items_center()
                .items_center()
                .gap_2()
                .child(name_line(theme, name.clone()));
            if self.can_forget {
                let id = id.clone();
                row = row.child(
                    icon_button("memory-split-group-name", UNDO_ICON, said.split, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.split_group_name(&id, cx);
                        })),
                );
            }
            names = names.child(row);
        }
        let mut members = boxed(theme, said.members);
        for (id, name) in &group.members {
            let picked = id.clone();
            let mut row = div()
                .id(SharedString::from(format!("memory-group-member-row-{id}")))
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id(SharedString::from(format!("memory-group-member-{id}")))
                        .debug_selector({
                            let selector = format!("memory-group-member-{id}");
                            move || selector.clone()
                        })
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .py_0p5()
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|row| row.bg(theme.bubble))
                        .child(name_line(theme, name.clone()))
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(map) = &view.map {
                                map.update(cx, |map, cx| map.choose_entity(&picked, cx));
                            }
                        })),
                );
            if self.can_forget {
                let (entity, group) = (id.clone(), group.name.to_string());
                row = row.child(
                    icon_button("memory-group-leave", UNDO_ICON, said.leave_group, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.leave_group(&entity, &group, cx);
                        })),
                );
            }
            members = members.child(row);
        }
        div()
            .debug_selector(|| "memory-map-group-panel".to_owned())
            .flex_none()
            .w(px(PANEL))
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().pt_1().child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(LINE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(prose(&group.name)),
                        ),
                    )
                    .child(close),
            )
            .when(!group.names.is_empty(), |panel| panel.child(names))
            .when(!group.members.is_empty(), |panel| panel.child(members))
    }

    fn split_group_name(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(group) = &mut self.picked_group {
            group.names.retain(|(name, _)| name != id);
        }
        cx.emit(SplitGroupName { id: id.to_owned() });
        cx.notify();
    }

    fn entity_panel(&self, theme: &Theme, named: &Named, cx: &mut Context<Self>) -> Div {
        let said = &words().memory;
        let close = icon_button(
            "memory-map-close-entity",
            CLOSE_ICON,
            said.close_fact,
            theme,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some(map) = &view.map {
                map.update(cx, |map, cx| map.choose_fact(None, cx));
            }
            view.picked_entity = None;
            cx.notify();
        }));
        let mut names = boxed(theme, said.alias);
        for (id, name) in &named.aliases {
            let mut row = div()
                .id(SharedString::from(format!("memory-alias-row-{id}")))
                .debug_selector({
                    let selector = format!("memory-alias-{id}");
                    move || selector.clone()
                })
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .child(name_line(theme, name.clone()));
            if self.can_forget {
                let id = id.clone();
                row = row.child(
                    icon_button("memory-split-alias", UNDO_ICON, said.split, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.split_alias(&id, cx);
                        })),
                );
            }
            names = names.child(row);
        }
        let mut groups = boxed(theme, said.groups);
        for group in &named.groups {
            let mut row = div()
                .id(SharedString::from(format!("memory-group-row-{group}")))
                .debug_selector({
                    let selector = format!("memory-group-{group}");
                    move || selector.clone()
                })
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .child(name_line(theme, group.clone()));
            if self.can_forget {
                let (entity, group) = (named.id.clone(), group.to_string());
                row = row.child(
                    icon_button("memory-leave-group", UNDO_ICON, said.leave_group, theme)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.leave_group(&entity, &group, cx);
                        })),
                );
            }
            groups = groups.child(row);
        }
        let mut facts = boxed(theme, said.fact_column);
        for (id, text) in &named.facts {
            let picked = id.clone();
            facts = facts.child(
                div()
                    .id(SharedString::from(format!("memory-entity-fact-{id}")))
                    .debug_selector({
                        let selector = format!("memory-entity-fact-{id}");
                        move || selector.clone()
                    })
                    .flex()
                    .py_0p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.bubble))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text)
                            .child(prose(text)),
                    )
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(map) = &view.map {
                            map.update(cx, |map, cx| map.pick_fact(&picked, cx));
                        }
                    })),
            );
        }
        div()
            .debug_selector(|| "memory-map-entity-panel".to_owned())
            .flex_none()
            .w(px(PANEL))
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().pt_1().child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(LINE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(prose(&named.name)),
                        ),
                    )
                    .child(close),
            )
            .when(!named.aliases.is_empty(), |panel| panel.child(names))
            .when(!named.groups.is_empty(), |panel| panel.child(groups))
            .when(!named.facts.is_empty(), |panel| {
                panel.child(
                    self.wheels
                        .scroller("memory-entity-facts")
                        .flex_1()
                        .min_h_0()
                        .child(facts),
                )
            })
    }

    fn leave_group(&mut self, entity: &str, group: &str, cx: &mut Context<Self>) {
        if let Some(named) = &mut self.picked_entity {
            named.groups.retain(|held| held.as_ref() != group);
        }
        if let Some(picked) = &mut self.picked_group
            && picked.name.as_ref() == group
        {
            picked.members.retain(|(member, _)| member != entity);
        }
        cx.emit(LeaveGroup {
            entity: entity.to_owned(),
            group: group.to_owned(),
        });
        cx.notify();
    }

    fn split_alias(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(named) = &mut self.picked_entity {
            named.aliases.retain(|(alias, _)| alias != id);
        }
        cx.emit(SplitAlias { id: id.to_owned() });
        cx.notify();
    }

    fn panel(&self, theme: &Theme, picked: &Open, cx: &mut Context<Self>) -> Div {
        let said = &words().memory;
        let close = icon_button("memory-map-close-fact", CLOSE_ICON, said.close_fact, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| {
                if let Some(map) = &view.map {
                    map.update(cx, |map, cx| map.choose_fact(None, cx));
                }
                view.pick(None, cx);
            }));
        let text = picked
            .detail
            .as_ref()
            .map(|detail| detail.fact.text.clone())
            .unwrap_or_default();
        let mut tools = div().flex().items_center().gap_1();
        if self.can_forget {
            let id = picked.id.clone();
            let erased = text.clone();
            tools = tools.child(
                icon_button("memory-map-forget", TRASH_ICON, said.erase, theme)
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ForgetFact {
                            id: id.clone(),
                            text: erased.clone(),
                        });
                    })),
            );
        }
        tools = tools.child(close);
        div()
            .debug_selector(|| "memory-map-panel".to_owned())
            .flex_none()
            .w(px(PANEL))
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div().flex().flex_col().flex_1().min_w_0().pt_1().child(
                            div()
                                .text_size(px(15.))
                                .line_height(px(LINE))
                                .child(prose(&text)),
                        ),
                    )
                    .child(tools),
            )
            .child(div().w_full().flex().flex_col().child(
                expanded(theme, picked, self.failed.is_some(), self.can_forget, cx).w_full(),
            ))
    }

    fn split(&mut self, id: &str, cx: &mut Context<Self>) {
        for open in [self.open.get_mut(), self.picked.as_mut()]
            .into_iter()
            .flatten()
        {
            if let Some(detail) = &mut open.detail {
                detail.absorbed.retain(|fact| fact.id != id);
                detail
                    .previous
                    .retain(|previous| !(previous.by_tidying && previous.fact.id == id));
                if detail.fact.id == id && detail.next.as_ref().is_some_and(|next| next.by_tidying)
                {
                    detail.next = None;
                    detail.fact.valid_to_ms = None;
                }
                if detail.fact.id == id && detail.passed {
                    detail.passed = false;
                    detail.fact.valid_to_ms = None;
                }
            }
        }
        cx.emit(SplitFact { id: id.to_owned() });
        cx.notify();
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
        let open = self.open.find(&fact.id, cx);
        let text = div()
            .flex_1()
            .min_w_0()
            .text_size(px(15.))
            .line_height(px(LINE))
            .child(fact_text(open.as_ref(), &fact.text))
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
        .folds(open, |open| {
            expanded(theme, open, self.failed.is_some(), self.can_forget, cx)
        });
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

fn fact_text(open: Option<&Folded<'_, Open>>, text: &str) -> AnyElement {
    let shown = open.map_or(0., Folded::shown);
    let cut = cut(text, 1. - shown);
    let Some(open) = open else {
        return div()
            .h(px(LINE))
            .overflow_hidden()
            .child(cut)
            .into_any_element();
    };
    let head = &open.item.head;
    let line = px(LINE);
    let tall = px(head.get()).max(line);
    div()
        .h(line + (tall - line) * shown)
        .overflow_hidden()
        .child(measured(head, div().child(cut)))
        .into_any_element()
}

fn expanded(
    theme: &Theme,
    open: &Open,
    failed: bool,
    can_split: bool,
    cx: &mut Context<MemoryView>,
) -> Div {
    let said = &words().memory;
    match &open.detail {
        Some(detail) => {
            let mut content = div().flex().flex_col().gap_4();
            for record in &detail.records {
                content = content.child(evidence_block(theme, record));
            }
            for absorbed in &detail.absorbed {
                content = content.child(absorbed_row(theme, absorbed, can_split, cx));
            }
            for previous in &detail.previous {
                let undo = (can_split && previous.by_tidying).then(|| previous.fact.id.clone());
                content =
                    content.child(related_row(theme, said.previous, &previous.fact, undo, cx));
            }
            if let Some(next) = &detail.next {
                let undo = (can_split && next.by_tidying).then(|| detail.fact.id.clone());
                content = content.child(related_row(theme, said.next, &next.fact, undo, cx));
            }
            if detail.passed
                && let Some(end) = detail.fact.valid_to_ms
            {
                content = content.child(passed_row(theme, &detail.fact.id, end, can_split, cx));
            }
            content
        }
        None => div()
            .text_xs()
            .text_color(if failed { theme.danger } else { theme.muted })
            .child(if failed { said.failed } else { said.loading }),
    }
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

fn absorbed_row(
    theme: &Theme,
    fact: &FoundFact,
    can_split: bool,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let said = &words().memory;
    let row = taken_row(
        theme,
        format!("memory-absorbed-{}", fact.id),
        said.absorbed,
        &fact.text,
        Some(date(fact.valid_from_ms)),
    );
    if !can_split {
        return row;
    }
    let id = fact.id.clone();
    row.child(
        icon_button("memory-split", UNDO_ICON, said.split, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.split(&id, cx);
            })),
    )
}

fn passed_row(
    theme: &Theme,
    id: &str,
    end: i64,
    can_split: bool,
    cx: &mut Context<MemoryView>,
) -> impl IntoElement {
    let said = &words().memory;
    let row = taken_row(
        theme,
        format!("memory-passed-{id}"),
        said.last_day,
        &date(end - 1),
        None,
    );
    if !can_split {
        return row;
    }
    let id = id.to_owned();
    row.child(
        icon_button("memory-keep-passed", UNDO_ICON, said.undo_change, theme)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.split(&id, cx);
            })),
    )
}

fn taken_row(
    theme: &Theme,
    selector: String,
    label: &'static str,
    text: &str,
    when: Option<String>,
) -> Div {
    div()
        .debug_selector(move || selector.clone())
        .flex()
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(
                    div().flex().child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text)
                            .child(prose(text)),
                    ),
                )
                .children(when.map(|when| {
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(SharedString::from(when))
                })),
        )
}

fn related_row(
    theme: &Theme,
    label: &'static str,
    fact: &FoundFact,
    undo: Option<String>,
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
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .cursor_pointer()
        .hover(|row| row.bg(theme.bubble))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted)
                        .child(label),
                )
                .child(
                    div().flex().child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(theme.text)
                            .child(prose(&fact.text)),
                    ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(SharedString::from(when)),
                ),
        )
        .children(undo.map(|undo| {
            icon_button(
                "memory-undo-change",
                UNDO_ICON,
                words().memory.undo_change,
                theme,
            )
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                cx.stop_propagation();
                view.split(&undo, cx);
            }))
        }))
        .in_tab_order(theme)
        .on_click(cx.listener(move |view, _, _, cx| view.choose(id.clone(), cx)))
}

const LINE: f32 = 24.;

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

fn name_line(theme: &Theme, name: SharedString) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .text_xs()
        .text_color(theme.text)
        .child(line(name))
}

fn boxed(theme: &Theme, title: &'static str) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .px_3()
        .py_2()
        .rounded_lg()
        .bg(theme.canvas)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.muted)
                .child(title),
        )
}

#[cfg(test)]
#[path = "memory.test.rs"]
pub(in crate::window) mod tests;
