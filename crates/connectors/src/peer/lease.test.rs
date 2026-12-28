use super::*;

fn later(moment: Moment, by: Duration) -> Moment {
    Moment {
        steady: moment.steady + by,
        wall: moment.wall + by,
    }
}

fn slept(moment: Moment, by: Duration) -> Moment {
    Moment {
        steady: moment.steady,
        wall: moment.wall + by,
    }
}

#[test]
fn a_pc_alone_claims_at_once_and_holds_while_it_renews() {
    let start = Moment::now();
    let mut book = Book::new("a", start);

    assert_eq!(book.claim("main", start, true), Some(1));
    assert!(book.holds("main"));
    assert_eq!(book.claim("main", start, true), None);
    let soon = later(start, RENEW);
    book.renewed("main", soon);
    assert!(book.lapse(later(soon, RENEW)).is_empty());
    assert!(book.holds("main"));
}

#[test]
fn a_pc_waits_to_hear_from_the_others_before_claiming() {
    let start = Moment::now();
    let mut book = Book::new("a", start);

    assert_eq!(book.claim("main", later(start, RENEW), false), None);
    book.heard("main", "b", 3, false, later(start, RENEW));
    assert_eq!(book.claim("main", later(start, TTL), false), None);
    assert_eq!(book.holder("main", later(start, TTL)), Some("b"));
    let quiet = later(start, RENEW + TTL);
    assert_eq!(book.holder("main", quiet), None);
    assert_eq!(book.claim("main", quiet, false), Some(4));
}

#[test]
fn a_holder_that_slept_past_its_lease_lets_go() {
    let start = Moment::now();
    let mut book = Book::new("a", start);
    book.claim("main", start, true);

    let lapsed = book.lapse(slept(start, TTL + RENEW));

    assert_eq!(lapsed, ["main"]);
    assert!(!book.holds("main"));
    let woke = slept(start, TTL + RENEW);
    assert_eq!(
        book.claim("main", woke, false),
        None,
        "it waits to hear the others again"
    );
    assert_eq!(book.claim("main", woke, true), Some(2));
}

#[test]
fn a_pc_that_slept_waits_as_if_it_just_started() {
    let start = Moment::now();
    let mut book = Book::new("b", start);
    book.heard("main", "a", 1, true, start);
    assert!(!book.woke(later(start, RENEW)));

    let woke = slept(start, TTL + RENEW);
    assert!(book.woke(woke));

    assert_eq!(book.holder("main", woke), None);
    assert_eq!(book.claim("main", woke, false), None);
    assert!(!book.woke(later(woke, RENEW)));
    assert_eq!(book.claim("main", later(woke, TTL), false), Some(2));
}

#[test]
fn a_claim_after_a_sleep_names_the_time_this_pc_heard_no_one() {
    let start = Moment::now();
    let mut book = Book::new("b", start);
    book.heard("main", "a", 1, true, start);
    assert_eq!(book.gap("main"), None, "another pc holds it");

    let woke = slept(start, TTL * 3);
    book.woke(woke);
    let claimed = later(woke, TTL);
    assert_eq!(book.claim("main", claimed, false), Some(2));

    let gap = book.gap("main").expect("claimed");
    assert_eq!(gap.holder.as_deref(), Some("a"));
    assert!(gap.covers(later(start, TTL).wall(), Duration::ZERO));
    assert!(
        !gap.covers(start.wall(), Duration::ZERO),
        "a was heard then"
    );
    assert!(gap.covers(start.wall(), RENEW), "a may do it after that");
    assert!(!gap.covers(later(claimed, RENEW).wall(), Duration::ZERO));
}

#[test]
fn a_job_let_go_leaves_no_time_unheard() {
    let start = Moment::now();
    let mut book = Book::new("b", start);
    book.heard("main", "a", 1, true, start);

    let let_go = later(start, RENEW);
    book.released("main", 1, let_go);
    book.claim("main", let_go, true);

    let gap = book.gap("main").expect("claimed");
    assert!(!gap.covers(later(start, RENEW / 2).wall(), Duration::ZERO));
    assert!(!gap.covers(let_go.wall(), Duration::ZERO));
}

