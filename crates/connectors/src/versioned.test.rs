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

    let opened = open(&path, "", SCHEMA, &[]).expect("opened");
    opened
        .execute("INSERT INTO notes (text) VALUES ('a')", [])
        .expect("inserted");

    assert_eq!(version(&path), 1);
}

fn noted(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch("ALTER TABLE notes ADD COLUMN noted INTEGER NOT NULL DEFAULT 0")
}

fn broken(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute_batch("DELETE FROM notes; SELECT * FROM missing")
}

#[test]
fn the_format_grows_only_with_its_steps() {
    assert_eq!(format(&[]), 1);
    assert_eq!(format(&[&noted, &noted]), 3);
}

#[test]
fn a_file_a_newer_dotori_wrote_is_refused() {
    let path = folder("newer").join("notes.sqlite3");
    open(&path, "", SCHEMA, &[&noted]).expect("opened");

    let refused = open(&path, "", SCHEMA, &[]).expect_err("refused");

    assert!(refused.contains("newer dotori"), "{refused}");
    assert_eq!(version(&path), 2, "left as it was");
}

#[test]
fn a_file_in_an_older_format_moves_to_this_one_with_what_it_held() {
    let path = folder("older").join("notes.sqlite3");
    open(&path, "", SCHEMA, &[])
        .expect("opened")
        .execute("INSERT INTO notes (text) VALUES ('kept')", [])
        .expect("inserted");

    let opened = open(&path, "", SCHEMA, &[&noted]).expect("moved");

    let kept: (String, i64) = opened
        .query_row("SELECT text, noted FROM notes", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .expect("read");
    assert_eq!(kept, (String::from("kept"), 0));
    assert_eq!(version(&path), 2);
}

#[test]
fn a_step_that_fails_leaves_the_file_as_it_was() {
    let path = folder("failed").join("notes.sqlite3");
    open(&path, "", SCHEMA, &[])
        .expect("opened")
        .execute("INSERT INTO notes (text) VALUES ('kept')", [])
        .expect("inserted");

    open(&path, "", SCHEMA, &[&broken]).expect_err("failed");

    assert_eq!(version(&path), 1);
    let kept: String = open(&path, "", SCHEMA, &[])
        .expect("opened")
        .query_row("SELECT text FROM notes", [], |row| row.get(0))
        .expect("read");
    assert_eq!(kept, "kept");
}

#[test]
fn a_schema_changed_without_a_new_format_is_caught() {
    let formats = folder("frozen");
    std::fs::create_dir_all(&formats).expect("made");
    std::fs::write(formats.join("1.sql"), SCHEMA).expect("kept");
    frozen(&formats, SCHEMA, &[]).expect("unchanged");

    let changed = format!("{SCHEMA}; CREATE TABLE IF NOT EXISTS tags (name TEXT PRIMARY KEY)");
    let caught = frozen(&formats, &changed, &[]).expect_err("caught");
    assert!(caught.contains("new format"), "{caught}");

    std::fs::write(formats.join("2.sql"), &changed).expect("kept");
    let added = |connection: &Connection| {
        connection.execute_batch("CREATE TABLE tags (name TEXT PRIMARY KEY)")
    };
    frozen(&formats, &changed, &[&added]).expect("moves");
    let skipped = |_: &Connection| Ok(());
    frozen(&formats, &changed, &[&skipped]).expect("schema adds the new table");
    let wrong = |connection: &Connection| {
        connection.execute_batch("CREATE TABLE tags (name TEXT PRIMARY KEY, extra TEXT)")
    };
    let caught = frozen(&formats, &changed, &[&wrong]).expect_err("caught");
    assert!(caught.contains("does not end up"), "{caught}");
}

#[test]
fn a_file_with_tables_but_no_format_is_refused_and_left_as_it_was() {
    let path = folder("unmarked").join("notes.sqlite3");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    Connection::open(&path)
        .expect("opened")
        .execute_batch("CREATE TABLE notes (id INTEGER PRIMARY KEY, body BLOB);")
        .expect("made");

    let refused = open(&path, "", SCHEMA, &[]).expect_err("refused");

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
    open(&path, "", SCHEMA, &[])
        .expect("opened")
        .execute("INSERT INTO notes (text) VALUES ('kept')", [])
        .expect("inserted");

    let kept: String = open(&path, "", SCHEMA, &[])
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

    let opened = open(&path, "", SCHEMA, &[]).expect("opened");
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
    let opened = open(&path, "PRAGMA secure_delete = ON;", SCHEMA, &[]).expect("opened");
    opened.busy_timeout(Duration::from_millis(50)).expect("set");
    let mut scrubbing = Scrubbing::new(opened, &[]).expect("watched");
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

fn on_disk(path: &Path, text: &str) -> bool {
    [path.to_owned(), path.with_extension("sqlite3-wal")]
        .iter()
        .any(|path| {
            std::fs::read(path)
                .unwrap_or_default()
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        })
}

#[test]
fn every_write_but_one_to_plain_tables_scrubs() {
    const TABLES: &str = "CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, text TEXT);
        CREATE TABLE IF NOT EXISTS counts (name TEXT PRIMARY KEY, count INTEGER);";
    let ways: [(&str, bool); 9] = [
        ("INSERT INTO notes VALUES (2, 'more')", true),
        ("INSERT INTO counts VALUES ('b', 1)", false),
        ("UPDATE counts SET count = 2", false),
        ("DELETE FROM counts WHERE count = 1", false),
        ("UPDATE notes SET text = 'other'", true),
        ("DELETE FROM notes WHERE id = 1", true),
        ("DELETE FROM notes", true),
        ("INSERT OR REPLACE INTO notes VALUES (1, 'other')", true),
        (
            "INSERT INTO notes VALUES (1, 'other') \
             ON CONFLICT (id) DO UPDATE SET text = excluded.text",
            true,
        ),
    ];
    for (n, (write, scrubs)) in ways.into_iter().enumerate() {
        let path = folder(&format!("ways-{n}")).join("notes.sqlite3");
        let opened = open(&path, "PRAGMA secure_delete = ON;", TABLES, &[]).expect("opened");
        let mut scrubbing = Scrubbing::new(opened, &["counts"]).expect("watched");
        scrubbing
            .run(|connection| {
                connection.execute_batch(
                    "INSERT INTO notes VALUES (1, 'the-secret'); INSERT INTO counts VALUES ('a', 1)",
                )
            })
            .expect("written");

        scrubbing
            .run(|connection| connection.execute_batch(write))
            .expect("written");

        let log = std::fs::metadata(path.with_extension("sqlite3-wal"))
            .map(|meta| meta.len())
            .unwrap_or(0);
        assert_eq!(log == 0, scrubs, "{write}");
        let removed = scrubs && !write.contains("more");
        assert_eq!(on_disk(&path, "the-secret"), !removed, "{write}");
    }
}

#[test]
fn a_row_removed_by_work_that_fails_afterwards_is_scrubbed_too() {
    let path = folder("half").join("notes.sqlite3");
    let opened = open(&path, "PRAGMA secure_delete = ON;", SCHEMA, &[]).expect("opened");
    let mut scrubbing = Scrubbing::new(opened, &[]).expect("watched");
    scrubbing
        .run(|connection| connection.execute("INSERT INTO notes (text) VALUES ('the-secret')", []))
        .expect("written");

    let failed = scrubbing.run(|connection| {
        connection.execute("DELETE FROM notes", [])?;
        connection.execute("DELETE FROM nowhere", [])
    });

    assert!(failed.is_err());
    assert!(!on_disk(&path, "the-secret"));
}

#[test]
fn a_log_an_earlier_process_left_is_scrubbed_after_the_first_work() {
    let path = folder("left").join("notes.sqlite3");
    let earlier = open(&path, "", SCHEMA, &[]).expect("opened");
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

    let mut scrubbing =
        Scrubbing::new(open(&path, "", SCHEMA, &[]).expect("opened"), &[]).expect("watched");
    scrubbing
        .run(|connection| {
            connection.query_row("SELECT COUNT(*) FROM notes", [], |row| row.get::<_, i64>(0))
        })
        .expect("read");

    assert!(!scrubbing.pending());
    assert_eq!(std::fs::metadata(&log).expect("kept").len(), 0);
    drop(holder);
}

#[test]
fn a_step_that_leaves_an_old_check_in_place_is_caught() {
    let formats = folder("checks");
    std::fs::create_dir_all(&formats).expect("made");
    let old = "CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, kind TEXT CHECK (kind IN ('a')))";
    let new = "CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, kind TEXT CHECK (kind IN ('a', 'b')))";
    std::fs::write(formats.join("1.sql"), old).expect("kept");
    std::fs::write(formats.join("2.sql"), new).expect("kept");
    let skipped = |_: &Connection| Ok(());

    let caught = frozen(&formats, new, &[&skipped]).expect_err("caught");

    assert!(caught.contains("does not end up"), "{caught}");
}

#[test]
fn a_file_marked_with_a_format_below_zero_is_refused_and_left_as_it_was() {
    let path = folder("below").join("notes.sqlite3");
    open(&path, "", SCHEMA, &[]).expect("opened");
    Connection::open(&path)
        .expect("opened")
        .pragma_update(None, "user_version", -3)
        .expect("marked");

    open(&path, "", SCHEMA, &[&noted]).expect_err("refused");

    assert_eq!(version(&path), -3);
}

#[test]
fn a_new_file_opened_by_several_at_once_is_read_by_all_of_them() {
    let folder = folder("at-once");
    for round in 0..20 {
        let path = folder.join(format!("notes-{round}.sqlite3"));
        let start = std::sync::Arc::new(std::sync::Barrier::new(4));
        let openers: Vec<_> = (0..4)
            .map(|_| {
                let path = path.clone();
                let start = std::sync::Arc::clone(&start);
                std::thread::spawn(move || {
                    start.wait();
                    open(&path, "", SCHEMA, &[]).map(|_| ())
                })
            })
            .collect();
        for opener in openers {
            assert_eq!(opener.join().expect("joined"), Ok(()), "round {round}");
        }
    }
}

#[test]
fn a_new_file_is_whole_from_the_moment_it_is_there() {
    let folder = folder("whole");
    std::fs::create_dir_all(&folder).expect("made");
    for round in 0..20 {
        let path = folder.join(format!("notes-{round}.sqlite3"));
        let watched = path.clone();
        let start = std::sync::Arc::new(std::sync::Barrier::new(2));
        let ready = std::sync::Arc::clone(&start);
        let watcher = std::thread::spawn(move || {
            ready.wait();
            while !watched.exists() {
                std::hint::spin_loop();
            }
            std::fs::read(&watched).expect("read")
        });
        start.wait();
        open(&path, "", SCHEMA, &[]).expect("opened");

        let seen = watcher.join().expect("joined");

        assert_eq!(seen.get(18..20), Some(&[2, 2][..]), "in WAL mode");
        assert_eq!(seen.get(60..64), Some(&[0, 0, 0, 1][..]), "in format 1");
    }
}

#[test]
fn making_a_new_file_leaves_nothing_else_behind() {
    let folder = folder("alone");
    let path = folder.join("notes.sqlite3");

    drop(open(&path, "", SCHEMA, &[]).expect("opened"));
    open(&folder.join("broken.sqlite3"), "", "CREATE", &[]).expect_err("failed");

    let names: Vec<_> = std::fs::read_dir(&folder)
        .expect("listed")
        .map(|entry| entry.expect("read").file_name())
        .collect();
    assert_eq!(names, ["notes.sqlite3"]);
}

#[test]
fn a_new_file_takes_nothing_from_the_log_a_removed_one_left() {
    let path = folder("removed").join("notes.sqlite3");
    let log = path.with_extension("sqlite3-wal");
    let earlier = open(&path, "", SCHEMA, &[]).expect("opened");
    earlier
        .execute("INSERT INTO notes (text) VALUES ('removed')", [])
        .expect("inserted");
    let left = std::fs::read(&log).expect("kept");
    drop(earlier);
    std::fs::remove_file(&path).expect("removed");
    std::fs::write(&log, left).expect("left");

    let notes: i64 = open(&path, "", SCHEMA, &[])
        .expect("opened")
        .query_row("SELECT COUNT(*) FROM notes", [], |row| row.get(0))
        .expect("read");

    assert_eq!(notes, 0);
}

#[test]
fn an_empty_file_gets_its_tables_and_format() {
    let path = folder("empty").join("notes.sqlite3");
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    std::fs::write(&path, "").expect("made");

    open(&path, "", SCHEMA, &[]).expect("opened");

    assert_eq!(version(&path), 1);
}
