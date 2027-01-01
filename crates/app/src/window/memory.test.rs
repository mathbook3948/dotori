use crate::worded::memory::listed;
use crate::worded::memory::shown;

use dotori_memory::EntityName;
use dotori_memory::FactSource;
use dotori_memory::NewFact;
use dotori_memory::Tidying;
use gpui::Focusable;
use gpui::Modifiers;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::px;
use rusqlite::Connection;
use rusqlite::params;

use super::*;
use crate::window::tests::click;

pub(in crate::window) fn recorded(name: &str) -> Home {
    let home = Home {
        root: dotori_testing::place(&format!("memory-view-{name}")),
    };
    std::fs::create_dir_all(home.record()).expect("a record folder");
    let record = Connection::open(home.record().join("2023.sqlite3")).expect("opened");
    record
        .execute_batch(
            "CREATE TABLE records (id TEXT PRIMARY KEY, device TEXT NOT NULL, \
             at_ms INTEGER NOT NULL, kind TEXT NOT NULL, channel TEXT, place TEXT, \
             sender_id TEXT, sender_name TEXT, role TEXT, text TEXT, line TEXT NOT NULL) \
             WITHOUT ROWID; \
             CREATE TABLE arrived (seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE)",
        )
        .expect("made");
    record
        .execute(
            "INSERT INTO records (id, device, at_ms, kind, channel, place, sender_name, role, text, line) \
             VALUES ('r0001', 'pc', 1700000000123, 'heard', 'telegram', 'C1', '민수', 'other', \
             '나 부산으로 이사했어', '{}')",
            params![],
        )
        .expect("inserted");
    record
        .execute("INSERT INTO arrived (id) VALUES ('r0001')", params![])
        .expect("arrived");
    std::fs::create_dir_all(home.dictionaries().join("lindera-ko-dic")).expect("a dictionary");
    std::fs::write(
        home.dictionaries().join("lindera-ko-dic/metadata.json"),
        "{}",
    )
    .expect("a dictionary mark");
    home
}

pub(in crate::window) fn seeded(name: &str) -> (Home, String) {
    let home = recorded(name);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let id = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        writer
            .add_fact(NewFact {
                text: String::from("민수는 부산에 살아요"),
                valid_from_ms: 1_000,
                source: FactSource::Told,
                about: vec![EntityName {
                    kind: String::from("person"),
                    name: String::from("민수"),
                }],
                mentions: Vec::new(),
                evidence: vec![String::from("r0001")],
                style: 0,
            })
            .await
            .expect("added")
    });
    drop(runtime);
    (home, id)
}

#[gpui::test]
fn a_fact_asked_for_clears_the_search_and_opens(cx: &mut TestAppContext) {
    let (home, id) = seeded("fact-sought");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    view.update(cx, |view, cx| {
        view.query
            .update(cx, |query, cx| query.set_text("nothing like it", cx));
        view.reload(cx);
    });
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.listed().next().is_none()),
        "the search hides it"
    );

    view.update(cx, |view, cx| view.reveal(id.clone(), cx));
    view.update(cx, |view, cx| view.reveal(id.clone(), cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert!(view.query.read(cx).text().is_empty(), "the search is gone");
        let open = view.open.get().expect("the fact is open");
        assert_eq!(open.id, id);
        assert!(open.detail.is_some(), "with its records");
        assert!(view.open.opens(&id), "asked twice, it stays open");
    });

    view.update(cx, |view, cx| {
        view.query
            .update(cx, |query, cx| query.set_text("부산", cx));
        view.reload(cx);
        view.reveal(id.clone(), cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.query.read(cx).text(),
            "부산",
            "a search that lists it stays"
        );
        assert!(view.open.opens(&id));
    });
}

#[gpui::test]
fn the_screen_lists_the_newest_fact_with_its_record(cx: &mut TestAppContext) {
    let (home, id) = seeded("facts");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();

    let heard = std::rc::Rc::new(std::cell::Cell::new(false));
    let heard_at = std::rc::Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &ForgetFact, _| heard_at.set(true))
            .detach();
    });
    view.read_with(cx, |view, _| {
        assert!(!view.loading);
        assert_eq!(view.listed().count(), 1);
        assert!(view.open.get().is_none());
    });

    let forget = format!("memory-forget-{id}").leak();
    click(cx, forget);
    assert!(!heard.get(), "the press only asks");
    assert!(view.read_with(cx, |view, _| view.ask.is_some()));
    view.update(cx, |view, _| view.ask = None);
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(
            view.open.get().is_none(),
            "the trash does not open the fact"
        );
    });

    let head = format!("memory-fact-{id}").leak();
    click(cx, head);
    view.read_with(cx, |view, _| {
        let open = view.open.get().expect("the open fact");
        assert_eq!(open.id, id);
        let detail = open.detail.as_ref().expect("its records");
        assert_eq!(detail.fact.id, id);
        assert_eq!(detail.records.len(), 1);
        assert_eq!(
            detail.records[0].text.as_deref(),
            Some("나 부산으로 이사했어")
        );
    });
}

