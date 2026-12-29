use super::*;

#[test]
fn a_second_process_cannot_take_the_lock_until_the_first_lets_go() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-{}", std::process::id()))
        .join("daemon.lock");
    let _ = fs::remove_file(&path);

    assert!(!Exclusive::held(&path).expect("checked"));
    let first = Exclusive::try_take(&path).expect("checked").expect("free");
    assert!(Exclusive::held(&path).expect("checked"));
    assert!(Exclusive::try_take(&path).expect("checked").is_none());

    drop(first);

    assert!(!Exclusive::held(&path).expect("checked"));
    Exclusive::try_take(&path)
        .expect("checked")
        .expect("taken again");
}

#[test]
fn a_lock_let_go_soon_is_taken_within_the_wait() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-soon-{}", std::process::id()))
        .join("window-chat.lock");
    let _ = fs::remove_file(&path);

    let first = Exclusive::try_take(&path).expect("checked").expect("taken");
    assert!(
        Exclusive::try_take_within(&path, Duration::from_millis(30))
            .expect("checked")
            .is_none()
    );
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        drop(first);
    });
    let second = Exclusive::try_take_within(&path, Duration::from_secs(5)).expect("checked");
    letting_go.join().expect("let go");
    assert!(second.is_some());
}

#[test]
fn a_check_that_stalls_does_not_pass_for_a_holder() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-stalled-{}", std::process::id()))
        .join("daemon.lock");
    let _ = fs::remove_file(&path);
    drop(Exclusive::try_take(&path).expect("checked").expect("free"));
    let check = File::open(&path).expect("opened");
    check.try_lock_shared().expect("checking");
    let stalled = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        drop(check);
    });

    let taken = Exclusive::try_take_within(&path, Duration::ZERO).expect("checked");

    stalled.join().expect("checked to the end");
    assert!(taken.is_some());
}

#[test]
fn a_free_lock_is_taken_without_waiting_while_others_keep_checking_it() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-checked-{}", std::process::id()))
        .join("daemon.lock");
    let _ = fs::remove_file(&path);
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let checking: Vec<_> = (0..4)
        .map(|_| {
            let (path, done) = (path.clone(), done.clone());
            std::thread::spawn(move || {
                while !done.load(std::sync::atomic::Ordering::SeqCst) {
                    Exclusive::held(&path).expect("checked");
                }
            })
        })
        .collect();

    let taken = (0..2_000)
        .filter(|_| {
            Exclusive::try_take_within(&path, Duration::ZERO)
                .expect("checked")
                .is_some()
        })
        .count();

    done.store(true, std::sync::atomic::Ordering::SeqCst);
    for thread in checking {
        thread.join().expect("checked to the end");
    }
    assert_eq!(taken, 2_000);
}

#[test]
fn concurrent_checks_on_a_free_lock_never_report_it_held() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-shared-{}", std::process::id()))
        .join("daemon.lock");
    let _ = fs::remove_file(&path);
    drop(Exclusive::try_take(&path).expect("checked").expect("free"));

    let threads: Vec<_> = (0..4)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                for _ in 0..1_000 {
                    assert!(!Exclusive::held(&path).expect("checked"));
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("checked without false positives");
    }
}

#[test]
fn a_turn_asked_for_while_another_holds_it_comes_once_that_one_lets_go() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-turn-{}", std::process::id()))
        .join("skills.lock");
    let _ = fs::remove_file(&path);
    let first = Turn::wait(&path).expect("taken");
    let (took, taken) = std::sync::mpsc::channel();
    let waiting = {
        let path = path.clone();
        std::thread::spawn(move || {
            let turn = Turn::wait(&path).expect("taken");
            took.send(()).expect("told");
            drop(turn);
        })
    };

    assert!(taken.recv_timeout(Duration::from_millis(300)).is_err());
    drop(first);

    taken
        .recv_timeout(Duration::from_secs(10))
        .expect("the turn came");
    waiting.join().expect("waited to the end");
}