#[test]
fn a_holder_that_slept_knows_only_that_it_held_the_job_before() {
    let start = Moment::now();
    let mut book = Book::new("a", start);
    book.claim("main", start, true);
    book.renewed("main", start);

    let woke = slept(start, TTL * 3);
    book.lapse(woke);
    book.claim("main", woke, true);

    let gap = book.gap("main").expect("claimed");
    assert_eq!(gap.holder, None);
    assert!(gap.covers(later(start, TTL).wall(), Duration::ZERO));
}

#[test]
fn between_two_holders_the_higher_term_and_then_the_smaller_key_wins() {
    let start = Moment::now();
    let mut b = Book::new("b", start);
    b.claim("main", start, true);

    b.heard("main", "a", 1, false, start);
    assert_eq!(b.holder("main", start), Some("a"));
    assert!(!b.holds("main"));

    let mut a = Book::new("a", start);
    a.claim("main", start, true);
    a.heard("main", "b", 1, false, start);
    assert!(a.holds("main"));
    a.heard("main", "c", 2, false, start);
    assert_eq!(a.holder("main", start), Some("c"));
}

#[test]
fn a_released_job_is_free_at_once_and_old_news_cannot_bring_it_back() {
    let start = Moment::now();
    let mut book = Book::new("b", start);
    book.heard("main", "a", 5, false, start);

    book.released("main", 5, start);
    book.heard("main", "a", 5, false, start);

    assert_eq!(book.holder("main", start), None);
    assert_eq!(book.claim("main", later(start, TTL), false), Some(6));
}

#[test]
fn a_pc_that_started_again_claims_past_the_term_another_pc_saw_it_let_go() {
    let start = Moment::now();
    let mut other = Book::new("z", start);
    other.heard("main", "h", 3, true, start);
    other.released("main", 3, start);
    let mut again = Book::new("h", start);
    let first = again.claim("main", start, true).expect("claimed");
    other.heard("main", "h", first, false, start);
    assert!(!other.agrees("main", "h", first));

    let after = other.let_go_after("main", first).expect("too old");
    again.released("main", after, start);
    let second = again.claim("main", start, true).expect("claimed again");
    other.heard("main", "h", second, false, start);

    assert_eq!((first, after, second), (1, 3, 4));
    assert!(other.agrees("main", "h", second));
    assert_eq!(other.let_go_after("main", second), None);
}

fn keys(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| (*key).to_owned()).collect()
}

#[test]
fn a_pc_with_no_linked_pc_confirms_its_claim_at_once() {
    let start = Moment::now();
    let mut book = Book::new("a", start);
    book.claim("main", start, true);

    assert!(book.confirmed("main", &keys(&[])));
    assert_eq!(
        book.settled_holder("main", start, &keys(&[])).as_deref(),
        Some("a")
    );
}

#[test]
fn of_two_linked_pcs_that_claim_before_hearing_each_other_only_the_winner_is_confirmed() {
    let start = Moment::now();
    let mut a = Book::new("a", start);
    let mut b = Book::new("b", start);
    let a_term = a.claim("main", start, true).expect("a claims");
    let b_term = b.claim("main", start, true).expect("b claims");
    assert!(!a.confirmed("main", &keys(&["b"])));
    assert!(!b.confirmed("main", &keys(&["a"])));
    assert_eq!(b.settled_holder("main", start, &keys(&["a"])), None);

    a.heard("main", "b", b_term, false, start);
    b.heard("main", "a", a_term, false, start);
    assert!(!a.agrees("main", "b", b_term));
    assert!(b.agrees("main", "a", a_term));
    assert!(a.agreed("main", "b", a_term, &keys(&["b"])));

    assert!(a.confirmed("main", &keys(&["b"])));
    assert!(!b.confirmed("main", &keys(&["a"])));
    assert_eq!(
        b.settled_holder("main", start, &keys(&["a"])),
        None,
        "b changes over once a says its claim is confirmed"
    );
    b.heard("main", "a", a_term, true, start);
    assert_eq!(
        b.settled_holder("main", start, &keys(&["a"])).as_deref(),
        Some("a")
    );
}

