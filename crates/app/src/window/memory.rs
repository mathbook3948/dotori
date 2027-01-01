//! The memory page: the facts dotori remembers, read a part of the owner's life at a time or
//! newest first, the records they rest on, and the facts they replaced. A fact opens where it
//! sits, and erasing it asks the owner in a modal. Nothing here writes the graph.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use dotori_memory::Area;
use dotori_memory::FactDetail;
use dotori_memory::Mark;
use dotori_memory::Memory;
use dotori_memory::MemoryConfig;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Global;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Task;
use gpui::Window;
use gpui::div;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use jiff::tz::TimeZone;

use crate::home::Home;
use crate::memory_book::Book;
use crate::memory_book::Heading;
use crate::memory_book::Noted;
use crate::memory_book::by_day;
use crate::memory_book::put_in;
use crate::when;
use crate::window::fold::Folding;
use crate::window::icons::NOTEBOOK_ICON;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::modal::Modal;
use crate::window::pages::SearchField;
use crate::window::pages::search_field;
use crate::window::parts::empty_state;
use crate::window::parts::prose;
use crate::window::removal::Asks;
use crate::window::theme::Theme;
use crate::window::wheel::Wheels;
use crate::worded::memory::SEARCH;
use crate::words::words;

mod facts;
mod headings;
mod nav;

const REFRESH: Duration = Duration::from_secs(3);
const LINE: f32 = 21.;
const ROW_ROOM: f32 = 12.;

/// What the memory page shows beside its list of parts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shown {
    /// The newest facts, by the day dotori learned them.
    #[default]
    Recent,
    /// The facts of one part of the owner's life.
    Of(Area),
}

