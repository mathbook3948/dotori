use serde_json::json;

use super::*;
use crate::first_run::FirstRun;
use crate::settings::Settings;
use crate::settings::kept_at;

const SHARED: [&str; 8] = [
    "graph.rhizodb",
    "graph.rhizodb-wal-1",
    "graph.rhizodb.redo",
    "topics.sqlite3",
    "usage.sqlite3",
    "routines.sqlite3",
    "skills.sqlite3",
    "connectors.sqlite3",
];
const FOLDERS: [&str; 4] = ["record", "routines", "skills", "connectors"];

fn restored() -> Generation {
    Generation {
        count: 1,
        at_ms: 1_700_000_000_000,
        id: String::from("../one"),
    }
}

fn pc_behind() -> Home {
    let home = Home::closed(dotori_testing::folder("refill").join("home")).expect("a home");
    for name in SHARED {
        fs::write(home.data().join(name), name).expect("written");
    }
    for name in FOLDERS {
        fs::create_dir(home.data().join(name)).expect("a folder");
        fs::write(home.data().join(name).join("one"), name).expect("written");
    }
    fs::write(home.vault(), "vault").expect("written");
    fs::write(home.vault_key(), "key").expect("written");
    kept_at(
        &home.settings(),
        json!({
            "assistant": { "name": "Acorn" },
            "browser": { "path": "/opt/here/browser" },
            "mcp": [
                { "name": "notes", "url": "https://notes.example.com/mcp" },
                { "name": "local-tool", "command": "/opt/here/tool" }
            ],
        }),
    );
    let store = PcStore::new(&home);
    first_run::write(&store, FirstRun::Done).expect("kept");
    store
        .keep_behind(&Behind {
            generation: restored(),
            window: true,
        })
        .expect("kept");
    home
}

fn names(folder: &Path) -> BTreeSet<String> {
    listed(folder)
        .expect("listed")
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_str()?.to_owned()))
        .collect()
}

fn started_over(home: &Home) {
    let store = PcStore::new(home);
    let left: BTreeSet<String> = names(&home.data())
        .into_iter()
        .filter(|name| shared(home, OsStr::new(name)) && !name.starts_with("settings"))
        .collect();
    assert_eq!(left, BTreeSet::new());
    for kept in [home.vault(), home.vault_key()] {
        assert!(kept.exists(), "{}", kept.display());
    }
    let (settings, times) = Settings::load_timed(&home.settings()).expect("read");
    assert_eq!(settings.assistant, None);
    assert!(settings.browser.is_some());
    assert_eq!(
        settings
            .mcp
            .iter()
            .map(|one| one.name.as_str())
            .collect::<Vec<_>>(),
        ["local-tool"]
    );
    assert!(!times.contains_key("assistant"));
    assert_eq!(store.held_generation(), Ok(restored()));
    assert_eq!(store.behind(), Ok(None));
    assert_eq!(first_run::read(&store), FirstRun::Joined);
    assert!(store.refilling());
    let aside = aside(home, &restored());
    assert_eq!(aside.parent(), Some(home.put_aside().as_path()));
    for name in SHARED {
        assert_eq!(
            fs::read_to_string(aside.join(name)).expect("aside"),
            name,
            "{name}"
        );
    }
    for name in FOLDERS {
        assert!(aside.join(name).join("one").exists(), "{name}");
    }
    let before = Settings::load(&aside.join("settings.sqlite3")).expect("read");
    assert!(before.assistant.is_some());
}

#[test]
fn a_pc_that_is_behind_sets_aside_what_the_pcs_share_and_keeps_its_own() {
    let home = pc_behind();
    let store = PcStore::new(&home);
    let named = store.device().expect("a name");

    assert_eq!(settle(&home), Ok(true));

    started_over(&home);
    assert_ne!(store.device().expect("a name"), named);
    assert_eq!(settle(&home), Ok(false), "once is enough");
    started_over(&home);
}

#[test]
fn a_pc_cut_off_while_it_set_its_data_aside_goes_on_where_it_was() {
    let home = pc_behind();
    let aside = aside(&home, &restored());
    only_the_user(&aside).expect("a folder");
    for name in ["record", "graph.rhizodb", "settings.sqlite3"] {
        fs::rename(home.data().join(name), aside.join(name)).expect("moved");
    }
    fs::write(home.data().join(DRAFT), "half").expect("written");

    settle(&home).expect("settled");

    started_over(&home);
}