#[test]
fn a_confirmed_claim_stays_confirmed_when_another_pc_links() {
    let start = Moment::now();
    let mut a = Book::new("a", start);
    let term = a.claim("main", start, true).expect("claims");
    assert!(a.agreed("main", "b", term, &keys(&["b"])));
    assert!(a.confirmed("main", &keys(&["b"])));
    assert!(
        !a.agreed("main", "b", term, &keys(&["b"])),
        "a later agreement confirms nothing new"
    );

    a.renewed("main", later(start, RENEW));
    assert!(a.confirmed("main", &keys(&["b", "c"])));
}

#[test]
fn an_agreement_to_an_older_term_does_not_confirm_a_newer_claim() {
    let start = Moment::now();
    let mut a = Book::new("a", start);
    let first = a.claim("main", start, true).expect("claims");
    a.released("main", first, start);
    a.claim("main", start, true).expect("claims again");

    assert!(!a.agreed("main", "b", first, &keys(&["b"])));

    assert!(!a.confirmed("main", &keys(&["b"])));
}

mod linked {
    use std::path::PathBuf;

    use tokio::sync::mpsc;

    use super::*;
    use crate::peer::hub::HubConfig;
    use crate::peer::hub::KeptInMemory;
    use crate::peer::hub::join;
    use crate::peer::now;
    use dotori_link::Code;
    use dotori_link::Identity;
    use dotori_link::wire::Hello;

    fn pace() -> Pace {
        Pace {
            renew: Duration::from_millis(500),
            ttl: Duration::from_secs(10),
        }
    }

