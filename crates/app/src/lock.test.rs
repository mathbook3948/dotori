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
    assert_eq!(
        Exclusive::take(&path).expect_err("refused"),
        "dotori is already running"
    );

    drop(first);

    assert!(!Exclusive::held(&path).expect("checked"));
    Exclusive::take(&path).expect("taken again");
}

#[test]
fn a_lock_let_go_soon_is_taken_within_the_wait() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-soon-{}", std::process::id()))
        .join("window-chat.lock");
    let _ = fs::remove_file(&path);

    let first = Exclusive::take(&path).expect("taken");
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
fn a_lock_waited_for_is_taken_once_its_holder_lets_go() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-wait-{}", std::process::id()))
        .join("windows.lock");
    let _ = fs::remove_file(&path);
    let held = Exclusive::take(&path).expect("taken");
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        drop(held);
    });

    let waited = Exclusive::take_when_free(&path);

    assert!(waited.is_ok(), "the lock comes free once its holder ends");
    letting_go.join().expect("the holder ends");
}
