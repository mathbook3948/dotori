use std::io::Write;

use serde_json::json;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::*;
use crate::backup::tests::Pc;
use crate::first_run;
use crate::first_run::FirstRun;
use crate::settings::kept_at;
use crate::topics::Topics;

const PASSWORD: &str = "paper lantern";

fn restored(pc: &Pc, password: Option<&str>) -> Result<(), Refused> {
    restore(
        &pc.home,
        &pc.folder.join("backup.zip"),
        password.map(Secret::from).as_ref(),
        || Ok(()),
    )
}

fn said(pc: &Pc) -> Vec<String> {
    listed(&pc.home.record())
        .expect("listed")
        .iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == SQLITE)
        })
        .map(|year| {
            Connection::open(year)
                .and_then(|year| {
                    year.query_row("SELECT group_concat(text) FROM records", [], |row| {
                        row.get(0)
                    })
                })
                .expect("read")
        })
        .collect()
}

fn assistant(home: &Home) -> Option<String> {
    Settings::load(&home.settings())
        .expect("read")
        .assistant
        .and_then(|assistant| assistant.name)
}

fn changed_since(pc: &Pc) {
    Connection::open(pc.home.record().join("2025.sqlite3"))
        .and_then(|year| year.execute("INSERT INTO records (text) VALUES ('undone')", []))
        .expect("said");
    pc.file("routines/later.js", "export const time = '10:00';");
    Topics::of(&pc.home).add("cooking", 30).expect("added");
    kept_at(
        &pc.home.settings(),
        json!({
            "assistant": { "name": "Birch" },
            "browser": { "path": "/opt/there/browser" },
            "mcp": [
                { "name": "mail", "url": "https://mail.example.com/mcp" },
                { "name": "new-tool", "command": "/opt/there/tool" }
            ],
        }),
    );
}

#[test]
fn a_restored_backup_takes_the_place_of_what_the_pcs_share_and_can_be_undone() {
    let pc = Pc::new();
    let store = PcStore::new(&pc.home);
    first_run::write(&store, FirstRun::Done).expect("kept");
    pc.export(None);
    let before = said(&pc);
    changed_since(&pc);
    let changed = said(&pc);
    assert_ne!(changed, before);

    restored(&pc, None).expect("unpacked");
    assert_eq!(said(&pc), changed, "nothing changes while dotori runs");
    assert_eq!(refill::settle(&pc.home), Ok(true));

    assert_eq!(said(&pc), before);
    assert!(!pc.home.routine_files().join("later.js").exists());
    let (settings, times) = Settings::load_timed(&pc.home.settings()).expect("read");
    assert_eq!(assistant(&pc.home).as_deref(), Some("Acorn"));
    assert_eq!(
        settings.browser.and_then(|browser| browser.path).as_deref(),
        Some(Path::new("/opt/there/browser"))
    );
    let connectors: Vec<&str> = settings.mcp.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(connectors, ["notes", "new-tool"]);
    assert!(times["assistant"] > 0 && times[&settings::connector_time("notes")] > 0);
    let generation = store.held_generation().expect("read");
    assert_eq!(generation.count, 1);
    assert_eq!(store.lives_since(), generation.at_ms);
    assert_eq!(first_run::read(&store), FirstRun::Done);
    assert!(!store.refilling() && !store.restore_failed());
    assert!(store.restored_at().is_some());
    assert!(!pc.home.restoring().exists());
    assert_eq!(refill::settle(&pc.home), Ok(false), "once is enough");

    undo(&pc.home, || Ok(())).expect("readied");
    assert_eq!(refill::settle(&pc.home), Ok(true));
    assert_eq!(said(&pc), changed);
    assert!(pc.home.routine_files().join("later.js").exists());
    assert_eq!(assistant(&pc.home).as_deref(), Some("Birch"));
    assert_eq!(store.held_generation().expect("read").count, 2);
}

