use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use serde_json::json;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Scratch {
    home: Home,
}

impl Scratch {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let home = Home {
            root: std::env::temp_dir().join(format!("dotori-pc-store-{}-{n}", std::process::id())),
        };
        let _ = std::fs::remove_dir_all(&home.root);
        Self { home }
    }

    fn store(&self) -> PcStore {
        PcStore::new(&self.home)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home.root);
    }
}

fn copy(at: i64) -> LoginCopy {
    LoginCopy {
        at,
        cookies: Secret::new(vec![
            json!({ "name": "sid", "value": format!("v{at}"), "domain": "example.com" }),
        ]),
    }
}

#[test]
fn a_pc_keeps_the_name_and_key_it_made_first() {
    let scratch = Scratch::new();
    let store = scratch.store();

    let name = store.device().expect("chosen");
    let key = store.identity().expect("made");

    assert_eq!(store.device().expect("read"), name);
    assert_eq!(name.len(), 32);
    assert!(name.bytes().all(|byte| byte.is_ascii_hexdigit()), "{name}");
    assert_eq!(store.identity().expect("read").public, key.public);
    assert_ne!(Scratch::new().store().device().expect("chosen"), name);
}

#[test]
fn only_the_user_can_read_the_store() {
    let scratch = Scratch::new();
    scratch.store().device().expect("chosen");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(scratch.home.pc())
            .expect("made")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn a_door_is_closed_only_by_the_process_that_opened_it() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let first = Door {
        port: 4242,
        token: door::token().expect("random"),
    };
    let second = Door {
        port: 4343,
        token: door::token().expect("random"),
    };

    assert!(Door::read(&store, door::DAEMON).is_err());
    store.open_door(door::DAEMON, &first).expect("opened");
    assert_eq!(Door::read(&store, door::DAEMON).expect("read"), first);
    store.open_door(door::DAEMON, &second).expect("opened");
    store.close_door(door::DAEMON, &first).expect("closed");
    assert_eq!(Door::read(&store, door::DAEMON).expect("read"), second);
    store.close_door(door::DAEMON, &second).expect("closed");
    assert!(store.door(door::DAEMON).expect("read").is_none());
}

#[test]
fn a_job_reads_back_as_the_daemon_set_it() {
    let scratch = Scratch::new();
    let store = scratch.store();

    assert_eq!(store.job("browser").expect("read"), None);
    store.set_job("browser", true).expect("set");
    store.set_job("linked", false).expect("set");

    assert_eq!(store.job("browser").expect("read"), Some(true));
    assert_eq!(store.job("linked").expect("read"), Some(false));
}

#[test]
fn only_logins_newer_than_any_here_are_kept_and_each_is_taken_once() {
    let scratch = Scratch::new();
    let store = scratch.store();
    store.keep_ours(&copy(10)).expect("kept");

    assert!(
        !store.keep_theirs(&copy(5)).expect("checked"),
        "older than this browser's own"
    );
    assert!(store.newer().is_none());
    assert!(store.keep_theirs(&copy(20)).expect("kept"));
    assert!(!store.keep_theirs(&copy(20)).expect("checked"));
    assert_eq!(store.newer(), Some(copy(20)));

    store.taken(20).expect("taken");

    assert!(store.newer().is_none());
    assert!(
        !store.keep_theirs(&copy(20)).expect("checked"),
        "a copy taken in is not kept again"
    );
    assert!(store.keep_theirs(&copy(30)).expect("kept"));
    assert_eq!(store.ours(), Some(copy(10)));
}

#[test]
fn the_book_of_pcs_reads_back_as_edited() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let peer = Peer {
        device: String::from("pc-b"),
        name: String::from("Laptop"),
        public_key: String::from("bb"),
        address: Some(String::from("100.64.0.2:47820")),
        since: 1_700_000_000,
    };

    let edited = store
        .edit_book(&mut |book| book.approve(peer.clone()))
        .expect("edited");
    assert_eq!(store.edit_book(&mut |_| false).expect("read"), None);
    store
        .edit_book(&mut |book| book.remove("cc", 1_700_000_100))
        .expect("edited");

    let book = store.book().expect("read");
    assert_eq!(edited.map(|book| book.peers), Some(vec![peer.clone()]));
    assert_eq!(book.peers, vec![peer]);
    assert_eq!(book.removed[0].public_key, "cc");
    assert_eq!(book.removed[0].at, 1_700_000_100);
}

