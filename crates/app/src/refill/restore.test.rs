use serde_json::json;

use super::*;
use crate::settings::Settings;
use crate::settings::kept_at;

fn folders() -> Home {
    let home = Home::closed(dotori_testing::folder("restore").join("home")).expect("a home");
    fs::write(home.graph(), "old").expect("written");
    fs::write(home.usage(), "old").expect("written");
    fs::create_dir_all(home.routine_files()).expect("made");
    fs::write(home.routine_files().join("one.js"), "old").expect("written");
    kept_at(
        &home.settings(),
        json!({ "assistant": { "name": "Birch" }, "browser": { "path": "/opt/browser" } }),
    );
    asked_to_restore::<String>(
        &home,
        || Ok(()),
        |to| {
            fs::write(to.join("graph.rhizodb"), "new").expect("written");
            fs::write(to.join("topics.sqlite3"), "new").expect("written");
            kept_at(
                &to.join("settings.sqlite3"),
                json!({ "assistant": { "name": "Acorn" } }),
            );
            Ok(())
        },
    )
    .expect("waits");
    home
}

fn generation(home: &Home) -> Generation {
    PcStore::new(home)
        .restoring()
        .expect("read")
        .expect("one waits")
}

fn is_restored(home: &Home) {
    let read = |path| fs::read_to_string(path).expect("read");
    assert_eq!(read(home.graph()), "new");
    assert_eq!(read(home.topics()), "new");
    assert!(!home.usage().exists() && !home.routine_files().exists());
    let settings = Settings::load(&home.settings()).expect("read");
    assert_eq!(
        settings.assistant.and_then(|assistant| assistant.name),
        Some(String::from("Acorn"))
    );
    assert!(settings.browser.is_some());
    let aside = aside(
        home,
        &PcStore::new(home).held_generation().expect("a generation"),
    );
    assert_eq!(read(aside.join("graph.rhizodb")), "old");
    assert_eq!(read(aside.join("usage.sqlite3")), "old");
    assert!(!home.restoring().exists());
}

fn is_as_before(home: &Home) {
    let read = |path| fs::read_to_string(path).expect("read");
    assert_eq!(read(home.graph()), "old");
    assert_eq!(read(home.usage()), "old");
    assert_eq!(read(home.routine_files().join("one.js")), "old");
    assert!(!home.topics().exists());
    let store = PcStore::new(home);
    assert!(store.restore_failed());
    assert_eq!(store.restoring(), Ok(None));
    assert_eq!(store.held_generation(), Ok(Generation::default()));
    assert!(!home.restoring().exists());
}

#[test]
fn a_restore_cut_off_at_any_step_goes_on_where_it_was() {
    let steps: [fn(&Home, &Path, &Path); 5] = [
        |_, _, _| {},
        |home, aside, _| {
            fs::create_dir_all(aside).expect("made");
            fs::rename(home.graph(), aside.join("graph.rhizodb")).expect("moved");
            fs::rename(home.settings(), aside.join("settings.sqlite3")).expect("moved");
        },
        |home, aside, goes_in| {
            set_aside(home, aside).expect("aside");
            fs::rename(home.restoring().join(WAITS), goes_in).expect("moved");
        },
        |home, aside, goes_in| {
            set_aside(home, aside).expect("aside");
            fs::rename(home.restoring().join(WAITS), goes_in).expect("moved");
            fs::rename(goes_in.join("topics.sqlite3"), home.topics()).expect("moved");
        },
        |home, aside, goes_in| {
            set_aside(home, aside).expect("aside");
            fs::rename(home.restoring().join(WAITS), goes_in).expect("moved");
            for new in listed(goes_in).expect("listed") {
                let name = name_of(&new).expect("a name");
                fs::rename(&new, home.data().join(name)).expect("moved");
            }
        },
    ];
    for (step, cut_off) in steps.iter().enumerate() {
        let home = folders();
        let aside = aside(&home, &generation(&home));
        if step > 0 {
            take_own_of(
                &home.restoring().join(WAITS).join("settings.sqlite3"),
                &home.settings(),
            )
            .expect("joined");
        }
        cut_off(&home, &aside, &home.restoring().join(GOES_IN));
        assert_eq!(
            settle(&home, &PcStore::new(&home)),
            Ok(true),
            "after step {step}"
        );
        is_restored(&home);
    }
}

#[test]
fn a_restore_that_cannot_go_in_leaves_everything_as_it_was() {
    let home = folders();
    let open = Exclusive::try_take(&home.windows_lock()).expect("a window");
    assert_eq!(settle(&home, &PcStore::new(&home)), Ok(true));
    drop(open);
    assert_eq!(settle(&home, &PcStore::new(&home)), Ok(false));
    is_as_before(&home);

    let home = folders();
    fs::create_dir_all(home.restoring().join(GOES_IN).join("in the way")).expect("made");
    assert_eq!(settle(&home, &PcStore::new(&home)), Ok(true));
    is_as_before(&home);
}

#[test]
fn a_backup_goes_in_over_every_generation_this_pc_knows_of() {
    let home = folders();
    let store = PcStore::new(&home);
    store.not_restored().expect("kept");
    store
        .keep_behind(&crate::pc_store::Behind {
            generation: Generation {
                count: 4,
                ..Generation::default()
            },
            window: false,
        })
        .expect("kept");
    store.keep_restoring("one", 10).expect("kept");
    assert_eq!(generation(&home).count, 5);
}

#[test]
fn what_a_window_left_half_unpacked_goes_at_the_next_start() {
    let home = folders();
    PcStore::new(&home).not_restored().expect("kept");
    assert!(home.restoring().exists());
    assert_eq!(settle(&home, &PcStore::new(&home)), Ok(false));
    assert!(!home.restoring().exists());
}
