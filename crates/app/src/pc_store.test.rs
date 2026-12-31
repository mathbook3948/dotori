use dotori_connectors::peer::Invite;
use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::LinkState;
use dotori_connectors::peer::hub::Seen;
use dotori_connectors::peer::hub::SeenPeer;
use dotori_link::notice::Pusher;
use dotori_link::notice::Seat;
use dotori_mcp::browser::Copied;
use dotori_mcp::trail;
use dotori_mcp::trail::Footprint;
use dotori_mcp::trail::KEPT_FOR_MS;
use dotori_mcp::trail::Trail;
use serde_json::json;

use super::*;

struct Scratch {
    home: Home,
}

impl Scratch {
    fn new() -> Self {
        let home = Home {
            root: dotori_testing::place("pc-store"),
        };
        Self { home }
    }

    fn store(&self) -> PcStore {
        PcStore::new(&self.home)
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
fn a_pc_starts_at_login_until_the_owner_turns_it_off() {
    let scratch = Scratch::new();
    let store = scratch.store();

    assert!(store.starts_at_login().expect("read"));
    store.set_starts_at_login(false).expect("kept");
    assert!(!store.starts_at_login().expect("read"));
    store.set_starts_at_login(true).expect("kept");
    assert!(store.starts_at_login().expect("read"));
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
        name: Name::Daemon,
        port: 4242,
        secret: door::token().expect("random"),
    };
    let second = Door {
        port: 4343,
        secret: door::token().expect("random"),
        ..first.clone()
    };

    assert!(door::read(&store, Name::Daemon).is_err());
    store.open_door(&first).expect("opened");
    assert_eq!(door::read(&store, Name::Daemon).expect("read"), first);
    store.open_door(&second).expect("opened");
    store.close_door(&first).expect("closed");
    assert_eq!(door::read(&store, Name::Daemon).expect("read"), second);
    store.close_door(&second).expect("closed");
    assert!(store.door(Name::Daemon).expect("read").is_none());
}

#[test]
fn a_job_reads_back_as_the_daemon_set_it() {
    let scratch = Scratch::new();
    let store = scratch.store();

    assert_eq!(store.job("main").expect("read"), None);
    store.set_job("main", true).expect("set");
    store.set_job("linked", false).expect("set");

    assert_eq!(store.job("main").expect("read"), Some(true));
    assert_eq!(store.job("linked").expect("read"), Some(false));
}

fn copied(from: &Scratch) -> Scratch {
    let to = Scratch::new();
    std::fs::create_dir_all(&to.home.root).expect("made");
    for name in ["pc.sqlite3", "pc.sqlite3-wal", "pc.sqlite3-shm"] {
        let file = from.home.root.join(name);
        if file.exists() {
            std::fs::copy(&file, to.home.root.join(name)).expect("copied");
        }
    }
    to
}

#[test]
fn a_copy_of_the_store_without_this_pcs_key_is_a_new_pc_that_opened_no_site() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let here = store.identity().expect("made");
    store
        .saw("https://example.com", 5, trail::Seen::LoggedIn)
        .expect("kept");

    let copy_elsewhere = copied(&scratch);
    let there = copy_elsewhere.store();

    assert_ne!(there.identity().expect("made").public, here.public);
    assert_eq!(there.browsers_on("example.com").expect("read"), []);
    assert_eq!(store.identity().expect("read").public, here.public);
    assert_eq!(store.browsers_on("example.com").expect("read").len(), 1);
}

#[test]
fn the_store_does_not_hold_the_link_key_in_plain_text() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let written = store.identity().expect("made").written();
    store
        .with(|connection| connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())))
        .expect("checkpointed");

    let file = std::fs::read(scratch.home.root.join("pc.sqlite3")).expect("read");
    let holds = |text: &str| {
        file.windows(text.len())
            .any(|window| window == text.as_bytes())
    };

    assert!(holds("sealed"));
    assert!(!holds(&written.expose()[..16]));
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
        heard: 1_700_000_050,
        window: false,
    };

    let edited = store
        .edit_book(&mut |book| book.approve(peer.clone()))
        .expect("edited");
    assert_eq!(store.edit_book(&mut |_| false).expect("read"), None);
    store
        .edit_book(&mut |book| book.remove("cc"))
        .expect("edited");

    let book = store.book().expect("read");
    assert_eq!(edited.map(|book| book.peers), Some(vec![peer.clone()]));
    assert_eq!(book.peers, vec![peer]);
    assert_eq!(book.removed.iter().collect::<Vec<_>>(), ["cc"]);
}