#[test]
fn an_invite_stays_until_closed() {
    let scratch = Scratch::new();
    let store = scratch.store();

    let secret = store.open_invite(200).expect("opened");

    assert_eq!(
        store.invite().and_then(|invite| invite.open(100)),
        Some(secret)
    );
    store.close_invite();
    assert!(store.invite().is_none());
}

#[test]
fn which_pcs_are_linked_reads_back_as_kept() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let mut seen = Seen::default();
    seen.peers.insert(
        String::from("bb"),
        SeenPeer {
            linked: true,
            at: 1_700_000_000,
        },
    );

    store.keep_seen(&seen).expect("kept");

    assert_eq!(store.seen(), seen);
}

#[test]
fn accounts_are_found_by_kind_newest_first() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let card = |id: &str, kind: &str| AccountCard {
        id: id.to_owned(),
        kind: kind.to_owned(),
        email: Some(format!("{id}@example.com")),
        plan: None,
    };
    store
        .remember_account(&card("1", "claude-code"))
        .expect("kept");
    store
        .remember_account(&card("2", "claude-code"))
        .expect("kept");
    store.remember_account(&card("3", "codex")).expect("kept");

    let found = store.accounts("claude-code").expect("read");

    assert_eq!(
        found,
        vec![card("2", "claude-code"), card("1", "claude-code")]
    );
    assert!(store.has_account("3").expect("read"));
    assert!(!store.has_account("4").expect("read"));
}

#[test]
fn the_store_is_made_private_again_and_runs_in_wal() {
    let scratch = Scratch::new();
    std::fs::create_dir_all(&scratch.home.root).expect("a home");
    std::fs::write(scratch.home.pc(), b"").expect("an empty file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(scratch.home.pc(), std::fs::Permissions::from_mode(0o644))
            .expect("opened up");
    }
    let store = scratch.store();
    store.device().expect("chosen");

    let mode: String = store
        .with(|connection| connection.query_row("PRAGMA journal_mode", [], |row| row.get(0)))
        .expect("read");
    assert_eq!(mode, "wal");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(scratch.home.pc())
            .expect("made")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

fn footprint(origin: &str, at_ms: i64, tool: &str) -> Footprint {
    Footprint {
        origin: origin.to_owned(),
        at_ms,
        tool: tool.to_owned(),
        input: Some(String::from("return 1")),
        ok: true,
        result: Some(String::from("Returned: 1")),
        skilled: false,
    }
}

#[test]
fn footprints_come_back_as_left_and_only_those_after_the_read_mark() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let first = footprint("https://a.example", 1000, "run_in_browser");
    let other = footprint("https://b.example", 2000, "read_page");
    let second = Footprint {
        ok: false,
        skilled: true,
        input: None,
        result: None,
        ..footprint("https://a.example", 3000, "run_in_browser")
    };
    for each in [&first, &other, &second] {
        store.step(each).expect("kept");
    }

    let unread = store.unread().expect("read");
    assert_eq!(
        unread
            .iter()
            .map(|site| (site.origin.as_str(), site.newest_ms))
            .collect::<Vec<_>>(),
        [("https://a.example", 3000), ("https://b.example", 2000)]
    );
    let stored = store.footprints("https://a.example").expect("read");
    assert_eq!(
        stored
            .iter()
            .map(|each| each.footprint.clone())
            .collect::<Vec<_>>(),
        [first, second]
    );

    store
        .mark_read("https://a.example", stored[0].seq)
        .expect("marked");
    let left = store.footprints("https://a.example").expect("read");
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].footprint.at_ms, 3000);
    store
        .mark_read("https://a.example", left[0].seq)
        .expect("marked");
    store.mark_read("https://a.example", 0).expect("marked");
    assert!(
        store
            .footprints("https://a.example")
            .expect("read")
            .is_empty()
    );
    assert_eq!(store.unread().expect("read").len(), 1);
}

#[test]
fn the_read_mark_survives_a_new_store_and_never_goes_back() {
    let scratch = Scratch::new();
    let store = scratch.store();
    store
        .step(&footprint("https://a.example", 1000, "read_page"))
        .expect("kept");
    let seq = store.footprints("https://a.example").expect("read")[0].seq;
    store.mark_read("https://a.example", seq).expect("marked");
    store.mark_read("https://a.example", 0).expect("marked");

    let later = scratch.store();
    assert!(later.unread().expect("read").is_empty());
    later
        .step(&footprint("https://a.example", 2000, "read_page"))
        .expect("kept");
    let unread = later.footprints("https://a.example").expect("read");
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].footprint.at_ms, 2000);
}