#[test]
fn a_sealed_backup_fills_only_the_names_the_vault_has_no_value_for() {
    let pc = Pc::new();
    let vault = Vault::new(&pc.home);
    vault.set("lost-token", "an old value", 20).expect("kept");
    pc.export(Some(PASSWORD));
    vault
        .set("weather-token", "a newer value", 30)
        .expect("kept");
    vault.remove("lost-token", 30).expect("removed");

    for wrong in [None, Some("another password")] {
        assert_eq!(restored(&pc, wrong), Err(Refused::Password));
        assert!(!pc.home.restoring().exists());
    }
    restored(&pc, Some(PASSWORD)).expect("unpacked");

    let held: Vec<(String, String)> = vault
        .copy()
        .expect("opened")
        .into_iter()
        .filter_map(|copy| Some((copy.name, copy.value?.expose().clone())))
        .collect();
    let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    assert_eq!(
        held,
        [
            pair("lost-token", "an old value"),
            pair("weather-token", "a newer value")
        ]
    );
}

#[test]
fn a_restore_dotori_does_not_start_again_for_changes_nothing() {
    let pc = Pc::new();
    pc.export(None);
    changed_since(&pc);
    let changed = said(&pc);
    let refused = restore(&pc.home, &pc.folder.join("backup.zip"), None, || {
        Err(String::from("dotori does not answer"))
    });
    assert!(matches!(refused, Err(Refused::Failed(_))));
    assert_eq!(refill::settle(&pc.home), Ok(false));
    assert_eq!(said(&pc), changed);
}

fn made_up(pc: &Pc, entries: &[(&str, &[u8])]) {
    let file = File::create(pc.folder.join("backup.zip")).expect("a file");
    let mut zip = ZipWriter::new(file);
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default())
            .expect("begun");
        zip.write_all(bytes).expect("written");
    }
    zip.finish().expect("finished");
}