#[test]
fn a_phone_in_the_book_reads_back_as_a_window_until_removed() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let phone = Peer {
        device: String::from("phone"),
        name: String::from("Phone"),
        public_key: String::from("dd"),
        address: None,
        since: 1_700_000_000,
        heard: 1_700_000_000,
        window: true,
    };

    store
        .edit_book(&mut |book| book.approve(phone.clone()))
        .expect("edited");

    assert_eq!(store.book().expect("read").peers, vec![phone]);
    store
        .edit_book(&mut |book| book.remove("dd"))
        .expect("edited");
    let kept = scratch.store();
    assert!(kept.book().expect("read").peers.is_empty());
    assert_eq!(kept.kept("window:dd").expect("read"), None);
}

#[test]
fn a_removed_phone_leaves_no_push_seat_and_cannot_keep_one_again() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let seat = || Seat {
        address: Secret::new(String::from("ExponentPushToken[dd]")),
        seal: Secret::new(String::from("seal")),
        pusher: Pusher::Apple,
    };
    store.keep_seat("dd", Some(&seat())).expect("kept");
    store.keep_seat("ee", Some(&seat())).expect("kept");

    store
        .edit_book(&mut |book| book.remove("dd"))
        .expect("edited");
    store.keep_seat("dd", Some(&seat())).expect("asked");

    let phones: Vec<String> = store
        .seats()
        .expect("read")
        .into_iter()
        .map(|(phone, _)| phone)
        .collect();
    assert_eq!(phones, ["ee"]);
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
            state: LinkState::OtherVersion,
            at: 1_700_000_000,
            via: None,
        },
    );
    seen.peers.insert(
        String::from("cc"),
        SeenPeer {
            state: LinkState::Linked,
            at: 1_700_000_100,
            via: Some(String::from("bb")),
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

fn moved(at_ms: i64, why: Option<&str>) -> Moved {
    Moved {
        job: String::from("browser"),
        at_ms,
        was: Some(Mover {
            public_key: String::from("aa"),
            name: String::from("Desk"),
        }),
        now: None,
        why: why.map(str::to_owned),
    }
}

fn moves_kept(store: &PcStore) -> Vec<(i64, Option<String>, Option<String>)> {
    store
        .with(|connection| {
            connection
                .prepare("SELECT at_ms, was_name, why FROM job_moves WHERE job = 'browser' AND now IS NULL ORDER BY seq")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect()
        })
        .expect("read")
}

#[test]
fn a_move_of_a_job_is_kept_with_its_time_its_pcs_and_its_reason() {
    let scratch = Scratch::new();
    let store = scratch.store();

    store
        .keep_move(&moved(1_000, Some("stopped")))
        .expect("kept");

    assert_eq!(
        moves_kept(&store),
        [(
            1_000,
            Some(String::from("Desk")),
            Some(String::from("stopped"))
        )]
    );
}

#[test]
fn moves_older_than_the_time_they_are_kept_for_are_forgotten() {
    let scratch = Scratch::new();
    let store = scratch.store();
    store.keep_move(&moved(1_000, None)).expect("kept");
    store.keep_move(&moved(2_000, None)).expect("kept");

    store
        .keep_move(&moved(1_500 + moves::KEPT_FOR_MS, Some("silent")))
        .expect("kept");

    let times: Vec<i64> = moves_kept(&store).into_iter().map(|kept| kept.0).collect();
    assert_eq!(times, [2_000, 1_500 + moves::KEPT_FOR_MS]);
}

#[test]
fn only_the_last_moves_are_kept_however_fast_they_come() {
    let scratch = Scratch::new();
    let store = scratch.store();

    store
        .with(|connection| {
            connection.execute(
                "WITH RECURSIVE counted(n) AS (SELECT 0 UNION ALL SELECT n + 1 FROM counted WHERE n + 1 < ?1) \
                 INSERT INTO job_moves (job, at_ms, was, was_name) SELECT 'browser', n, 'k', 'Desk' FROM counted",
                [moves::KEPT_AT_MOST],
            )
        })
        .expect("filled");

    for at_ms in moves::KEPT_AT_MOST..moves::KEPT_AT_MOST + 3 {
        store.keep_move(&moved(at_ms, None)).expect("kept");
    }

    let times: Vec<i64> = moves_kept(&store).into_iter().map(|kept| kept.0).collect();
    assert_eq!(
        times.len(),
        usize::try_from(moves::KEPT_AT_MOST).expect("fits")
    );
    assert_eq!(times.first(), Some(&3));
}

#[test]
fn a_store_from_before_moves_were_kept_takes_them_once_opened() {
    let scratch = Scratch::new();
    let old = std::fs::read_to_string(formats().join("2.sql")).expect("format 2");
    std::fs::create_dir_all(&scratch.home.root).expect("made");
    let made = Connection::open(scratch.home.pc()).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute_batch(
        "INSERT INTO jobs (name, held) VALUES ('browser', 1); PRAGMA user_version = 2;",
    )
    .expect("filled");
    drop(made);

    let store = scratch.store();

    assert_eq!(store.job("refresh").expect("read"), Some(true));
    store.keep_move(&moved(1_000, Some("slept"))).expect("kept");
    assert_eq!(moves_kept(&store).len(), 1);
}

fn formats() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/pc_store")
}

#[test]
fn every_older_format_moves_to_this_one() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let sealing = store.new_seal().expect("a key");

    store
        .with_steps(Some(&sealing), |steps| {
            versioned::frozen(&formats(), SCHEMA, steps)
        })
        .expect("every format moves");
}

