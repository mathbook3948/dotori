use super::*;

#[test]
fn a_second_process_cannot_take_the_lock_until_the_first_lets_go() {
    let path = std::env::temp_dir()
        .join(format!("dotori-lock-{}", std::process::id()))
        .join("daemon.lock");
    let _ = fs::remove_file(&path);

    assert!(!Exclusive::held(&path).expect("checked"));
    let free = Exclusive::try_take(&path).expect("checked");
    assert!(free.is_some());
    let first = free.expect("free");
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
