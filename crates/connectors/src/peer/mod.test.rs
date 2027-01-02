use super::*;

fn peer(key: &str, since: u64) -> Peer {
    Peer {
        device: format!("pc-{key}"),
        name: String::new(),
        public_key: key.to_owned(),
        address: None,
        since,
        heard: since,
        window: false,
    }
}

fn hello(device: &str, address: Option<&str>) -> wire::Hello {
    wire::Hello {
        device: device.to_owned(),
        name: String::new(),
        address: address.map(str::to_owned),
        window: false,
        generation: None,
    }
}

#[test]
fn a_removed_key_is_never_approved_again_however_late_the_approval() {
    let mut book = Book::default();
    assert!(book.approve(peer("a", 10)));
    assert!(book.remove("a"));
    assert!(!book.remove("a"));

    assert!(!book.approve(peer("a", u64::MAX)));
    assert!(book.find("a").is_none());
}

#[test]
fn merging_books_spreads_approvals_and_removals_but_not_ones_own_key() {
    let mut here = Book::default();
    here.approve(peer("b", 1));
    let mut there = Book::default();
    there.approve(peer("me", 1));
    there.approve(peer("c", 2));
    there.remove("b");

    assert!(here.merge(&there, "me", "there", 100));
    assert!(!here.merge(&there, "me", "there", 100));

    let keys: Vec<&str> = here
        .peers
        .iter()
        .map(|peer| peer.public_key.as_str())
        .collect();
    assert_eq!(keys, ["c"]);
    assert!(here.removed.contains("b"));
}

#[test]
fn what_a_pc_says_about_itself_in_its_book_is_not_taken() {
    let mut here = Book::default();
    let mut there = Book::default();
    there.approve(peer("there", 5));

    assert!(!here.merge(&there, "me", "there", 100));
    assert!(here.find("there").is_none());
}

#[test]
fn a_removed_pc_cannot_undo_its_removal_through_a_pc_that_had_not_heard_of_it() {
    let mut a = Book::default();
    let mut b = Book::default();
    a.approve(peer("b", 1));
    a.approve(peer("r", 1));
    b.approve(peer("a", 1));
    b.approve(peer("r", 1));
    a.remove("r");

    b.moved("r", &hello("pc-r-renamed", Some("10.0.0.9:1")));
    let mut r = Book::default();
    r.approve(peer("r", u64::MAX));
    r.approve(peer("a", 1));
    b.merge(&r, "b", "r", 1_000);
    a.merge(&b, "a", "b", 1_000);
    b.merge(&a, "b", "a", 1_000);

    assert!(a.find("r").is_none());
    assert!(b.find("r").is_none());
}

#[test]
fn a_moved_pc_keeps_its_last_known_address_when_it_names_none() {
    let mut book = Book::default();
    book.approve(Peer {
        address: Some(String::from("10.0.0.1:1")),
        ..peer("a", 1)
    });
    assert!(!book.moved("a", &hello("pc-a", None)));
    assert!(book.moved("a", &hello("pc-a", Some("10.0.0.2:1"))));
    assert_eq!(
        book.find("a").and_then(|peer| peer.address.as_deref()),
        Some("10.0.0.2:1")
    );
}

#[test]
fn a_moved_pc_keeps_when_it_joined_and_its_new_address_spreads() {
    let mut here = Book::default();
    here.approve(Peer {
        address: Some(String::from("10.0.0.1:1")),
        ..peer("a", 1)
    });
    let mut there = here.clone();

    there.moved("a", &hello("pc-a", Some("10.0.0.2:1")));
    assert_eq!(there.find("a").map(|peer| peer.since), Some(1));
    assert!(here.merge(&there, "me", "there", now()));

    assert_eq!(
        here.find("a").and_then(|peer| peer.address.as_deref()),
        Some("10.0.0.2:1")
    );
}

#[test]
fn an_invite_is_good_only_until_its_time() {
    let (invite, secret) = Invite::new(100).expect("made");

    assert_eq!(invite.open(99), Some(secret));
    assert_eq!(invite.open(100), None);
}

#[test]
fn an_older_word_about_a_known_pc_does_not_change_it() {
    let mut book = Book::default();
    book.approve(Peer {
        address: Some(String::from("new:1")),
        ..peer("a", 5)
    });
    assert!(!book.approve(Peer {
        address: Some(String::from("old:1")),
        ..peer("a", 5)
    }));
    assert_eq!(
        book.find("a").and_then(|peer| peer.address.as_deref()),
        Some("new:1")
    );
}

#[test]
fn an_invite_keeps_its_secret_out_of_debug_output() {
    let invite = Invite {
        secret: Secret::new(String::from("0badc0ffee0badc0ffee0badc0ffee00")),
        until: 100,
    };
    assert!(!format!("{invite:?}").contains("0badc0ffee"));
}

#[derive(Clone, Debug)]
enum Event {
    Invite { at: usize, key: usize },
    Remove { at: usize, key: usize },
    Merge { into: usize, from: usize },
    Moved { at: usize, key: usize, later: u64 },
}

const OWN: [&str; 3] = ["pc-0", "pc-1", "pc-2"];

const KEYS: [&str; 5] = ["pc-0", "pc-1", "pc-2", "x", "y"];

fn event() -> impl proptest::strategy::Strategy<Value = Event> {
    use proptest::prelude::*;
    prop_oneof![
        (0..3_usize, 0..KEYS.len()).prop_map(|(at, key)| Event::Invite { at, key }),
        (0..3_usize, 0..KEYS.len()).prop_map(|(at, key)| Event::Remove { at, key }),
        (0..3_usize, 0..3_usize).prop_map(|(into, from)| Event::Merge { into, from }),
        (0..3_usize, 0..KEYS.len(), 0..u64::MAX).prop_map(|(at, key, later)| Event::Moved {
            at,
            key,
            later
        }),
    ]
}

fn merge_all(books: &mut [Book; 3]) {
    for _ in 0..2 {
        for into in 0..3 {
            for from in 0..3 {
                if into != from {
                    let other = books[from].clone();
                    books[into].merge(&other, OWN[into], OWN[from], 100);
                }
            }
        }
    }
}

proptest::proptest! {
    #[test]
    fn once_any_book_removed_a_key_and_all_merged_it_is_approved_nowhere(
        events in proptest::collection::vec(event(), 0..60),
    ) {
        let mut books: [Book; 3] = Default::default();
        for event in events {
            match event {
                Event::Invite { at, key } if KEYS[key] != OWN[at] => {
                    books[at].approve(peer(KEYS[key], 1));
                }
                Event::Invite { .. } => {}
                Event::Remove { at, key } => {
                    books[at].remove(KEYS[key]);
                }
                Event::Merge { into, from } if into != from => {
                    let other = books[from].clone();
                    books[into].merge(&other, OWN[into], OWN[from], 100);
                }
                Event::Merge { .. } => {}
                Event::Moved { at, key, later } => {
                    books[at].moved(
                        KEYS[key],
                        &hello(&format!("moved-{later}"), Some(&format!("10.0.0.1:{later}"))),
                    );
                }
            }
        }
        merge_all(&mut books);

        let removed: BTreeSet<String> = books
            .iter()
            .flat_map(|book| book.removed.iter().cloned())
            .collect();
        for book in &books {
            proptest::prop_assert_eq!(&book.removed, &removed);
            for key in &removed {
                proptest::prop_assert!(book.find(key).is_none(), "{key} is still approved");
            }
        }
    }
}