fn store_in_format_1(scratch: &Scratch, identity: &str) {
    let old = std::fs::read_to_string(formats().join("1.sql")).expect("format 1");
    std::fs::create_dir_all(&scratch.home.root).expect("made");
    let made = Connection::open(scratch.home.pc()).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute_batch(&format!(
        "INSERT INTO kept (key, value) VALUES ('device', 'pc-old'), ('peer_key', '{identity}'), \
         ('first_run', 'done'); \
         INSERT INTO peers (key, device, name, address, since_ms) \
         VALUES ('bb', 'pc-b', 'Laptop', '100.64.0.2:47820', 1700000000000); \
         INSERT INTO removed_peers (key, removed_ms) VALUES ('cc', 1700000100000); \
         INSERT INTO logins (side, made_ms, cookies) \
         VALUES ('ours', 10, '[{{\"name\":\"sid\",\"value\":\"ours-session-5d1e70\"}}]'), \
         ('theirs', 20, '[{{\"name\":\"sid\",\"value\":\"theirs-session-c4a2b9\"}}]'); \
         PRAGMA user_version = 1;"
    ))
    .expect("filled");
}

#[test]
fn a_store_an_older_dotori_wrote_keeps_this_pc_and_its_logins_sealed() {
    let scratch = Scratch::new();
    let identity = Identity::generate().expect("made");
    let written = identity.written();
    store_in_format_1(&scratch, written.expose());

    let store = scratch.store();
    assert_eq!(store.device().expect("read"), "pc-old");
    assert_eq!(store.identity().expect("read").public, identity.public);
    assert_eq!(store.first_run().expect("read").as_deref(), Some("done"));
    let book = store.book().expect("read");
    assert_eq!(
        book.peers
            .iter()
            .map(|peer| (peer.public_key.as_str(), peer.since, peer.heard))
            .collect::<Vec<_>>(),
        [("bb", 1_700_000_000, 1_700_000_000)]
    );
    assert_eq!(book.removed.iter().collect::<Vec<_>>(), ["cc"]);
    assert!(store.are_copies(), "another PC's logins were newer");
    store
        .with(|connection| connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())))
        .expect("checkpointed");

    let file = on_disk(&scratch.home.pc());
    let holds = |text: &str| {
        file.windows(text.len())
            .any(|window| window == text.as_bytes())
    };
    assert!(!holds(&written.expose()[..16]));
    assert!(!holds("ours-session-5d1e70"));
    assert!(!holds("theirs-session-c4a2b9"));
}

#[test]
fn a_store_an_older_dotori_left_with_nothing_to_seal_moves_without_a_key() {
    let scratch = Scratch::new();
    let old = std::fs::read_to_string(formats().join("1.sql")).expect("format 1");
    std::fs::create_dir_all(&scratch.home.root).expect("made");
    let made = Connection::open(scratch.home.pc()).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute_batch(
        "INSERT INTO kept (key, value) VALUES ('device', 'pc-old'), ('first_run', 'done'); \
         PRAGMA user_version = 1;",
    )
    .expect("filled");
    drop(made);

    let store = scratch.store();

    assert_eq!(store.device().expect("read"), "pc-old");
    assert_eq!(store.first_run().expect("read").as_deref(), Some("done"));
    assert!(
        !scratch.home.pc_key().exists(),
        "a key was made for a store with nothing to seal"
    );
}

