use std::time::Duration;

use super::*;

struct Scratch(Home);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0.root);
    }
}

fn scratch(name: &str) -> Scratch {
    let root = std::env::temp_dir().join(format!("dotori-door-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("made");
    Scratch(Home { root })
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
    let scratch = scratch("daemon");
    let store = PcStore::new(&scratch.0);
    for name in [Name::Daemon, Name::Screen, Name::Windows] {
        store.open_door(&left(name)).expect("opened");
    }

    let _lock = Opener::Daemon.take(&scratch.0).expect("taken");

    assert_eq!(store.door(Name::Daemon).expect("read"), None);
    assert_eq!(store.door(Name::Screen).expect("read"), None);
    assert!(store.door(Name::Windows).expect("read").is_some());
}

#[test]
fn the_windows_forget_their_door_only_once_they_hold_their_lock() {
    let scratch = scratch("windows");
    let store = PcStore::new(&scratch.0);
    let running = Opener::Windows.take(&scratch.0).expect("taken");
    let door = left(Name::Windows);
    store.open_door(&door).expect("opened");

    let second = Opener::Windows
        .take_within(&scratch.0, Duration::from_millis(50))
        .expect("checked");

    assert!(second.is_none());
    assert_eq!(store.door(Name::Windows).expect("read"), Some(door));
    drop(running);
    let _next = Opener::Windows.take(&scratch.0).expect("taken");
    assert_eq!(store.door(Name::Windows).expect("read"), None);
}