#[test]
fn only_files_a_backup_holds_are_unpacked() {
    let pc = Pc::new();
    let about = format!(r#"{{"format":1,"dotori":"{VERSION}","made_ms":1}}"#);
    for name in [
        "data/../outside",
        "data/skills/../../outside",
        "data/skills//one",
        "data/skills/./one",
        "/data/topics.sqlite3",
        "data//etc/passwd",
        "data/pc.key",
        "data/vault.sqlite3",
        "data/topics.sqlite3-wal",
        "data/topics.sqlite3/one",
        "data/skills",
        "data/record/one.sqlite3",
        "data/record/2025.sqlite3-wal",
        "data/record/2025/one",
        "data/",
        "outside",
    ] {
        made_up(&pc, &[(ABOUT, about.as_bytes()), (name, b"harm")]);
        assert!(
            matches!(restored(&pc, None), Err(Refused::Failed(_))),
            "{name}"
        );
        assert!(!pc.home.restoring().exists(), "{name}");
    }
    assert_eq!(PcStore::new(&pc.home).restoring(), Ok(None));
}

#[test]
fn a_backup_of_a_newer_dotori_or_with_a_file_that_does_not_read_is_refused() {
    let pc = Pc::new();
    for about in [
        format!(r#"{{"format":2,"dotori":"{VERSION}"}}"#),
        String::from(r#"{"format":1,"dotori":"999.0.0","made_ms":1}"#),
    ] {
        made_up(&pc, &[(ABOUT, about.as_bytes())]);
        assert_eq!(restored(&pc, None), Err(Refused::Newer));
        assert_eq!(look(&pc.folder.join("backup.zip")), Err(Refused::Newer));
    }
    let about = format!(r#"{{"format":1,"dotori":"{VERSION}","made_ms":1}}"#);
    for name in ["topics.sqlite3", "settings.sqlite3", "graph.rhizodb"] {
        let name = format!("data/{name}");
        made_up(&pc, &[(ABOUT, about.as_bytes()), (&name, b"not that")]);
        assert!(
            matches!(restored(&pc, None), Err(Refused::Failed(_))),
            "{name}"
        );
    }
}

#[test]
fn going_back_to_data_that_is_gone_or_not_whole_changes_nothing() {
    for gone in ["", "record", "settings.sqlite3"] {
        let pc = Pc::new();
        pc.export(None);
        restored(&pc, None).expect("unpacked");
        assert_eq!(refill::settle(&pc.home), Ok(true));
        let before = said(&pc);
        let store = PcStore::new(&pc.home);
        let generation = store.held_generation().expect("read");

        let aside = refill::aside(&pc.home, &generation).join(gone);
        if aside.is_dir() {
            fs::remove_dir_all(&aside).expect("dropped");
        } else {
            fs::remove_file(&aside).expect("dropped");
        }
        assert!(
            matches!(undo(&pc.home, || Ok(())), Err(Refused::Failed(_))),
            "{gone}"
        );
        assert_eq!(store.restoring(), Ok(None));
        assert_eq!(refill::settle(&pc.home), Ok(false));
        assert_eq!(said(&pc), before);
        assert_eq!(store.held_generation(), Ok(generation));
    }
}

#[test]
fn a_backup_with_no_data_in_it_is_refused() {
    let pc = Pc::new();
    let about = format!(r#"{{"format":1,"dotori":"{VERSION}","made_ms":1}}"#);
    made_up(&pc, &[(ABOUT, about.as_bytes())]);
    assert!(matches!(restored(&pc, None), Err(Refused::Failed(_))));
    assert_eq!(PcStore::new(&pc.home).restoring(), Ok(None));
}

fn code_in(path: &Path) -> Vec<String> {
    Connection::open(path)
        .expect("opened")
        .prepare("SELECT name FROM sqlite_schema WHERE type IN ('trigger', 'view') ORDER BY name")
        .expect("read")
        .query_map([], |row| row.get(0))
        .expect("read")
        .collect::<rusqlite::Result<_>>()
        .expect("read")
}

#[test]
fn triggers_and_views_a_backup_brings_do_not_come_along() {
    let pc = Pc::new();
    let year = pc.home.record().join("2025.sqlite3");
    for (path, table) in [(&year, "records"), (&pc.home.topics(), "topics")] {
        Connection::open(path)
            .expect("opened")
            .execute_batch(&format!(
                "CREATE TRIGGER \"a \"\" b\" AFTER INSERT ON {table} BEGIN SELECT 1; END;
                 CREATE TRIGGER records_never_change AFTER INSERT ON {table} BEGIN SELECT 1; END;
                 CREATE VIEW harm AS SELECT 1;"
            ))
            .expect("made");
    }
    pc.export(None);
    restored(&pc, None).expect("unpacked");
    assert_eq!(refill::settle(&pc.home), Ok(true));

    assert!(code_in(&pc.home.topics()).is_empty());
    assert_eq!(
        code_in(&year),
        [
            "forgotten_never_changes",
            "forgotten_never_shrinks",
            "records_never_change",
            "records_shrink_only_when_forgotten"
        ]
    );
    let guard: String = Connection::open(&year)
        .and_then(|year| {
            year.query_row(
                "SELECT sql FROM sqlite_schema WHERE name = 'records_never_change'",
                [],
                |row| row.get(0),
            )
        })
        .expect("read");
    assert!(guard.contains("BEFORE UPDATE"), "{guard}");
}

#[test]
fn names_windows_keeps_for_devices_or_changes_are_no_files() {
    for name in [
        "CON",
        "nul.txt",
        "Com1.md",
        "LPT\u{b9}",
        "a.",
        "a ",
        "a:b",
        "a\\b",
    ] {
        assert!(!names_a_file_on_windows(name), "{name}");
    }
    for name in [
        "SKILL.md",
        "console",
        "com",
        "COM10",
        "nullable.js",
        "한글.md",
    ] {
        assert!(names_a_file_on_windows(name), "{name}");
    }
}