#[test]
fn a_push_seat_from_format_2_stays_until_its_phone_says_another() {
    let scratch = Scratch::new();
    let old = std::fs::read_to_string(formats().join("2.sql")).expect("format 2");
    std::fs::create_dir_all(&scratch.home.root).expect("made");
    let made = Connection::open(scratch.home.pc()).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute_batch(
        "INSERT INTO push_seats (phone, address, seal, pusher) \
         VALUES ('dd', 'ExponentPushToken[dd]', 'seal', 'google'); \
         PRAGMA user_version = 2;",
    )
    .expect("filled");
    drop(made);
    let store = scratch.store();
    let seat = |address: &str| Seat {
        address: Secret::from(address),
        seal: Secret::from("seal"),
        pusher: Pusher::Google,
    };
    let kept = || store.kept_seats().expect("read");
    let old = KeptSeat {
        phone: String::from("dd"),
        said_ms: 0,
        push: Some(seat("ExponentPushToken[dd]")),
    };

    assert_eq!(kept(), std::slice::from_ref(&old));
    let said = store
        .keep_seat("dd", Some(&seat("new")))
        .expect("kept")
        .expect("said");
    store.take_seats(&[old]).expect("taken");
    assert_eq!(kept(), std::slice::from_ref(&said));
    let off = KeptSeat {
        said_ms: said.said_ms + 1_000_000,
        push: None,
        ..said
    };
    store.take_seats(std::slice::from_ref(&off)).expect("taken");
    assert_eq!(kept(), std::slice::from_ref(&off));
    assert!(store.seats().expect("read").is_empty());
    let again = store.keep_seat("dd", Some(&seat("new"))).expect("kept");
    assert!(again.expect("said").said_ms > off.said_ms);
}

#[test]
fn a_store_that_cannot_be_moved_is_left_as_it_was() {
    let scratch = Scratch::new();
    let identity = Identity::generate().expect("made");
    store_in_format_1(&scratch, identity.written().expose());
    std::fs::create_dir_all(scratch.home.pc_key()).expect("a folder where the key goes");
    let before = |path: &Path| {
        let connection = Connection::open(path).expect("opened");
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .expect("read");
        let key: String = connection
            .query_row("SELECT value FROM kept WHERE key = 'peer_key'", [], |row| {
                row.get(0)
            })
            .expect("read");
        (version, key)
    };

    assert!(scratch.store().identity().is_err());

    assert_eq!(
        before(&scratch.home.pc()),
        (1, identity.written().expose().clone())
    );
    std::fs::remove_dir(scratch.home.pc_key()).expect("removed");
    assert_eq!(
        scratch.store().identity().expect("moved").public,
        identity.public
    );
}

fn in_format_4(ours_ms: i64, theirs_ms: i64, ours: &serde_json::Value) -> (Scratch, PcStore) {
    let scratch = Scratch::new();
    let store = scratch.store();
    let key = store.seal_key().expect("a key");
    let sealed = keychain::seal(&key, "logins ours", ours.to_string().as_bytes()).expect("sealed");
    let old = std::fs::read_to_string(formats().join("4.sql")).expect("format 4");
    store
        .with(|connection| {
            connection.execute_batch("DROP TABLE site_browsers;")?;
            connection.execute_batch(&old)?;
            connection.execute(
                "INSERT INTO logins (side, made_ms, sealed) \
                 VALUES ('ours', ?1, ?2), ('theirs', ?3, x'00')",
                rusqlite::params![ours_ms, sealed, theirs_ms],
            )?;
            connection.execute_batch(
                "INSERT INTO jobs (name, held) VALUES ('browser', 1), ('linked', 1); \
                 PRAGMA user_version = 4;",
            )
        })
        .expect("written");
    let moved = copied(&scratch);
    std::fs::create_dir_all(moved.home.pc_key().parent().expect("a folder")).expect("made");
    std::fs::copy(scratch.home.pc_key(), moved.home.pc_key()).expect("copied");
    let store = moved.store();
    (moved, store)
}