#[gpui::test]
fn an_empty_memory_says_so_without_a_search_and_keeps_saying_it(cx: &mut TestAppContext) {
    let home = recorded("empty");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.failed.is_none(), "{:?}", view.failed);
        assert!(view.remembers_nothing());
    });
    assert!(cx.debug_bounds("memory-empty").is_some());

    view.update(cx, |view, cx| view.reload(cx));
    view.read_with(cx, |view, _| {
        assert!(view.loading);
        assert!(
            view.remembers_nothing(),
            "reading the graph again does not swap the empty state for a loading line"
        );
    });
    cx.run_until_parked();
}

#[gpui::test]
fn opening_and_closing_a_fact_moves_and_then_closes(cx: &mut TestAppContext) {
    let (home, id) = seeded("motion");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    let head = format!("memory-fact-{id}").leak();
    let _ = crate::window::motion::seen::take();

    click(cx, head);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let opened = crate::window::motion::seen::take();
    assert!(opened.contains(&"expand"), "{opened:?}");
    view.read_with(cx, |view, _| {
        let open = view.open.get().expect("the open fact");
        assert_eq!(open.id, id);
        assert!(view.open.opens(&id));
    });
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration * 2);

    click(cx, head);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let closed = crate::window::motion::seen::take();
    assert!(closed.contains(&"expand"), "{closed:?}");
    view.read_with(cx, |view, cx| {
        let open = view
            .open
            .find(&id, cx)
            .expect("the fact stays while it folds");
        assert!(!open.opens());
        assert!(open.item.detail.is_some(), "its records fold away with it");
    });

    click(cx, head);
    view.read_with(cx, |view, cx| {
        let open = view.open.find(&id, cx).expect("the fact turned back");
        assert!(open.opens(), "a click while it closes opens it again");
        assert!(open.shown() > 0., "from where it was");
    });
    click(cx, head);

    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |view, cx| assert!(view.open.find(&id, cx).is_none()));
}

#[gpui::test]
fn opening_another_fact_folds_the_first_one_away(cx: &mut TestAppContext) {
    let (home, id) = seeded("switch");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let another = runtime.block_on(async {
        Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        })
        .add_fact(NewFact {
            text: String::from("지어낸 다른 사실"),
            valid_from_ms: 500,
            source: FactSource::Extracted,
            about: Vec::new(),
            mentions: Vec::new(),
            evidence: vec![String::from("r0001")],
            style: 0,
        })
        .await
        .expect("added")
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    let head = format!("memory-fact-{id}").leak();
    click(cx, head);
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration * 2);

    view.update(cx, |view, cx| view.choose(another.clone(), cx));
    view.read_with(cx, |view, cx| {
        let leaving = view.open.find(&id, cx).expect("the first fact folds away");
        assert!(!leaving.opens());
        assert_eq!(
            view.open.get().map(|open| open.id.as_str()),
            Some(another.as_str())
        );
    });

    view.update(cx, |view, cx| view.choose(id.clone(), cx));
    view.read_with(cx, |view, cx| {
        let open = view.open.get().expect("the first fact again");
        assert_eq!(open.id, id);
        assert!(view.open.opens(&id));
        assert!(open.detail.is_some(), "it keeps the records it had");
        assert!(
            view.open.find(&another, cx).is_none(),
            "the other had not opened yet"
        );
    });
    cx.run_until_parked();
}

fn refreshed(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(REFRESH + std::time::Duration::from_millis(16));
    cx.run_until_parked();
}

