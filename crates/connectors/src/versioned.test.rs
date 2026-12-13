use super::*;

const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL)";

fn folder(name: &str) -> std::path::PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-versioned-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn version(path: &Path) -> i64 {
    Connection::open(path)
        .expect("opened")
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("read")
}

#[test]
fn a_new_file_gets_its_tables_and_format() {
    let path = folder("new").join("notes.sqlite3");

    let opened = open(&path, "", SCHEMA, 1).expect("opened");
    opened
        .execute("INSERT INTO notes (text) VALUES ('a')", [])
        .expect("inserted");

    assert_eq!(version(&path), 1);
}

#[test]
fn a_file_from_before_formats_were_marked_keeps_what_it_holds() {
    let path = folder("old").join("notes.sqlite3");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    let old = Connection::open(&path).expect("opened");
    old.execute_batch(SCHEMA).expect("made");
    old.execute("INSERT INTO notes (text) VALUES ('kept')", [])
        .expect("inserted");
    drop(old);

    let opened = open(&path, "", SCHEMA, 1).expect("opened");
    let kept: String = opened
        .query_row("SELECT text FROM notes", [], |row| row.get(0))
        .expect("read");

    assert_eq!(kept, "kept");
    assert_eq!(version(&path), 1);
}

#[test]
fn a_file_a_newer_dotori_wrote_is_refused() {
    let path = folder("newer").join("notes.sqlite3");
    open(&path, "", SCHEMA, 2).expect("opened");

    let refused = open(&path, "", SCHEMA, 1).expect_err("refused");

    assert!(refused.contains("newer dotori (format 2)"), "{refused}");
}

#[test]
fn an_older_file_is_upgraded_once_from_the_format_it_had() {
    let path = folder("upgrade").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1).expect("opened");
    let mut upgraded = Vec::new();

    upgrading(&path, "", SCHEMA, 2, |_, found| {
        upgraded.push(found);
        Ok(())
    })
    .expect("upgraded");
    upgrading(&path, "", SCHEMA, 2, |_, found| {
        upgraded.push(found);
        Ok(())
    })
    .expect("opened");

    assert_eq!(upgraded, [1]);
    assert_eq!(version(&path), 2);
}

#[test]
fn a_failed_upgrade_leaves_the_file_in_its_format() {
    let path = folder("failed").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1).expect("opened");

    let failed = upgrading(&path, "", SCHEMA, 2, |_, _| {
        Err(rusqlite::Error::InvalidQuery)
    });

    assert!(failed.is_err());
    assert_eq!(version(&path), 1);
}

const WITH_TAGS: &str = "CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL, \
     tags TEXT NOT NULL DEFAULT '')";

#[test]
fn an_upgrade_that_leaves_out_a_new_column_is_undone() {
    let path = folder("no-column").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1).expect("opened");

    let refused = upgrading(&path, "", WITH_TAGS, 2, |_, _| Ok(())).expect_err("refused");

    assert!(refused.contains("tags text not null"), "{refused}");
    assert_eq!(version(&path), 1);
}

#[test]
fn an_upgrade_that_adds_the_new_column_opens_like_a_new_file() {
    let path = folder("column").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1).expect("opened");

    let opened = upgrading(&path, "", WITH_TAGS, 2, |connection, _| {
        connection.execute_batch("ALTER TABLE notes ADD COLUMN \"tags\"   text not null default ''")
    })
    .expect("upgraded");
    opened
        .execute("INSERT INTO notes (text, tags) VALUES ('a', 'b')", [])
        .expect("inserted");

    assert_eq!(version(&path), 2);
}

#[test]
fn an_upgrade_makes_triggers_again_from_the_schema() {
    let path = folder("trigger").join("notes.sqlite3");
    let old = format!(
        "{SCHEMA}; CREATE TRIGGER IF NOT EXISTS kept BEFORE DELETE ON notes \
         BEGIN SELECT RAISE(ABORT, 'old'); END;"
    );
    let new = old.replace("'old'", "'new'");
    open(&path, "", &old, 1).expect("opened");

    let opened = upgrading(&path, "", &new, 2, |_, _| Ok(())).expect("upgraded");
    opened
        .execute("INSERT INTO notes (text) VALUES ('a')", [])
        .expect("inserted");
    let refused = opened
        .execute("DELETE FROM notes", [])
        .expect_err("refused");

    assert!(refused.to_string().contains("new"), "{refused}");
}