/// Asks the daemon to erase the fact `id`, which the owner said yes to.
pub(crate) struct ForgetFact {
    pub(crate) id: String,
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

/// The memory page. It reads the graph in the window, beside the daemon that writes it, and
/// loads off the drawing thread. One fact opens at a time, in its place on the page.
pub(crate) struct MemoryView {
    memory: Arc<Memory>,
    can_forget: bool,
    mark: Option<Mark>,
    book: Book,
    shown: Shown,
    found: Option<Vec<Noted>>,
    aside: Option<Aside>,
    open: Folding<Open>,
    headings: Folding<()>,
    query: Entity<TextInput>,
    loading: bool,
    loaded: bool,
    failed: Option<SharedString>,
    load_seq: usize,
    detail_seq: usize,
    in_front: bool,
    wanted: Option<Wanted>,
    page: ScrollHandle,
    bring: Rc<Cell<bool>>,
    wheels: Wheels,
    _refresh: Task<()>,
    pub(super) ask: Option<Modal>,
}

impl Asks for MemoryView {
    fn question(&mut self) -> &mut Option<Modal> {
        &mut self.ask
    }
}

enum Wanted {
    Newest,
    Fact { id: String, led_by: Option<String> },
}

struct Aside {
    fact: Noted,
    seat: Seat,
}

#[derive(Clone)]
enum Seat {
    After(String),
    Under(Option<Heading>),
}

struct Open {
    id: String,
    detail: Option<FactDetail>,
}

impl Open {
    fn new(id: String) -> Self {
        Self { id, detail: None }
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
    /// The page read from `home`, scrolled by `page`.
    pub(crate) fn new(
        home: &Home,
        can_forget: bool,
        page: ScrollHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let memory = shared(home, cx);
        let query = cx.new(|cx| TextInput::new(words().memory.search, cx));
        #[cfg(debug_assertions)]
        let asked = std::env::var_os("DOTORI_OPEN_MEMORY")
            .map(|asked| asked.to_string_lossy().into_owned())
            .unwrap_or_default();
        #[cfg(not(debug_assertions))]
        let asked = String::new();
        let refresh = cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                let Ok(memory) = view.update(cx, |view, _| {
                    (view.in_front && !view.loading).then(|| Arc::clone(&view.memory))
                }) else {
                    return;
                };
                let Some(memory) = memory else {
                    continue;
                };
                let mark = cx.background_spawn(async move { memory.mark().ok() }).await;
                let keep = view.update(cx, |view, cx| {
                    let moved = mark.is_none() || view.mark != mark;
                    if moved && view.in_front && !view.loading {
                        view.reload(cx);
                    }
                });
                if keep.is_err() {
                    return;
                }
            }
        });
        let (part, searched) = asked.split_once('?').unwrap_or((&asked, ""));
        let mut view = Self {
            memory,
            can_forget,
            mark: None,
            book: Book::default(),
            shown: Area::named(part).map_or(Shown::Recent, Shown::Of),
            found: None,
            aside: None,
            open: Folding::default(),
            headings: Folding::default(),
            query,
            loading: false,
            loaded: false,
            failed: None,
            load_seq: 0,
            detail_seq: 0,
            in_front: true,
            wanted: (part == "first").then_some(Wanted::Newest),
            page,
            bring: Rc::default(),
            wheels: Wheels::default(),
            ask: None,
            _refresh: refresh,
        };
        if !searched.is_empty() {
            view.query
                .update(cx, |query, cx| query.set_text(searched, cx));
        }
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.load_seq += 1;
        let seq = self.load_seq;
        let memory = Arc::clone(&self.memory);
        let query = self.query.read(cx).text().trim().to_owned();
        self.loading = true;
        self.failed = None;
        let kept = match &self.wanted {
            Some(Wanted::Fact { id, .. }) => Some(id.clone()),
            Some(Wanted::Newest) => None,
            None => self.aside.as_ref().map(|aside| aside.fact.id.clone()),
        };
        cx.spawn(async move |view, cx| {
            let loaded = cx
                .background_spawn(async move { Loaded::read(&memory, &query, kept) })
                .await;
            let _ = view.update(cx, |view, cx| {
                if view.load_seq != seq {
                    return;
                }
                view.loading = false;
                match loaded {
                    Ok(loaded) => view.take(loaded, cx),
                    Err(error) => {
                        eprintln!("dotori: memory view: {error}");
                        view.failed = Some(SharedString::from(words().memory.failed));
                        view.mark = None;
                        view.book = Book::default();
                        view.found = None;
                        view.aside = None;
                        view.open.clear();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn take(&mut self, loaded: Loaded, cx: &mut Context<Self>) {
        let Loaded {
            mark,
            book,
            found,
            ended,
        } = loaded;
        let left = self
            .open
            .get()
            .and_then(|open| Some((open.id.clone(), self.seat_of(&open.id)?)));
        self.mark = mark;
        self.loaded = true;
        self.book = book;
        self.found = found;
        if let Shown::Of(area) = self.shown
            && self.book.chapter(area).is_none()
        {
            self.shown = Shown::Recent;
        }
        match self.wanted.take() {
            Some(Wanted::Newest) => {
                if let Some(id) = self.book.recent.first().map(|fact| fact.id.clone()) {
                    self.open_wanted(id, None, None, cx);
                }
            }
            Some(Wanted::Fact { id, led_by }) => self.open_wanted(id, led_by, ended, cx),
            None => {
                let held = self.aside.take().map(|aside| (aside.fact.id, aside.seat));
                if let Some((id, seat)) = held.or(left)
                    && !self.lists(&id)
                {
                    self.aside = ended
                        .or_else(|| self.book.fact(&id).cloned())
                        .map(|fact| Aside { fact, seat });
                }
            }
        }
        let listed: Vec<String> = self.listed().map(|fact| fact.id.clone()).collect();
        self.open.retain(|open| listed.contains(&open.id));
        if let Some(id) = self.open.get().map(|open| open.id.clone()) {
            self.load_detail(id, cx);
        }
    }

    fn listed(&self) -> impl Iterator<Item = &Noted> {
        let (found, recent, chapter) = match (&self.found, self.shown) {
            (Some(found), _) => (Some(found), None, None),
            (None, Shown::Recent) => (None, Some(&self.book.recent), None),
            (None, Shown::Of(area)) => (None, None, self.book.chapter(area)),
        };
        found
            .into_iter()
            .chain(recent)
            .flatten()
            .chain(chapter.into_iter().flat_map(|chapter| chapter.facts()))
            .chain(self.aside.as_ref().map(|aside| &aside.fact))
    }

    fn seat_of(&self, id: &str) -> Option<Seat> {
        if let Some(found) = &self.found {
            let at = found.iter().position(|fact| fact.id == id)?;
            return Some(match at.checked_sub(1) {
                Some(before) => Seat::After(found[before].id.clone()),
                None => Seat::Under(None),
            });
        }
        let Shown::Of(area) = self.shown else {
            return Some(Seat::Under(None));
        };
        let section = self
            .book
            .chapter(area)?
            .sections
            .iter()
            .find(|section| section.facts.iter().any(|fact| fact.id == id))?;
        Some(Seat::Under(section.heading.clone()))
    }

    fn lists(&self, id: &str) -> bool {
        self.listed().any(|fact| fact.id == id)
    }

    /// Opens the fact `id` on the page, as a press from outside the page asks, turning to a part
    /// that holds it when the one shown does not. A search that leaves the fact out is cleared,
    /// and one that lists it is kept.
    pub(crate) fn reveal(&mut self, id: String, cx: &mut Context<Self>) {
        self.wanted = Some(Wanted::Fact { id, led_by: None });
        self.reload(cx);
    }

    fn open_wanted(
        &mut self,
        id: String,
        led_by: Option<String>,
        ended: Option<Noted>,
        cx: &mut Context<Self>,
    ) {
        let seat = match (self.aside.take(), led_by) {
            (_, None) => None,
            (Some(aside), Some(led_by)) if aside.fact.id == led_by => Some(aside.seat),
            (_, Some(led_by)) => Some(Seat::After(led_by)),
        };
        if !self.lists(&id) {
            if let Some(fact) = ended {
                if seat.is_none() {
                    self.leave_search(cx);
                    self.shown = Shown::Recent;
                }
                let seat = seat.unwrap_or(Seat::Under(None));
                self.aside = Some(Aside { fact, seat });
            } else if let Some(area) = self.book.area_of(&id) {
                self.leave_search(cx);
                if !self.lists(&id) {
                    let recent = self.book.recent.iter().any(|fact| fact.id == id);
                    self.shown = if recent {
                        Shown::Recent
                    } else {
                        Shown::Of(area)
                    };
                }
                self.page.set_offset(point(px(0.), px(0.)));
            }
        }
        if self.lists(&id) {
            self.open.open_only_held(id.clone(), || Open::new(id), cx);
            self.bring.set(true);
        }
    }

    fn leave_search(&mut self, cx: &mut Context<Self>) {
        if self.found.take().is_some() {
            self.query.update(cx, |query, cx| query.set_text("", cx));
        }
    }

    fn follow(&mut self, id: String, cx: &mut Context<Self>) {
        if self.open.opens(&id) {
            return;
        }
        let led_by = self.open.get().map(|open| open.id.clone());
        self.wanted = Some(Wanted::Fact { id, led_by });
        self.reload(cx);
    }

    fn choose(&mut self, id: String, cx: &mut Context<Self>) {
        self.bring.set(false);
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

    /// Turns to `shown` from its top, leaving a search and closing what is open.
    pub(crate) fn turn(&mut self, shown: Shown, cx: &mut Context<Self>) {
        self.shown = shown;
        self.wanted = None;
        self.found = None;
        self.aside = None;
        self.open.clear();
        self.headings.clear();
        self.query.update(cx, |query, cx| query.set_text("", cx));
        self.page.set_offset(point(px(0.), px(0.)));
        self.reload(cx);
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

    fn search(&mut self, cx: &mut Context<Self>) {
        self.page.set_offset(point(px(0.), px(0.)));
        self.reload(cx);
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.in_front == shown {
            return;
        }
        self.in_front = shown;
        if shown && !self.loading {
            self.reload(cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn opened(&self) -> Option<&str> {
        self.open.get().map(|open| open.id.as_str())
    }

    #[cfg(test)]
    pub(crate) fn is_shown(&self) -> bool {
        self.in_front
    }

    pub(crate) fn remembers_nothing(&self) -> bool {
        self.loaded && self.found.is_none() && self.book.is_empty()
    }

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

    fn body(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let part = div().flex().flex_col().gap_8();
        if let Some(found) = &self.found {
            return part.child(self.rows(theme, self.matches(found), true, cx));
        }
        match self.shown {
            Shown::Recent => {
                let zone = TimeZone::system();
                let facts = self.newest();
                let days = by_day(facts, &zone, when::today(&zone));
                part.children(days.into_iter().map(|(day, facts)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(headings::day(theme, day))
                        .child(self.rows(theme, facts, true, cx))
                }))
            }
            Shown::Of(area) => {
                let sections = self.sections(area);
                let alone = sections.len() == 1;
                part.children(sections.into_iter().map(|(heading, facts)| {
                    let head = match heading {
                        Some(heading) => Some(self.heading(theme, heading, cx)),
                        None => (!alone).then(|| headings::rest(theme)),
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(head)
                        .child(self.rows(theme, facts, false, cx))
                }))
            }
        }
    }

    fn beside_what_led_to_it<'a>(&'a self, facts: &mut Vec<&'a Noted>) -> bool {
        let Some(Aside {
            fact,
            seat: Seat::After(led_by),
        }) = &self.aside
        else {
            return false;
        };
        let Some(at) = facts.iter().position(|other| other.id == *led_by) else {
            return false;
        };
        facts.insert(at + 1, fact);
        true
    }

    fn matches<'a>(&'a self, found: &'a [Noted]) -> Vec<&'a Noted> {
        let mut facts: Vec<&Noted> = found.iter().collect();
        if !self.beside_what_led_to_it(&mut facts)
            && let Some(aside) = &self.aside
        {
            facts.insert(0, &aside.fact);
        }
        facts
    }

    fn newest(&self) -> Vec<&Noted> {
        let mut facts: Vec<&Noted> = self.book.recent.iter().collect();
        if !self.beside_what_led_to_it(&mut facts)
            && let Some(aside) = &self.aside
        {
            put_in(&mut facts, &aside.fact);
        }
        facts
    }

    fn sections(&self, area: Area) -> Vec<(Option<&Heading>, Vec<&Noted>)> {
        let mut sections: Vec<(Option<&Heading>, Vec<&Noted>)> = self
            .book
            .chapter(area)
            .into_iter()
            .flat_map(|chapter| &chapter.sections)
            .map(|section| (section.heading.as_ref(), section.facts.iter().collect()))
            .collect();
        let beside = sections
            .iter_mut()
            .any(|(_, facts)| self.beside_what_led_to_it(facts));
        let Some(aside) = self.aside.as_ref().filter(|_| !beside) else {
            return sections;
        };
        let heading = match &aside.seat {
            Seat::Under(heading) => heading.as_ref(),
            Seat::After(_) => None,
        };
        let id = heading.map(|heading| &heading.id);
        match sections
            .iter_mut()
            .find(|(known, _)| known.map(|known| &known.id) == id)
        {
            Some((_, facts)) => put_in(facts, &aside.fact),
            None => {
                let at = if heading.is_some() {
                    sections.iter().filter(|(known, _)| known.is_some()).count()
                } else {
                    sections.len()
                };
                sections.insert(at, (heading, vec![&aside.fact]));
            }
        }
        sections
    }

    fn rows<'a>(
        &self,
        theme: &Theme,
        facts: impl IntoIterator<Item = &'a Noted>,
        names_subject: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div().flex().flex_col().children(
            facts
                .into_iter()
                .map(|fact| self.fact_row(theme, fact, names_subject, cx)),
        )
    }
}

impl Render for MemoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.open.settle(window, cx);
        self.headings.settle(window, cx);
        if let Some(aside) = &self.aside
            && self.open.find(&aside.fact.id, cx).is_none()
        {
            self.aside = None;
        }
        let theme = Theme::of(window);
        let said = &words().memory;
        if self.remembers_nothing() {
            return nothing_yet(&theme).into_any_element();
        }
        let note = |color, words: &str| {
            div()
                .py_2()
                .text_xs()
                .text_color(color)
                .child(prose(words))
                .into_any_element()
        };
        let nothing = self.listed().next().is_none();
        match &self.failed {
            Some(failed) if nothing => note(theme.danger, failed),
            _ if !self.loaded => note(theme.muted, said.loading),
            _ if nothing => note(theme.muted, said.no_match),
            _ => self.body(&theme, cx).into_any_element(),
        }
    }
}

struct Loaded {
    mark: Option<Mark>,
    book: Book,
    found: Option<Vec<Noted>>,
    ended: Option<Noted>,
}

impl Loaded {
    fn read(memory: &Memory, query: &str, kept: Option<String>) -> Result<Self, String> {
        let mark = memory.mark().ok();
        let map = memory.whole_map()?;
        let book = Book::of(&map);
        let found = if query.is_empty() {
            None
        } else {
            let found = memory.search_facts_by_words(query, SEARCH)?;
            Some(found.facts.iter().map(Noted::from).collect())
        };
        let ended = match kept {
            Some(id) if !map.facts.iter().any(|fact| fact.id == id) => memory
                .fact_detail(&id)?
                .map(|detail| Noted::from(&detail.fact)),
            _ => None,
        };
        Ok(Self {
            mark,
            book,
            found,
            ended,
        })
    }
}

fn nothing_yet(theme: &Theme) -> impl IntoElement {
    let said = &words().memory;
    empty_state(theme, NOTEBOOK_ICON, said.empty, said.empty_hint)
        .debug_selector(|| String::from("memory-empty"))
}

#[cfg(test)]
#[path = "memory.test.rs"]
pub(in crate::window) mod tests;