fn sort_into(
    home: &Home,
    id: &str,
    area: Area,
    view: &Entity<MemoryView>,
    cx: &mut VisualTestContext,
) {
    let elsewhere = Home {
        root: home.root.join("elsewhere"),
    };
    view.update(cx, |view, cx| view.memory = shared(&elsewhere, cx));
    cx.update(|_, cx| cx.default_global::<Shared>().0.clear());
    let writer = Memory::new(MemoryConfig {
        record: home.record(),
        graph: home.graph(),
        dictionaries: home.dictionaries(),
        embedding: None,
        follows: false,
        read_only: false,
    });
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(writer.sort_facts(vec![(id.to_owned(), area)]))
        .expect("sorted");
    drop(writer);
    view.update(cx, |view, cx| view.memory = shared(home, cx));
}

#[gpui::test]
fn a_fact_sorted_while_it_is_read_stays_open_where_it_was(cx: &mut TestAppContext) {
    let (home, _) = sorted("sorted-open");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    view.update(cx, |view, cx| view.turn(Shown::Of(Area::Other), cx));
    cx.run_until_parked();
    let (before, id) = view.read_with(cx, |view, _| {
        let mut listed = view.listed().map(|fact| fact.id.clone());
        (
            listed.next().expect("the first"),
            listed.next().expect("the second"),
        )
    });
    view.update(cx, |view, cx| view.choose(id.clone(), cx));
    cx.run_until_parked();

    sort_into(&home, &id, Area::People, &view, cx);
    refreshed(cx);

    view.read_with(cx, |view, _| {
        assert_eq!(view.shown, Shown::Of(Area::Other));
        assert_eq!(view.book.area_of(&id), Some(Area::People));
        assert_eq!(view.opened(), Some(id.as_str()));
        let sections = view.sections(Area::Other);
        assert_eq!(sections.len(), 1);
        let drawn: Vec<&str> = sections[0].1.iter().map(|fact| fact.id.as_str()).collect();
        assert_eq!(drawn[..2], [before.as_str(), id.as_str()]);
    });
}

#[gpui::test]
fn the_screen_reads_again_only_what_changed_while_it_is_shown(cx: &mut TestAppContext) {
    let (home, id) = seeded("refresh");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, false, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    let before = view.read_with(cx, |view, _| view.load_seq);

    refreshed(cx);
    refreshed(cx);
    let same = view.read_with(cx, |view, _| view.load_seq);
    assert_eq!(same, before, "nothing changed, so nothing is read");

    sort_into(&home, &id, Area::People, &view, cx);
    refreshed(cx);
    let after = view.read_with(cx, |view, _| view.load_seq);
    assert_eq!(after, before + 1, "the screen reads the graph again");

    view.update(cx, |view, cx| view.set_shown(false, cx));
    sort_into(&home, &id, Area::Life, &view, cx);
    let hidden = view.read_with(cx, |view, _| view.load_seq);
    refreshed(cx);
    let still = view.read_with(cx, |view, _| view.load_seq);
    assert_eq!(still, hidden, "a hidden screen does not read");
}

#[gpui::test]
fn the_drawer_and_the_screen_read_the_memory_side_by_side(cx: &mut TestAppContext) {
    let (home, _) = seeded("side-by-side");
    let keeper = cx.update(|cx| crate::window::side::keeper(&home, cx));
    assert_eq!(keeper.read().remembered.len(), 1);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, false, ScrollHandle::new(), cx));
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert!(view.failed.is_none());
        assert_eq!(view.listed().count(), 1);
    });
    assert_eq!(keeper.read().remembered.len(), 1);
}

struct MemoryPage {
    memory: Entity<MemoryView>,
}

impl Render for MemoryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let search = self
            .memory
            .update(cx, |memory, cx| memory.search_box(&theme, window, cx));
        let head = crate::window::pages::page_head("", None, None::<Div>);
        div()
            .size_full()
            .child(match search {
                Some(search) => crate::window::pages::searched(head, search),
                None => head,
            })
            .child(self.memory.clone())
    }
}

#[gpui::test]
fn the_search_in_the_page_head_narrows_the_list_and_says_when_nothing_matches(
    cx: &mut TestAppContext,
) {
    let (home, id) = seeded("search");
    let (view, cx) = cx.add_window_view(|_, cx| MemoryPage {
        memory: cx.new(|cx| MemoryView::new(&home, false, ScrollHandle::new(), cx)),
    });
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    let memory = view.read_with(cx, |view, _| view.memory.clone());

    cx.update(|_, cx| cx.bind_keys(crate::window::input::bindings(cx)));
    cx.update(|window, cx| {
        window.activate_window();
        let query = memory.read(cx).query.clone();
        window.focus(&query.focus_handle(cx), cx);
    });
    cx.simulate_input("부산");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    memory.read_with(cx, |memory, _| {
        let found = memory.found.as_ref().expect("a search");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, id);
    });

    memory.update(cx, |memory, cx| {
        memory
            .query
            .update(cx, |query, cx| query.set_text("없는말", cx));
        memory.search(cx);
    });
    cx.run_until_parked();
    memory.read_with(cx, |memory, _| {
        assert_eq!(memory.found, Some(Vec::new()));
        assert!(memory.open.get().is_none());
    });
}

