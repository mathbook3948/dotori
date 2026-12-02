use std::path::PathBuf;

use dotori_memory::EntityName;
use dotori_memory::FactSource;
use dotori_memory::NewFact;
use gpui::Focusable;
use gpui::TestAppContext;
use rusqlite::Connection;
use rusqlite::params;

use super::*;

fn seeded(name: &str) -> (Home, String, PathBuf) {
    let root =
        std::env::temp_dir().join(format!("dotori-memory-view-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("record")).expect("a record folder");
    let home = Home { root: root.clone() };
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
            })
            .await
            .expect("added")
    });
    drop(runtime);
    (home, id, root)
}

#[gpui::test]
fn the_screen_lists_the_newest_fact_with_its_record(cx: &mut TestAppContext) {
    let (home, id, root) = seeded("facts");
    let (view, cx) = cx.add_window_view(|_, cx| MemoryView::new(home, cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert!(!view.loading);
        assert_eq!(view.facts.len(), 1);
        assert_eq!(view.chosen.as_deref(), Some(id.as_str()));
        let detail = view.detail.as_ref().expect("the chosen fact");
        assert_eq!(detail.fact.id, id);
        assert_eq!(detail.records.len(), 1);
        assert_eq!(
            detail.records[0].text.as_deref(),
            Some("나 부산으로 이사했어")
        );
    });
    let row = format!("memory-fact-{id}").leak();
    assert!(cx.debug_bounds(row).is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_search_narrows_the_list_and_says_when_nothing_matches(cx: &mut TestAppContext) {
    let (home, id, root) = seeded("search");
    let (view, cx) = cx.add_window_view(|_, cx| MemoryView::new(home, cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();

    cx.update(|_, cx| cx.bind_keys(crate::window::input::bindings()));
    cx.update(|window, cx| {
        window.activate_window();
        let query = view.read(cx).query.clone();
        window.focus(&query.focus_handle(cx));
    });
    cx.simulate_input("부산");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.searching);
        assert_eq!(view.facts.len(), 1);
        assert_eq!(view.facts[0].id, id);
    });

    view.update(cx, |view, cx| {
        view.query
            .update(cx, |query, cx| query.set_text("없는말", cx));
        view.search(cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert!(view.searching);
        assert!(view.facts.is_empty());
        assert!(view.detail.is_none());
    });
    let _ = std::fs::remove_dir_all(&root);
}