#[test]
fn footprints_older_than_the_retention_go_when_a_new_one_is_written() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let old = 1_000_000;
    store
        .step(&footprint("https://a.example", old, "read_page"))
        .expect("kept");
    store
        .step(&footprint(
            "https://b.example",
            old + KEPT_FOR_MS - 1,
            "read_page",
        ))
        .expect("kept");
    assert_eq!(store.unread().expect("read").len(), 2);

    store
        .step(&footprint(
            "https://c.example",
            old + KEPT_FOR_MS + 1,
            "read_page",
        ))
        .expect("kept");

    let origins: Vec<String> = store
        .unread()
        .expect("read")
        .into_iter()
        .map(|site| site.origin)
        .collect();
    assert_eq!(origins, ["https://b.example", "https://c.example"]);
}

#[test]
fn a_site_whose_footprints_all_aged_out_starts_fresh_when_it_is_visited_again() {
    let scratch = Scratch::new();
    let store = scratch.store();
    store
        .step(&footprint("https://a.example", 1000, "read_page"))
        .expect("kept");
    let seq = store.footprints("https://a.example").expect("read")[0].seq;
    store.mark_read("https://a.example", seq).expect("marked");
    store
        .step(&footprint(
            "https://b.example",
            1000 + KEPT_FOR_MS + 5,
            "read_page",
        ))
        .expect("kept");
    assert!(
        store
            .footprints("https://a.example")
            .expect("read")
            .is_empty()
    );

    store
        .step(&footprint(
            "https://a.example",
            1000 + KEPT_FOR_MS + 9,
            "read_page",
        ))
        .expect("kept");
    assert_eq!(
        store.footprints("https://a.example").expect("read").len(),
        1
    );
}

#[test]
fn a_store_from_before_footprints_gains_them_and_keeps_its_rows() {
    let scratch = Scratch::new();
    let path = scratch.home.pc();
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    let old = Connection::open(&path).expect("opened");
    old.execute_batch(
        "CREATE TABLE jobs (name TEXT PRIMARY KEY, held INTEGER NOT NULL);
         INSERT INTO jobs VALUES ('browser', 1);
         PRAGMA user_version = 2;",
    )
    .expect("written");
    drop(old);

    let store = scratch.store();
    store
        .step(&footprint("https://a.example", 1000, "read_page"))
        .expect("kept");
    assert_eq!(
        store.footprints("https://a.example").expect("read").len(),
        1
    );
    let held: i64 = Connection::open(&path)
        .expect("opened")
        .query_row("SELECT held FROM jobs WHERE name = 'browser'", [], |row| {
            row.get(0)
        })
        .expect("kept");
    assert_eq!(held, 1);
}

#[test]
fn a_store_from_before_trouble_kinds_starts_its_connector_states_over() {
    let scratch = Scratch::new();
    let path = scratch.home.pc();
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    let old = Connection::open(&path).expect("opened");
    old.execute_batch(
        "CREATE TABLE connector_states (
             relay TEXT NOT NULL,
             name TEXT NOT NULL,
             state TEXT NOT NULL,
             tools INTEGER,
             why TEXT,
             PRIMARY KEY (relay, name)
         );
         INSERT INTO connector_states VALUES ('daemon', 'notes', 'failed', NULL, 'answered 403');
         PRAGMA user_version = 1;",
    )
    .expect("written");
    drop(old);

    let store = scratch.store();
    assert!(store.connector_states().expect("read").is_empty());
    store
        .keep_connector_states(
            Relayer::Daemon,
            &[(String::from("notes"), State::Failed(Trouble::Refused(403)))],
        )
        .expect("kept");
    assert_eq!(
        store.connector_states().expect("read")["notes"],
        State::Failed(Trouble::Refused(403))
    );
}

#[test]
fn a_store_at_format_three_without_icons_gets_them() {
    let scratch = Scratch::new();
    let path = scratch.home.pc();
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    let old = Connection::open(&path).expect("opened");
    old.execute_batch(
        "CREATE TABLE connector_states (
             relay TEXT NOT NULL,
             name TEXT NOT NULL,
             state TEXT NOT NULL,
             tools INTEGER,
             status INTEGER,
             PRIMARY KEY (relay, name)
         );
         CREATE TABLE footprints (
             seq INTEGER PRIMARY KEY AUTOINCREMENT,
             origin TEXT NOT NULL,
             at_ms INTEGER NOT NULL,
             tool TEXT NOT NULL,
             input TEXT,
             ok INTEGER NOT NULL,
             result TEXT,
             skilled INTEGER NOT NULL
         );
         INSERT INTO footprints (origin, at_ms, tool, ok, skilled)
             VALUES ('https://a.example', 1000, 'read_page', 1, 0);
         PRAGMA user_version = 3;",
    )
    .expect("written");
    drop(old);

    let store = scratch.store();
    let connected = State::Connected {
        tools: 1,
        icon: Some(String::from("https://docs.example/icon.png")),
    };
    store
        .keep_connector_states(
            Relayer::Daemon,
            &[(String::from("docs"), connected.clone())],
        )
        .expect("kept");
    assert_eq!(store.connector_states().expect("read")["docs"], connected);
    assert_eq!(
        store.footprints("https://a.example").expect("read").len(),
        1
    );
}