#[gpui::test]
fn a_merged_fact_shows_under_the_one_kept_and_splits_off_at_a_click(cx: &mut TestAppContext) {
    let (home, kept) = seeded("absorbed");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let (absorbed, also) = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        let mut taken = Vec::new();
        for text in ["민수는 부산 산다", "민수 집은 부산"] {
            taken.push(
                writer
                    .add_fact(NewFact {
                        text: String::from(text),
                        valid_from_ms: 1_000,
                        source: FactSource::Extracted,
                        about: Vec::new(),
                        mentions: Vec::new(),
                        evidence: vec![String::from("r0001")],
                        style: 0,
                    })
                    .await
                    .expect("added"),
            );
        }
        writer
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    merges: vec![(kept.clone(), taken.clone())],
                    ..Tidying::default()
                },
            )
            .await
            .expect("absorbed");
        (taken[0].clone(), taken[1].clone())
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(1200.)));
    cx.run_until_parked();
    let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
    let heard_at = std::rc::Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &SplitFact, _| {
            *heard_at.borrow_mut() = Some(event.id.clone());
        })
        .detach();
    });
    view.read_with(cx, |view, _| {
        let listed: Vec<&str> = view.listed().map(|fact| fact.id.as_str()).collect();
        assert_eq!(listed, [kept.as_str()], "the merged fact is not listed");
    });

    click(cx, format!("memory-fact-{kept}").leak());
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    for taken in [&absorbed, &also] {
        let row = cx
            .debug_bounds(format!("memory-absorbed-{taken}").leak())
            .expect("each merged fact is drawn");
        cx.simulate_click(
            gpui::point(row.right() - px(26.), row.top() + px(22.)),
            Modifiers::none(),
        );
        cx.run_until_parked();
        assert_eq!(
            heard.borrow().as_deref(),
            Some(taken.as_str()),
            "each row's icon splits its own fact"
        );
    }
    view.read_with(cx, |view, _| {
        let open = view.open.get().expect("still open");
        assert!(open.detail.as_ref().expect("loaded").absorbed.is_empty());
    });
}

#[gpui::test]
fn a_fact_tidying_ended_shows_on_the_newer_one_and_comes_back_at_a_click(cx: &mut TestAppContext) {
    let (home, newer) = seeded("changed");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let older = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        let older = writer
            .add_fact(NewFact {
                text: String::from("민수는 서울에 살아요"),
                valid_from_ms: 500,
                source: FactSource::Extracted,
                about: Vec::new(),
                mentions: Vec::new(),
                evidence: vec![String::from("r0001")],
                style: 0,
            })
            .await
            .expect("added");
        writer
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    changes: vec![(newer.clone(), older.clone())],
                    ..Tidying::default()
                },
            )
            .await
            .expect("ended");
        older
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(1200.)));
    cx.run_until_parked();
    let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
    let heard_at = std::rc::Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &SplitFact, _| {
            *heard_at.borrow_mut() = Some(event.id.clone());
        })
        .detach();
    });

    click(cx, format!("memory-fact-{newer}").leak());
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(format!("memory-related-{older}").leak())
            .is_some()
    );
    click(cx, "memory-undo-change");
    assert_eq!(heard.borrow().as_deref(), Some(older.as_str()));
    view.read_with(cx, |view, _| {
        let open = view
            .open
            .get()
            .expect("still open, not moved to the older fact");
        assert_eq!(open.id, newer);
        assert_eq!(open.detail.as_ref().expect("loaded").previous, []);
    });
}