#[test]
fn the_pc_that_had_the_shared_browser_goes_on_with_its_sites() {
    let cookies = json!({
        "cookies": [
            { "name": "sid", "value": "a", "domain": ".example.com" },
            { "name": "sid", "value": "b", "domain": "mail.example.com" },
            { "name": "sid", "value": "c", "domain": "wiki" },
        ],
        "stayed": [],
    });
    let (_scratch, store) = in_format_4(20, 10, &cookies);

    store.take_over_shared_browser().expect("taken over");

    assert!(!store.are_copies());
    let sites = store.sites_here(i64::MIN).expect("read");
    assert_eq!(
        sites
            .iter()
            .map(|visited| (
                visited.site.as_str(),
                visited.opened_ms,
                visited.logged_in_ms
            ))
            .collect::<Vec<_>>(),
        [("example.com", 20, None), ("wiki", 20, None)]
    );
    assert_eq!(store.sealed("logins ours").expect("read"), None);
    assert_eq!(store.job("refresh").expect("read"), Some(true));
    assert_eq!(store.job("linked").expect("read"), None);
    store.take_over_shared_browser().expect("nothing left");
}

#[test]
fn a_pc_with_a_copy_of_the_shared_browsers_logins_clears_it_once() {
    let (_scratch, store) = in_format_4(10, 20, &json!([]));

    store
        .take_over_shared_browser()
        .expect("nothing to take over");

    assert!(store.are_copies());
    assert_eq!(store.sites_here(i64::MIN).expect("read"), []);
    store.cleared().expect("cleared");
    assert!(!store.are_copies());
}

#[test]
fn a_site_is_known_by_the_pcs_whose_browsers_were_on_it() {
    let scratch = Scratch::new();
    let store = scratch.store();
    let saw = |address: &str, at_ms: i64, seen: trail::Seen| {
        store.saw(address, at_ms, seen).expect("kept");
    };
    saw("https://mail.example.com/in", 10, trail::Seen::Open);
    saw("https://mail.example.com", 5, trail::Seen::Open);
    saw("https://mail.example.com", 12, trail::Seen::Shut);
    saw("http://login.example.org:8080", 30, trail::Seen::LoggedIn);
    saw("about:blank", 30, trail::Seen::Open);
    let told: Vec<Visited> = serde_json::from_value(json!([
        { "site": "example.com", "opened_ms": 7, "logged_in_ms": 7 },
        { "site": "example.com", "opened_ms": 9, "logged_in_ms": null },
    ]))
    .expect("as a PC on 0.1.18 tells it");
    store.keep_sites_of("bb", &told).expect("kept");
    let on = |pc: Option<&str>, host: &str, opened_ms, logged_in_ms, shut_ms| sites::On {
        pc: pc.map(str::to_owned),
        host: host.to_owned(),
        opened_ms,
        logged_in_ms,
        shut_ms,
    };

    assert_eq!(
        store.browsers_on("example.com").expect("read"),
        [
            on(None, "mail.example.com", 10, None, Some(12)),
            on(Some("bb"), "", 9, Some(7), None)
        ]
    );
    assert_eq!(
        store.browsers_on("example.org").expect("read"),
        [on(None, "login.example.org", 0, Some(30), None)]
    );
    assert_eq!(store.sites_here(11).expect("read").len(), 2);
    assert_eq!(store.sites_here(13).expect("read").len(), 1);
    let shut = |since_ms| {
        store
            .shut_here("example.com", "mail.example.com", since_ms)
            .expect("read")
    };
    assert_eq!((shut(12), shut(13)), (Some(12), None));
    assert!(store.keep_sites_of("", &told).is_err());
}

#[test]
fn the_sites_a_store_in_format_5_knew_stay_known_as_whole_sites() {
    let scratch = Scratch::new();
    let old = std::fs::read_to_string(formats().join("5.sql")).expect("format 5");
    std::fs::create_dir_all(&scratch.home.root).expect("made");
    let made = Connection::open(scratch.home.pc()).expect("made");
    made.execute_batch(&old).expect("schema");
    made.execute_batch(
        "INSERT INTO site_browsers (site, pc, opened_ms, logged_in_ms) \
         VALUES ('example.com', '', 5, 4), ('example.com', 'bb', 7, NULL); \
         PRAGMA user_version = 5;",
    )
    .expect("filled");
    drop(made);

    let known = scratch.store().browsers_on("example.com").expect("read");

    assert_eq!(
        known
            .iter()
            .map(|on| (
                on.pc.as_deref(),
                on.host.as_str(),
                on.opened_ms,
                on.logged_in_ms
            ))
            .collect::<Vec<_>>(),
        [(None, "", 5, Some(4)), (Some("bb"), "", 7, None)]
    );
}