#[test]
fn a_pc_whose_data_cannot_be_set_aside_keeps_all_of_it() {
    let home = pc_behind();
    fs::write(home.settings(), "no settings at all").expect("written");
    let before = names(&home.data());

    assert_eq!(settle(&home), Ok(true));

    assert_eq!(names(&home.data()), before);
    assert_eq!(names(&home.put_aside()), BTreeSet::new());
    let store = PcStore::new(&home);
    assert_eq!(store.held_generation(), Ok(Generation::default()));
    assert_eq!(first_run::read(&store), FirstRun::Done);
    assert!(store.behind().expect("read").is_some(), "it tries again");
}

#[test]
fn an_open_window_keeps_the_data_in_place() {
    let home = pc_behind();
    let _window = Opener::Windows.take(&home).expect("a window");
    let before = names(&home.data());

    settle(&home).expect("settled");

    assert_eq!(names(&home.data()), before);
    assert!(!PcStore::new(&home).refilling());
}

#[test]
fn what_was_set_aside_goes_after_a_week() {
    let home = pc_behind();
    settle(&home).expect("settled");
    let store = PcStore::new(&home);
    let at = store.put_aside_at().expect("read").expect("set aside");

    drop_old(&home, &store, at + KEPT_FOR_MS - 1);
    assert!(home.put_aside().exists());

    drop_old(&home, &store, at + KEPT_FOR_MS);
    assert!(!home.put_aside().exists());
    assert_eq!(store.put_aside_at(), Ok(None));
}

#[test]
fn what_is_dropped_is_no_longer_what_was_set_aside() {
    let home = pc_behind();
    settle(&home).expect("settled");
    let store = PcStore::new(&home);
    let at = store.put_aside_at().expect("read").expect("set aside");
    let aside = aside(&home, &restored());
    assert!(aside.exists());
    fs::rename(&aside, home.put_aside().join(DROPPED)).expect("cut off while dropping");

    drop_old(&home, &store, at + KEPT_FOR_MS);

    assert!(!home.put_aside().exists());
    assert_eq!(store.put_aside_at(), Ok(None));
}

#[test]
fn only_the_last_data_set_aside_is_kept() {
    let home = pc_behind();
    settle(&home).expect("settled");
    let store = PcStore::new(&home);
    let later = Generation {
        count: 2,
        ..restored()
    };
    store
        .keep_behind(&Behind {
            generation: later.clone(),
            window: false,
        })
        .expect("kept");

    assert_eq!(settle(&home), Ok(false));

    assert_eq!(
        listed(&home.put_aside()).expect("listed"),
        [aside(&home, &later)]
    );
}

#[test]
fn a_generation_that_is_no_later_changes_nothing() {
    let home = pc_behind();
    PcStore::new(&home)
        .begin_refill(&restored(), "done", 0)
        .expect("kept");
    PcStore::new(&home)
        .keep_behind(&Behind {
            generation: restored(),
            window: true,
        })
        .expect("kept");
    let before = names(&home.data());

    assert_eq!(settle(&home), Ok(false));

    assert_eq!(names(&home.data()), before);
}

#[test]
fn only_a_new_pc_takes_the_generation_of_the_one_it_joins() {
    let home = Home::closed(dotori_testing::folder("refill-new").join("home")).expect("a home");
    let store = PcStore::new(&home);
    store.take_generation(&restored()).expect("kept");
    assert_eq!(store.held_generation(), Ok(restored()));

    let used = PcStore::new(&pc_behind());
    used.take_generation(&restored()).expect("read");
    assert_eq!(used.held_generation(), Ok(Generation::default()));
}

#[test]
fn everything_the_home_keeps_as_data_is_either_shared_or_this_pcs_own() {
    const OWN: [&str; 3] = ["vault.sqlite3", "vault.key", "pc.key"];
    let home = pc_behind();
    let named: BTreeSet<&str> = include_str!("home.rs")
        .split("self.data().join(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert!(named.len() > OWN.len());
    for name in named {
        assert_ne!(
            shared(&home, OsStr::new(name)),
            OWN.contains(&name),
            "{name}"
        );
    }
}