#[gpui::test]
fn an_earlier_fact_is_not_listed_and_opens_under_the_one_that_replaced_it(cx: &mut TestAppContext) {
    let (home, _) = seeded("earlier");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let (older, latest) = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        let mut made = Vec::new();
        for at in 0..3 {
            let fact = writer
                .add_fact(NewFact {
                    text: format!("지어낸 사실 {at}"),
                    valid_from_ms: 500,
                    source: FactSource::Extracted,
                    about: Vec::new(),
                    mentions: Vec::new(),
                    evidence: vec![String::from("r0001")],
                    style: 0,
                })
                .await
                .expect("added");
            made.push(fact);
        }
        let (older, latest) = (made[0].clone(), made[made.len() - 1].clone());
        writer
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    changes: vec![(latest.clone(), older.clone())],
                    ..Tidying::default()
                },
            )
            .await
            .expect("ended");
        (older, latest)
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(1200.)));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(!view.lists(&older));
    });

    click(cx, format!("memory-fact-{latest}").leak());
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    click(cx, format!("memory-related-{older}").leak());
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        let open = view.open.get().expect("the earlier fact is open");
        assert_eq!(open.id, older);
        assert!(open.detail.is_some());
        assert!(view.lists(&older));
    });
    cx.executor().advance_clock(REFRESH);
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(
            view.open.get().map(|open| open.id.clone()),
            Some(older.clone()),
            "a refresh keeps the fact being read"
        );
        let drawn: Vec<&str> = view.newest().iter().map(|fact| fact.id.as_str()).collect();
        assert_eq!(drawn[..2], [latest.as_str(), older.as_str()]);
    });
}

#[gpui::test]
fn a_fact_whose_last_day_passed_shows_it_and_is_kept_at_a_click(cx: &mut TestAppContext) {
    let (home, plan) = seeded("passed");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let writer = std::sync::Arc::new(Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        }));
        writer
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    passes: vec![(plan.clone(), 5_000)],
                    ..Tidying::default()
                },
            )
            .await
            .expect("tidied");
        writer.end_passed_facts(5_000).await.expect("swept");
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(1200.)));
    cx.run_until_parked();
    let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
    let heard_at = std::rc::Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &SplitFact, _| {
            *heard_at.borrow_mut() = Some(event.id.clone());
        })
        .detach();
    });

    view.read_with(cx, |view, _| {
        assert!(view.remembers_nothing(), "a passed plan is not listed");
    });
    view.update(cx, |view, cx| {
        view.query
            .update(cx, |query, cx| query.set_text("부산", cx));
        view.search(cx);
    });
    cx.run_until_parked();

    click(cx, format!("memory-fact-{plan}").leak());
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(format!("memory-passed-{plan}").leak())
            .is_some()
    );
    click(cx, "memory-keep-passed");
    assert_eq!(heard.borrow().as_deref(), Some(plan.as_str()));
    view.read_with(cx, |view, _| {
        let detail = view.open.get().expect("still open").detail.clone();
        let detail = detail.expect("loaded");
        assert!(!detail.passed);
        assert_eq!(detail.fact.valid_to_ms, None);
    });
}

fn with_a_passed_plan(name: &str) -> (Home, String, String) {
    let (home, holding) = seeded(name);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let plan = runtime.block_on(async {
        let writer = std::sync::Arc::new(Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        }));
        let plan = writer
            .add_fact(NewFact {
                text: String::from("지어낸 전시를 보러 간다"),
                valid_from_ms: 1_000,
                source: FactSource::Extracted,
                about: Vec::new(),
                mentions: Vec::new(),
                evidence: vec![String::from("r0001")],
                style: 0,
            })
            .await
            .expect("added");
        writer
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    passes: vec![(plan.clone(), 5_000)],
                    ..Tidying::default()
                },
            )
            .await
            .expect("tidied");
        writer.end_passed_facts(5_000).await.expect("swept");
        plan
    });
    drop(runtime);
    (home, holding, plan)
}

#[gpui::test]
fn the_drawer_lists_only_the_facts_the_page_lists(cx: &mut TestAppContext) {
    let (home, holding, _) = with_a_passed_plan("drawer-passed");
    let keeper = cx.update(|cx| crate::window::side::keeper(&home, cx));
    let listed: Vec<String> = keeper
        .read()
        .remembered
        .into_iter()
        .map(|fact| fact.id)
        .collect();
    assert_eq!(listed, [holding]);
}

#[gpui::test]
fn a_passed_fact_asked_for_opens_under_the_day_it_was_learned(cx: &mut TestAppContext) {
    let (home, holding, plan) = with_a_passed_plan("passed-sought");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();

    view.update(cx, |view, cx| view.reveal(plan.clone(), cx));
    cx.run_until_parked();

    let day = cx.debug_bounds("memory-day").expect("the day");
    let passed = cx
        .debug_bounds(format!("memory-fact-{plan}").leak())
        .expect("the passed fact");
    let holding = cx
        .debug_bounds(format!("memory-fact-{holding}").leak())
        .expect("the fact that holds");
    assert!(day.bottom() <= passed.top(), "under the day");
    assert!(passed.bottom() <= holding.top(), "newest first");
}

