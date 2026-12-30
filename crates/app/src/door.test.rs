use std::time::Duration;

use super::*;

fn scratch(name: &str) -> Home {
    Home {
        root: dotori_testing::folder(&format!("door-{name}")),
    }
}

fn left(name: Name) -> Door {
    Door {
        name,
        port: 4242,
        secret: token().expect("random"),
    }
}

#[test]
fn a_daemon_that_takes_the_lock_forgets_the_doors_a_dead_one_left_and_no_others() {
    let home = scratch("daemon");
    let store = PcStore::new(&home);
    for name in [Name::Daemon, Name::Screen, Name::Windows] {
        store.open_door(&left(name)).expect("opened");
    }

    let _lock = Opener::Daemon.take(&home).expect("taken");

    assert_eq!(store.door(Name::Daemon).expect("read"), None);
    assert_eq!(store.door(Name::Screen).expect("read"), None);
    assert!(store.door(Name::Windows).expect("read").is_some());
}

#[test]
fn the_windows_forget_their_door_only_once_they_hold_their_lock() {
    let home = scratch("windows");
    let store = PcStore::new(&home);
    let running = Opener::Windows.take(&home).expect("taken");
    let door = left(Name::Windows);
    store.open_door(&door).expect("opened");

    let second = Opener::Windows
        .take_within(&home, Duration::from_millis(50))
        .expect("checked");

    assert!(second.is_none());
    assert_eq!(store.door(Name::Windows).expect("read"), Some(door));
    drop(running);
    let _next = Opener::Windows.take(&home).expect("taken");
    assert_eq!(store.door(Name::Windows).expect("read"), None);
}
