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
fn a_file_a_newer_dotori_wrote_is_refused() {
    let path = folder("newer").join("notes.sqlite3");
    open(&path, "", SCHEMA, 2).expect("opened");

    let refused = open(&path, "", SCHEMA, 1).expect_err("refused");

    assert!(refused.contains("in format 2"), "{refused}");
    assert_eq!(version(&path), 2, "left as it was");
}

#[test]
fn a_file_in_an_older_format_is_refused_and_left_as_it_was() {
    let path = folder("older").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1)
        .expect("opened")
        .execute("INSERT INTO notes (text) VALUES ('kept')", [])
        .expect("inserted");

    let refused = open(&path, "", SCHEMA, 2).expect_err("refused");

    assert!(refused.contains("in format 1"), "{refused}");
    assert_eq!(version(&path), 1, "left as it was");
}

#[test]
fn a_file_with_tables_but_no_format_is_refused_and_left_as_it_was() {
    let path = folder("unmarked").join("notes.sqlite3");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    Connection::open(&path)
        .expect("opened")
        .execute_batch("CREATE TABLE notes (id INTEGER PRIMARY KEY, body BLOB);")
        .expect("made");

    let refused = open(&path, "", SCHEMA, 1).expect_err("refused");

    assert!(refused.contains("no format"), "{refused}");
    assert_eq!(version(&path), 0, "left unmarked");
    let mode: String = Connection::open(&path)
        .expect("opened")
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .expect("read");
    assert_eq!(mode, "delete", "left in its journal mode");
}

#[test]
fn a_file_opened_again_keeps_what_it_holds() {
    let path = folder("again").join("notes.sqlite3");
    open(&path, "", SCHEMA, 1)
        .expect("opened")
        .execute("INSERT INTO notes (text) VALUES ('kept')", [])
        .expect("inserted");

    let kept: String = open(&path, "", SCHEMA, 1)
        .expect("opened again")
        .query_row("SELECT text FROM notes", [], |row| row.get(0))
        .expect("read");

    assert_eq!(kept, "kept");
}

#[test]
fn every_file_is_kept_in_wal_mode_even_one_made_with_a_journal() {
    let path = folder("wal").join("notes.sqlite3");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    Connection::open(&path)
        .expect("opened")
        .execute_batch("PRAGMA journal_mode = DELETE; CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT NOT NULL); PRAGMA user_version = 1;")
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