#[gpui::test]
fn a_name_taken_in_shows_under_the_heading_and_splits_off_at_a_click(cx: &mut TestAppContext) {
    let (home, _) = seeded("alias");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let (kept, alias) = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        writer
            .add_fact(NewFact {
                text: String::from("민수 씨는 개를 키워요"),
                valid_from_ms: 1_000,
                source: FactSource::Told,
                about: vec![EntityName {
                    kind: String::from("person"),
                    name: String::from("민수 씨"),
                }],
                mentions: Vec::new(),
                evidence: vec![String::from("r0001")],
                style: 0,
            })
            .await
            .expect("added");
        let map = writer.whole_map().expect("mapped");
        let id = |name: &str| {
            map.entities
                .iter()
                .find(|entity| entity.name == name)
                .map(|entity| entity.id.clone())
                .expect(name)
        };
        let (kept, other) = (id("민수"), id("민수 씨"));
        writer
            .tidy_entities(
                1,
                Vec::new(),
                dotori_memory::EntityTidying {
                    joins: vec![(kept.clone(), vec![other])],
                    groups: Vec::new(),
                },
            )
            .await
            .expect("joined");
        let map = writer.whole_map().expect("mapped");
        let alias = map
            .entities
            .iter()
            .find(|entity| entity.id == kept)
            .map(|entity| entity.aliases[0].0.clone())
            .expect("the alias");
        (kept, alias)
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(1100.), px(760.)));
    cx.run_until_parked();
    let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
    let heard_at = std::rc::Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &SplitAlias, _| {
            *heard_at.borrow_mut() = Some(event.id.clone());
        })
        .detach();
    });
    view.update(cx, |view, cx| view.turn(Shown::Of(Area::Other), cx));
    cx.run_until_parked();
    click(cx, format!("memory-heading-{kept}").leak());
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(format!("memory-alias-{alias}").leak())
            .is_some()
    );

    click(cx, "memory-split-alias");
    assert_eq!(heard.borrow().as_deref(), Some(alias.as_str()));
    view.read_with(cx, |view, _| {
        let heading = view.book.chapters[0].sections[0]
            .heading
            .as_ref()
            .expect("still there");
        assert!(heading.names.is_empty(), "the split name leaves at once");
    });
}

#[gpui::test]
fn a_headings_groups_show_and_one_leaves_at_a_click(cx: &mut TestAppContext) {
    let (home, _) = seeded("groups");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let kept = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        let map = writer.whole_map().expect("mapped");
        let kept = map
            .entities
            .iter()
            .find(|entity| entity.name == "민수")
            .map(|entity| entity.id.clone())
            .expect("민수");
        writer
            .tidy_entities(
                1,
                Vec::new(),
                dotori_memory::EntityTidying {
                    joins: Vec::new(),
                    groups: vec![(kept.clone(), String::from("동창"))],
                },
            )
            .await
            .expect("grouped");
        kept
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(1100.), px(760.)));
    cx.run_until_parked();
    let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
    let heard_at = std::rc::Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &LeaveGroup, _| {
            *heard_at.borrow_mut() = Some((event.entity.clone(), event.group.clone()));
        })
        .detach();
    });
    view.update(cx, |view, cx| view.turn(Shown::Of(Area::Other), cx));
    cx.run_until_parked();
    click(cx, format!("memory-heading-{kept}").leak());
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("memory-group-동창").is_some());

    click(cx, "memory-leave-group");
    assert_eq!(
        heard.borrow().clone(),
        Some((kept.clone(), String::from("동창")))
    );
    view.read_with(cx, |view, _| {
        let heading = view.book.chapters[0].sections[0]
            .heading
            .as_ref()
            .expect("still there");
        assert!(heading.groups.is_empty(), "the group leaves at once");
    });
}