#[test]
fn an_upgrade_that_leaves_out_a_new_check_is_undone() {
    let path = folder("check").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1).expect("opened");
    let checked = SCHEMA.replace(
        "text TEXT NOT NULL",
        "text TEXT NOT NULL CHECK (text != '')",
    );

    let refused = upgrading(&path, "", &checked, 2, |_, _| Ok(())).expect_err("refused");

    assert!(refused.contains("check"), "{refused}");
    assert_eq!(version(&path), 1);
}

#[test]
fn an_upgrade_runs_with_the_pragmas_already_set() {
    let path = folder("pragmas").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1).expect("opened");
    let mut secure = None;

    upgrading(
        &path,
        "PRAGMA secure_delete = ON;",
        SCHEMA,
        2,
        |connection, _| {
            secure = Some(
                connection.pragma_query_value(None, "secure_delete", |row| row.get::<_, i64>(0))?,
            );
            Ok(())
        },
    )
    .expect("upgraded");

    assert_eq!(secure, Some(1));
}

#[test]
fn every_file_is_kept_in_wal_mode_even_one_made_with_a_journal() {
    let path = folder("wal").join("notes.sqlite3");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    Connection::open(&path)
        .expect("opened")
        .execute_batch("PRAGMA journal_mode = DELETE; CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL);")
        .expect("made");

    let opened = open(&path, "", SCHEMA, 1).expect("opened");
    opened
        .execute("INSERT INTO notes (text) VALUES ('a')", [])
        .expect("inserted");

    let mode: String = opened
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .expect("read");
    assert_eq!(mode, "wal");
    assert!(!path.with_extension("sqlite3-journal").exists());
    let synchronous: i64 = opened
        .query_row("PRAGMA synchronous", [], |row| row.get(0))
        .expect("read");
    assert_eq!(synchronous, 1, "flushed at checkpoints");
}

#[test]
fn a_scrub_another_process_held_up_is_done_after_the_next_work() {
    let path = folder("scrub").join("notes.sqlite3");
    let opened = open(&path, "PRAGMA secure_delete = ON;", SCHEMA, 1).expect("opened");
    opened.busy_timeout(Duration::from_millis(50)).expect("set");
    let mut scrubbing = Scrubbing::new(opened);
    let log = path.with_extension("sqlite3-wal");
    let reader = Connection::open(&path).expect("opened");
    reader.execute_batch("BEGIN").expect("began");
    let _: i64 = reader
        .query_row("SELECT COUNT(*) FROM notes", [], |row| row.get(0))
        .expect("read");

    scrubbing
        .run(|connection| connection.execute("INSERT INTO notes (text) VALUES ('secret')", []))
        .expect("written");
    assert!(scrubbing.pending(), "a reader holds the log");

    reader.execute_batch("COMMIT").expect("ended");
    scrubbing
        .run(|connection| {
            connection.query_row("SELECT COUNT(*) FROM notes", [], |row| row.get::<_, i64>(0))
        })
        .expect("read");

    assert!(!scrubbing.pending());
    assert_eq!(
        std::fs::metadata(&log).map(|meta| meta.len()).unwrap_or(0),
        0
    );
}

#[test]
fn a_log_an_earlier_process_left_is_scrubbed_after_the_first_work() {
    let path = folder("left").join("notes.sqlite3");
    let earlier = open(&path, "", SCHEMA, 1).expect("opened");
    let holder = Connection::open(&path).expect("opened");
    let _: i64 = holder
        .query_row("SELECT COUNT(*) FROM notes", [], |row| row.get(0))
        .expect("read");
    earlier
        .execute("INSERT INTO notes (text) VALUES ('secret')", [])
        .expect("written");
    drop(earlier);
    let log = path.with_extension("sqlite3-wal");
    assert!(std::fs::metadata(&log).expect("kept").len() > 0);

    let mut scrubbing = Scrubbing::new(open(&path, "", SCHEMA, 1).expect("opened"));
    scrubbing
        .run(|connection| {
            connection.query_row("SELECT COUNT(*) FROM notes", [], |row| row.get::<_, i64>(0))
        })
        .expect("read");

    assert!(!scrubbing.pending());
    assert_eq!(std::fs::metadata(&log).expect("kept").len(), 0);
    drop(holder);
}