#[test]
fn a_store_at_format_three_without_footprints_gets_them() {
    let scratch = Scratch::new();
    let path = scratch.home.pc();
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    let old = Connection::open(&path).expect("opened");
    old.execute_batch(
        "CREATE TABLE connector_states (
             relay TEXT NOT NULL,
             name TEXT NOT NULL,
             state TEXT NOT NULL,
             tools INTEGER,
             status INTEGER,
             icon TEXT,
             PRIMARY KEY (relay, name)
         );
         PRAGMA user_version = 3;",
    )
    .expect("written");
    drop(old);

    let store = scratch.store();
    store
        .step(&footprint("https://a.example", 1000, "read_page"))
        .expect("kept");
    assert_eq!(
        store.footprints("https://a.example").expect("read").len(),
        1
    );
}

#[test]
fn a_connector_icon_reads_back_as_kept() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let connected = State::Connected {
        tools: 2,
        icon: Some(String::from("https://docs.example/icon.png")),
    };
    store
        .keep_connector_states(
            Relayer::Daemon,
            &[(String::from("docs"), connected.clone())],
        )
        .expect("kept");

    assert_eq!(store.connector_states().expect("read")["docs"], connected);
}

#[test]
fn each_window_reads_back_where_it_was_left() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let chat = WindowPlace {
        x: -1200.5,
        y: 40.,
        width: 1024.,
        height: 700.25,
        maximized: false,
    };
    let settings = WindowPlace {
        maximized: true,
        ..chat
    };

    assert_eq!(store.window_place("chat").expect("read"), None);
    store.keep_window_place("chat", chat).expect("kept");
    store.keep_window_place("settings", settings).expect("kept");
    store
        .keep_window_place("chat", WindowPlace { x: 10., ..chat })
        .expect("kept");

    assert_eq!(
        store.window_place("chat").expect("read"),
        Some(WindowPlace { x: 10., ..chat })
    );
    assert_eq!(
        store.window_place("settings").expect("read"),
        Some(settings)
    );
    assert_eq!(
        scratch.store().window_place("onboarding").expect("read"),
        None
    );
}

#[test]
fn a_store_at_format_four_gains_window_places_and_keeps_its_rows() {
    let scratch = Scratch::new();
    let path = scratch.home.pc();
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    let old = Connection::open(&path).expect("opened");
    old.execute_batch(
        "CREATE TABLE jobs (name TEXT PRIMARY KEY, held INTEGER NOT NULL);
         INSERT INTO jobs VALUES ('browser', 1);
         PRAGMA user_version = 4;",
    )
    .expect("written");
    drop(old);

    let store = scratch.store();
    let place = WindowPlace {
        x: 0.,
        y: 0.,
        width: 900.,
        height: 600.,
        maximized: false,
    };
    store.keep_window_place("chat", place).expect("kept");
    assert_eq!(store.window_place("chat").expect("read"), Some(place));
    assert_eq!(store.job("browser").expect("read"), Some(true));
}

fn on_disk(path: &Path) -> Vec<u8> {
    let mut bytes = std::fs::read(path).unwrap_or_default();
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    bytes.extend(std::fs::read(PathBuf::from(log)).unwrap_or_default());
    bytes
}

#[test]
fn a_closed_invite_leaves_its_secret_in_neither_the_file_nor_its_log() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let secret = "invite-secret-7f3a9c41d2e8b6";
    store
        .put_invite(&Invite {
            secret: Secret::new(secret.to_owned()),
            until: 4_000_000_000,
        })
        .expect("kept");
    assert!(
        on_disk(&scratch.home.pc())
            .windows(secret.len())
            .any(|part| part == secret.as_bytes())
    );

    store.close_invite();

    assert!(
        !on_disk(&scratch.home.pc())
            .windows(secret.len())
            .any(|part| part == secret.as_bytes())
    );
}