#[gpui::test]
fn a_group_heading_shows_its_other_names_and_members_and_lets_either_go_at_a_click(
    cx: &mut TestAppContext,
) {
    let (home, _) = seeded("group-names");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let (member, other, name, group) = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        writer
            .add_fact(NewFact {
                text: String::from("서연은 판교에 다녀요"),
                valid_from_ms: 2_000,
                source: FactSource::Told,
                about: vec![EntityName {
                    kind: String::from("person"),
                    name: String::from("서연"),
                }],
                mentions: Vec::new(),
                evidence: vec![String::from("r0001")],
                style: 0,
            })
            .await
            .expect("added");
        let map = writer.whole_map().expect("mapped");
        let id = |name: &str| {
            map.entities
                .iter()
                .find(|entity| entity.name == name)
                .map(|entity| entity.id.clone())
                .expect(name)
        };
        let (member, other) = (id("민수"), id("서연"));
        for (entity, group) in [
            (&member, "동창"),
            (&member, "고등학교 동창"),
            (&other, "동창"),
        ] {
            writer
                .tidy_entities(
                    1,
                    Vec::new(),
                    dotori_memory::EntityTidying {
                        joins: Vec::new(),
                        groups: vec![(entity.clone(), String::from(group))],
                    },
                )
                .await
                .expect("grouped");
        }
        let map = writer.whole_map().expect("mapped");
        let id = |name: &str| {
            map.groups
                .iter()
                .find(|group| group.name == name)
                .map(|group| group.id.clone())
                .expect(name)
        };
        let (kept, taken) = (id("동창"), id("고등학교 동창"));
        writer
            .join_groups(1, Vec::new(), vec![(kept, vec![taken])])
            .await
            .expect("joined");
        let map = writer.whole_map().expect("mapped");
        (
            member,
            other,
            map.groups[0].names[0].0.clone(),
            map.groups[0].id.clone(),
        )
    });
    drop(runtime);
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(1100.), px(760.)));
    cx.run_until_parked();
    let heard = std::rc::Rc::new(std::cell::RefCell::new(None));
    let heard_at = std::rc::Rc::clone(&heard);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &SplitGroupName, _| {
            *heard_at.borrow_mut() = Some(event.id.clone());
        })
        .detach();
    });
    view.update(cx, |view, cx| view.turn(Shown::Of(Area::Other), cx));
    cx.run_until_parked();
    click(cx, format!("memory-heading-{group}").leak());
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(
        cx.debug_bounds(format!("memory-group-name-{name}").leak())
            .is_some()
    );

    click(cx, "memory-split-group-name");
    assert_eq!(heard.borrow().as_deref(), Some(name.as_str()));
    view.read_with(cx, |view, _| {
        let heading = view.book.chapters[0].sections[0]
            .heading
            .as_ref()
            .expect("still there");
        assert!(heading.names.is_empty(), "the split name leaves at once");
    });

    let left = std::rc::Rc::new(std::cell::RefCell::new(None));
    let left_at = std::rc::Rc::clone(&left);
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &LeaveGroup, _| {
            *left_at.borrow_mut() = Some((event.entity.clone(), event.group.clone()));
        })
        .detach();
    });
    let row = cx
        .debug_bounds(format!("memory-group-member-{other}").leak())
        .expect("the other member is drawn");
    cx.simulate_click(
        gpui::point(row.right() - px(14.), row.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(
        left.borrow().clone(),
        Some((other.clone(), String::from("동창"))),
        "each row's icon lets its own member go"
    );
    view.read_with(cx, |view, _| {
        let heading = view.book.chapters[0].sections[0]
            .heading
            .as_ref()
            .expect("still there");
        let left: Vec<&str> = heading.members.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(left, [member.as_str()], "the member leaves at once");
    });
}

#[test]
fn a_phone_reads_the_facts_and_one_fact_with_the_words_it_rests_on() {
    let (home, id) = seeded("phone");
    let memory = Memory::read_only(MemoryConfig {
        record: home.record(),
        graph: home.graph(),
        dictionaries: home.dictionaries(),
        embedding: None,
        follows: false,
        read_only: true,
    });

    let list = listed(&memory, "");
    assert_eq!(list.failed, None);
    assert_eq!(list.facts.len(), 1);
    assert_eq!(list.facts[0].id, id);
    assert_eq!(list.facts[0].text, "민수는 부산에 살아요");
    assert_eq!(list.facts[0].subject, "민수");
    let parts: Vec<(&str, Option<usize>)> = list
        .parts
        .iter()
        .map(|part| (part.id.as_str(), part.count))
        .collect();
    assert_eq!(parts, [("recent", None), ("other", Some(1))]);
    assert_eq!(list.parts[0].sections[0].kind, "day");
    assert_eq!(list.parts[1].sections[0].name, "");
    assert_eq!(list.empty.title, words().memory.empty);
    assert_eq!(list.overview, (words().memory.overview)(1, 1));

    let missed = listed(&memory, "제주");
    assert_eq!(missed.query, "제주");
    assert!(missed.facts.is_empty());
    assert!(
        missed.parts.is_empty(),
        "a search lists what it finds alone"
    );
    assert_eq!(missed.empty.title, words().memory.no_match);

    let page = shown(&memory, &id).expect("the fact");
    assert_eq!(page.text, "민수는 부산에 살아요");
    assert_eq!(page.heard.len(), 1);
    assert_eq!(page.heard[0].text, "나 부산으로 이사했어");
    assert_eq!(page.heard[0].channel.as_deref(), Some("telegram"));
    assert!(page.around.is_empty());
    assert_eq!(shown(&memory, "missing"), None);
}

#[test]
fn a_phone_sees_the_facts_tidying_merged_with_a_button_to_take_each_back() {
    let (home, kept) = seeded("phone-merged");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let taken = runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        let taken = writer
            .add_fact(NewFact {
                text: String::from("민수는 부산 산다"),
                valid_from_ms: 1_000,
                source: FactSource::Extracted,
                about: Vec::new(),
                mentions: Vec::new(),
                evidence: vec![String::from("r0001")],
                style: 0,
            })
            .await
            .expect("added");
        writer
            .tidy_facts(
                1,
                Vec::new(),
                Tidying {
                    merges: vec![(kept.clone(), vec![taken.clone()])],
                    ..Tidying::default()
                },
            )
            .await
            .expect("absorbed");
        taken
    });
    drop(runtime);
    let memory = Memory::read_only(MemoryConfig {
        record: home.record(),
        graph: home.graph(),
        dictionaries: home.dictionaries(),
        embedding: None,
        follows: false,
        read_only: true,
    });

    let page = shown(&memory, &kept).expect("the fact");
    assert_eq!(page.around.len(), 1);
    assert_eq!(page.around[0].label, words().memory.absorbed);
    assert_eq!(page.around[0].text, "민수는 부산 산다");
    assert_eq!(
        page.around[0].undo,
        Some(dotori_link::window::Undo {
            fact: taken,
            label: words().memory.split.to_owned(),
        })
    );
}