    fn config(name: &str, listen: bool) -> (PathBuf, HubConfig) {
        let folder =
            std::env::temp_dir().join(format!("dotori-lease-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("folder");
        let config = HubConfig {
            identity: Identity::generate().expect("key"),
            device: name.to_owned(),
            name: name.to_owned(),
            address: None,
            listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
            keep: Arc::new(KeptInMemory::default()),
        };
        (folder, config)
    }

    type Hearing = Arc<Mutex<Arc<Keeper>>>;

    fn hear_all(keeper: Arc<Keeper>, heard: mpsc::UnboundedReceiver<Heard>) {
        hear_counting(keeper, heard, Arc::default());
    }

    fn hear_counting(
        keeper: Arc<Keeper>,
        mut heard: mpsc::UnboundedReceiver<Heard>,
        count: Arc<std::sync::atomic::AtomicUsize>,
    ) -> Hearing {
        let hearing = Arc::new(Mutex::new(keeper));
        let now = Arc::clone(&hearing);
        tokio::spawn(async move {
            while let Some(heard) = heard.recv().await {
                count.fetch_add(1, Ordering::SeqCst);
                let keeper = Arc::clone(&now.lock().expect("unpoisoned"));
                keeper.hear(&heard);
            }
        });
        hearing
    }

    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..300 {
            if done() {
                return;
            }
            time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what} did not happen in time");
    }

    struct Pair {
        folders: [PathBuf; 2],
        a: Arc<Keeper>,
        b: Arc<Keeper>,
        b_hears: Hearing,
        heard_by_b: Arc<std::sync::atomic::AtomicUsize>,
    }

    async fn pair(name: &str) -> Pair {
        let (a_folder, a) = config(&format!("{name}-a"), true);
        let (b_folder, b) = config(&format!("{name}-b"), false);
        let (a_hub, a_heard) = Hub::start(a.clone()).await.expect("a started");
        let a_keeper = Keeper::start_paced(
            Arc::clone(&a_hub),
            a_hub.own().to_owned(),
            &["main"],
            pace(),
        );
        hear_all(Arc::clone(&a_keeper), a_heard);
        until("a holds the job alone", || a_keeper.holds("main")).await;

        let secret = a.keep.open_invite(now() + 600).expect("invite");
        let code = Code {
            public_key: a.identity.public,
            secret,
            addresses: Vec::new(),
        };
        let hello = Hello {
            device: String::from("b"),
            name: String::from("b"),
            address: None,
            window: false,
        };
        let address = a_hub.listening().expect("listening").to_string();
        join(
            &b.identity,
            &hello,
            &code,
            std::slice::from_ref(&address),
            b.keep.as_ref(),
        )
        .await
        .expect("joined");
        let (b_hub, b_heard) = Hub::start(b.clone()).await.expect("b started");
        let b_keeper = Keeper::start_paced(
            Arc::clone(&b_hub),
            b_hub.own().to_owned(),
            &["main"],
            pace(),
        );
        let heard_by_b = Arc::default();
        let b_hears = hear_counting(Arc::clone(&b_keeper), b_heard, Arc::clone(&heard_by_b));
        let mut b_sees = b_keeper.watch("main").expect("watched");
        let a_key = a_hub.own().to_owned();
        time::timeout(
            Duration::from_secs(15),
            b_sees.wait_for(|holder| holder.as_deref() == Some(a_key.as_str())),
        )
        .await
        .expect("b learns a holds it in time")
        .expect("watched");
        Pair {
            folders: [a_folder, b_folder],
            a: a_keeper,
            b: b_keeper,
            b_hears,
            heard_by_b,
        }
    }

    #[tokio::test]
    async fn one_of_two_linked_pcs_holds_the_main_job_and_the_other_takes_over_when_it_lets_go() {
        let Pair {
            folders,
            a: a_keeper,
            b: b_keeper,
            ..
        } = pair("over").await;
        assert!(!b_keeper.holds("main"));

        a_keeper.release_all();
        until("b takes over", || b_keeper.holds("main")).await;

        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    fn sleep_after_last_heard(keeper: &Keeper) -> SystemTime {
        let mut book = keeper.book.lock().expect("unpoisoned");
        let slept = pace().ttl * 3;
        book.awake = book.awake.earlier_by(slept);
        for holding in book.jobs.values_mut() {
            holding.heard = holding.heard.earlier_by(slept);
        }
        let (_, heard) = book.known.get_mut("main").expect("a pc holds it");
        *heard = heard.earlier_by(slept);
        heard.wall()
    }

    fn last_heard(keeper: &Keeper) -> SystemTime {
        keeper.book.lock().expect("unpoisoned").known["main"]
            .1
            .wall()
    }

    fn waited(from: &str, line: u64) -> Heard {
        Heard {
            public_key: from.to_owned(),
            device: String::from("a"),
            line,
            message: json!({
                "kind": "leases",
                "leases": [{ "job": "main", "holder": from, "term": 1, "confirmed": true }],
            }),
        }
    }

    #[tokio::test]
    async fn news_that_waited_while_a_pc_slept_is_not_heard_as_new() {
        let Pair { folders, a, b, .. } = pair("waited").await;
        let a_key = a.hub.own().to_owned();
        let line = b.hub.line_of(&a_key).expect("linked");
        let before = sleep_after_last_heard(&b);
        let waited = waited(&a_key, line);

        assert!(b.hear(&waited));

        assert!(b.hub.from_ended_line(&waited));
        assert_eq!(last_heard(&b), before);
        until("b hears a again on a new line", || last_heard(&b) > before).await;
        assert!(b.hub.line_of(&a_key).is_some_and(|now| now > line));
        assert!(a.holds("main") && !b.holds("main"));

        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn a_pc_alone_that_could_not_renew_in_time_is_never_seen_without_its_job() {
        let (folder, alone) = config("stalled", false);
        let (hub, _heard) = Hub::start(alone).await.expect("started");
        let keeper = Keeper::start_paced(
            Arc::clone(&hub),
            hub.own().to_owned(),
            &["main"],
            Pace::USUAL,
        );
        until("it holds the job", || keeper.holds("main")).await;
        let done = AtomicBool::new(false);

        let seen_without = std::thread::scope(|scope| {
            let watching: Vec<_> = (0..3)
                .map(|_| {
                    scope.spawn(|| {
                        let mut without = 0;
                        while !done.load(Ordering::SeqCst) {
                            without += usize::from(!keeper.holds("main"));
                        }
                        without
                    })
                })
                .collect();
            for _ in 0..500 {
                {
                    let mut book = keeper.book.lock().expect("unpoisoned");
                    let stalled = Moment::now().earlier_by(TTL + RENEW);
                    book.awake = stalled;
                    book.jobs.get_mut("main").expect("held").heard = stalled;
                }
                std::thread::sleep(Duration::from_micros(200));
            }
            done.store(true, Ordering::SeqCst);
            watching
                .into_iter()
                .map(|watch| watch.join().expect("watched"))
                .sum::<usize>()
        });

        assert_eq!(seen_without, 0);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[tokio::test]
    async fn a_pc_that_wakes_apart_claims_with_the_whole_sleep_unheard() {
        let Pair { folders, a, b, .. } = pair("apart").await;
        let a_key = a.hub.own().to_owned();
        let line = b.hub.line_of(&a_key).expect("linked");
        a.hub.stop_listening();
        let before = sleep_after_last_heard(&b);

        assert!(b.hear(&waited(&a_key, line)));
        until("b takes the job alone", || b.holds("main")).await;

        let gap = b.gap("main").expect("claimed");
        assert_eq!(gap.holder.as_deref(), Some(a_key.as_str()));
        assert_eq!(gap.from, Some(before));
        assert!(gap.covers(before + pace().ttl, Duration::ZERO));

        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn a_pc_that_does_not_want_a_free_job_leaves_it_until_it_wants_it_again() {
        let Pair {
            folders,
            a: a_keeper,
            b: b_keeper,
            ..
        } = pair("unwanted").await;
        b_keeper.want("main", false);

        a_keeper.release_all();
        time::sleep(pace().renew * 2).await;
        assert!(!b_keeper.holds("main"));

        b_keeper.want("main", true);
        until("b takes the job once it wants it", || {
            b_keeper.holds("main")
        })
        .await;

        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn a_holder_that_gives_up_one_job_hands_it_over_and_does_not_take_it_back() {
        let Pair {
            folders,
            a: a_keeper,
            b: b_keeper,
            ..
        } = pair("given").await;

        a_keeper.give_up("main", "unwanted");
        until("b takes over", || b_keeper.holds("main")).await;
        b_keeper.give_up("main", "unwanted");
        time::sleep(pace().renew * 2).await;
        assert!(!a_keeper.holds("main"));

        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    fn left(moves: &mut mpsc::UnboundedReceiver<Move>, holder: &str) -> Vec<Option<Why>> {
        std::iter::from_fn(|| moves.try_recv().ok())
            .filter(|moved| moved.from.as_deref() == Some(holder))
            .map(|moved| moved.why)
            .collect()
    }

    #[tokio::test]
    async fn a_job_a_pc_declines_is_told_with_the_reason_there_and_as_let_go_on_the_other() {
        let pair = pair("declined").await;
        let a_key = pair.a.hub.own().to_owned();
        let mut a_moves = pair.a.moves().expect("given once");
        let mut b_moves = pair.b.moves().expect("given once");
        assert!(pair.a.moves().is_none());

        pair.a.give_up("main", "no_model");
        until("b takes over", || pair.b.holds("main")).await;

        assert_eq!(
            left(&mut a_moves, &a_key),
            [Some(Why::Declined("no_model"))]
        );
        assert_eq!(left(&mut b_moves, &a_key), [Some(Why::LetGo)]);
        for folder in pair.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn a_job_of_a_pc_whose_dotori_ends_is_told_as_stopped_there() {
        let pair = pair("stopped").await;
        let a_key = pair.a.hub.own().to_owned();
        let mut a_moves = pair.a.moves().expect("given once");
        let mut b_moves = pair.b.moves().expect("given once");

        pair.a.release_all();
        until("b takes over", || pair.b.holds("main")).await;

        assert_eq!(left(&mut a_moves, &a_key), [Some(Why::Stopped)]);
        assert_eq!(left(&mut b_moves, &a_key), [Some(Why::LetGo)]);
        for folder in pair.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn a_holder_not_heard_for_a_lease_is_told_as_silent_and_one_that_slept_as_slept() {
        let pair = pair("unheard").await;
        let a_key = pair.a.hub.own().to_owned();
        let mut a_moves = pair.a.moves().expect("given once");
        let mut b_moves = pair.b.moves().expect("given once");
        let past_a_lease = pace().ttl + pace().renew;

        pair.b.step_at(later(Moment::now(), past_a_lease));
        assert_eq!(left(&mut b_moves, &a_key), [Some(Why::Silent)]);

        pair.a.step_at(slept(Moment::now(), past_a_lease));
        assert_eq!(left(&mut a_moves, &a_key), [Some(Why::Slept)]);
        for folder in pair.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    fn says_it_holds(from: &str, line: u64, job: &str, term: u64) -> Heard {
        Heard {
            public_key: from.to_owned(),
            device: String::from("a"),
            line,
            message: json!({
                "kind": "leases",
                "leases": [{ "job": job, "holder": from, "term": term, "confirmed": true }],
            }),
        }
    }

    #[tokio::test]
    async fn a_job_taken_from_a_holder_long_unheard_is_told_as_silent_and_from_one_just_heard_as_outranked()
     {
        let pair = pair("taken").await;
        let line = pair.b.hub.line_of(pair.a.hub.own()).expect("linked");
        let mut moves = pair.b.moves().expect("given once");
        let _watched = pair.b.watch("other");
        assert!(pair.b.hear(&says_it_holds("x", line, "other", 1)));
        {
            let mut book = pair.b.book.lock().expect("unpoisoned");
            let holding = book.jobs.get_mut("other").expect("x holds it");
            holding.heard = holding.heard.earlier_by(pace().ttl + pace().renew);
        }

        assert!(pair.b.hear(&says_it_holds("y", line, "other", 2)));
        assert!(pair.b.hear(&says_it_holds("z", line, "other", 3)));

        let told: Vec<(Option<String>, Option<Why>)> = std::iter::from_fn(|| moves.try_recv().ok())
            .filter(|moved| moved.job == "other" && moved.from.is_some())
            .map(|moved| (moved.from, moved.why))
            .collect();
        assert_eq!(
            told,
            [
                (Some(String::from("x")), Some(Why::Silent)),
                (Some(String::from("y")), Some(Why::Outranked))
            ]
        );
        for folder in pair.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn a_pc_that_slept_links_again_and_leaves_the_job_with_the_pc_that_kept_it() {
        let pair = pair("slept").await;
        let a_key = pair.a.hub.own().to_owned();
        let line = pair.b.hub.line_of(&a_key).expect("linked");

        pair.b
            .step_at(slept(Moment::now(), pace().ttl + pace().renew));

        until("b links again", || {
            pair.b
                .hub
                .line_of(&a_key)
                .is_some_and(|again| again != line)
        })
        .await;
        let mut b_sees = pair.b.watch("main").expect("watched");
        time::timeout(
            Duration::from_secs(15),
            b_sees.wait_for(|holder| holder.as_deref() == Some(a_key.as_str())),
        )
        .await
        .expect("b hears a holds it again")
        .expect("watched");
        time::sleep(pace().renew * 2).await;
        assert!(pair.a.holds("main"), "a keeps the job");
        assert!(!pair.b.holds("main"), "b claimed nothing on old news");
        for folder in pair.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn a_pc_that_let_a_job_go_and_started_again_gets_it_back_from_a_pc_that_does_not_want_it()
    {
        let pair = pair("again").await;
        pair.a.give_up("main", "unwanted");
        until("b takes over", || pair.b.holds("main")).await;
        let b_key = pair.b.hub.own().to_owned();
        let a_key = pair.a.hub.own().to_owned();
        let line = pair.b.hub.line_of(&a_key).expect("linked");

        pair.b.release_all();
        let a_sees = pair.a.watch("main").expect("watched");
        until("a hears b let the job go", || a_sees.borrow().is_none()).await;
        let again = Keeper::start_paced(Arc::clone(&pair.b.hub), b_key.clone(), &["main"], pace());
        *pair.b_hears.lock().expect("unpoisoned") = Arc::clone(&again);
        pair.b.hub.hang_up_all();
        until("b links again", || {
            pair.b
                .hub
                .line_of(&a_key)
                .is_some_and(|linked| linked != line)
        })
        .await;

        let mut holder = again.watch("main").expect("watched");
        time::timeout(
            Duration::from_secs(15),
            holder.wait_for(|holder| holder.as_deref() == Some(b_key.as_str())),
        )
        .await
        .expect("b holds the job again, and a agreed")
        .expect("watched");
        for folder in pair.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[tokio::test]
    async fn linked_pcs_send_lease_messages_only_on_renewal_once_a_claim_is_confirmed() {
        let pair = pair("quiet").await;
        let before = pair.heard_by_b.load(Ordering::SeqCst);
        time::sleep(pace().renew * 2).await;
        let heard = pair.heard_by_b.load(Ordering::SeqCst) - before;

        assert!(pair.a.holds("main"));
        assert!(!pair.b.holds("main"));
        assert!(
            heard <= 3,
            "b heard {heard} messages in two renewals, as many as the renewals and no echo"
        );
        for folder in pair.folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

#[test]
fn a_huge_term_from_another_pc_cannot_overflow_a_claim() {
    let start = Moment::now();
    let mut book = Book::new("b", start);
    book.heard("main", "a", u64::MAX, false, start);
    book.released("main", u64::MAX, Moment::now());

    assert_eq!(book.claim("main", later(start, TTL), false), Some(u64::MAX));
}

#[test]
fn pcs_that_pass_on_what_they_know_never_keep_a_job_with_a_holder_none_of_them_hears() {
    let start = Moment::now();
    let mut one = Book::new("b", start);
    let mut two = Book::new("d", start);
    one.heard("main", "a", 3, true, start);
    two.heard("main", "a", 3, true, start);

    for round in 1..=6 {
        let now = later(start, RENEW * round);
        let (from, to) = if round % 2 == 0 {
            (&one, &mut two)
        } else {
            (&two, &mut one)
        };
        for (job, holder, term, confirmed, age) in from.known(now) {
            to.heard_of(&job, &holder, term, confirmed, now, age);
        }
    }

    let quiet = later(start, RENEW * 6);
    assert_eq!(one.holder("main", quiet), None);
    assert_eq!(two.holder("main", quiet), None);
    assert_eq!(one.claim("main", quiet, true), Some(4));
}

#[test]
fn a_pc_that_just_linked_learns_of_a_holder_with_the_time_left_to_it() {
    let start = Moment::now();
    let mut knows = Book::new("b", start);
    let mut joins = Book::new("d", later(start, RENEW * 3));
    knows.heard("main", "a", 3, true, start);

    let now = later(start, RENEW * 3);
    for (job, holder, term, confirmed, age) in knows.known(now) {
        joins.heard_of(&job, &holder, term, confirmed, now, age);
    }

    assert_eq!(joins.holder("main", now), Some("a"));
    assert_eq!(joins.holder("main", later(start, TTL)), None);
}