fn sorted(name: &str) -> (Home, String) {
    let (home, first) = seeded(name);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let writer = Memory::new(MemoryConfig {
            record: home.record(),
            graph: home.graph(),
            dictionaries: home.dictionaries(),
            embedding: None,
            follows: false,
            read_only: false,
        });
        for at in 0..crate::memory_book::RECENT {
            writer
                .add_fact(NewFact {
                    text: format!("지어낸 사실 {at}"),
                    valid_from_ms: 500,
                    source: FactSource::Extracted,
                    about: Vec::new(),
                    mentions: Vec::new(),
                    evidence: vec![String::from("r0001")],
                    style: 0,
                })
                .await
                .expect("added");
        }
        writer
            .sort_facts(vec![(first.clone(), Area::People)])
            .await
            .expect("sorted");
    });
    drop(runtime);
    (home, first)
}

#[gpui::test]
fn a_part_shows_its_own_facts_and_leaves_a_search_and_what_was_open(cx: &mut TestAppContext) {
    let (home, id) = sorted("parts");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.shown, Shown::Recent);
        assert!(!view.lists(&id), "too old for the newest");
    });
    view.update(cx, |view, cx| {
        view.query
            .update(cx, |query, cx| query.set_text("지어낸", cx));
        view.search(cx);
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        let first = view.listed().next().expect("found").id.clone();
        view.choose(first, cx);
    });
    cx.run_until_parked();

    view.update(cx, |view, cx| view.turn(Shown::Of(Area::People), cx));
    cx.run_until_parked();

    view.read_with(cx, |view, cx| {
        let listed: Vec<&str> = view.listed().map(|fact| fact.id.as_str()).collect();
        assert_eq!(listed, [id.as_str()]);
        assert!(view.query.read(cx).text().is_empty());
        assert!(view.open.get().is_none());
    });
}

#[gpui::test]
fn a_fact_asked_for_that_the_newest_leave_out_opens_in_its_part(cx: &mut TestAppContext) {
    let (home, id) = sorted("part-sought");
    let (view, cx) =
        cx.add_window_view(|_, cx| MemoryView::new(&home, true, ScrollHandle::new(), cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();

    view.update(cx, |view, cx| view.reveal(id.clone(), cx));
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.shown, Shown::Of(Area::People));
        assert_eq!(view.opened(), Some(id.as_str()));
    });
}
