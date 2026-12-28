use super::*;

#[test]
fn each_state_reads_back_as_it_was_written() {
    let home = crate::home::Home {
        root: std::env::temp_dir().join(format!("dotori-first-run-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);

    assert_eq!(read(&store), FirstRun::Unbegun);
    for state in Step::ALL
        .into_iter()
        .map(FirstRun::At)
        .chain([FirstRun::Joined, FirstRun::Done])
    {
        write(&store, state).expect("written");
        assert_eq!(read(&store), state);
    }

    store.set_first_run("somewhere else").expect("written");
    assert_eq!(read(&store), FirstRun::At(Step::Welcome));
    let _ = std::fs::remove_dir_all(&home.root);
}

#[test]
fn the_steps_run_from_the_greeting_to_the_sandbox() {
    assert_eq!(Step::Welcome.previous(), None);
    assert_eq!(Step::Welcome.next(), Some(Step::Key));
    assert_eq!(Step::Look.next(), Some(Step::Elsewhere));
    assert_eq!(Step::Elsewhere.next(), Some(Step::Sandbox));
    assert_eq!(Step::Sandbox.next(), None);
}

#[test]
fn only_a_first_run_under_way_is_walking() {
    let home = crate::home::Home {
        root: std::env::temp_dir().join(format!("dotori-walking-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);

    assert!(!walking(&store));
    write(&store, FirstRun::At(Step::Welcome)).expect("written");
    assert!(walking(&store));
    write(&store, FirstRun::Joined).expect("written");
    assert!(!walking(&store));
    write(&store, FirstRun::Done).expect("written");
    assert!(!walking(&store));
    let _ = std::fs::remove_dir_all(&home.root);
}

#[test]
fn beginning_keeps_what_another_program_kept_meanwhile() {
    let home = crate::home::Home {
        root: std::env::temp_dir().join(format!("dotori-begun-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);

    begin(&store).expect("begun");
    assert_eq!(read(&store), FirstRun::At(Step::Welcome));
    for state in [FirstRun::At(Step::Look), FirstRun::Joined, FirstRun::Done] {
        write(&store, state).expect("written");
        begin(&store).expect("begun");
        assert_eq!(read(&store), state);
    }
    let _ = std::fs::remove_dir_all(&home.root);
}

#[test]
fn a_step_never_takes_the_place_of_a_first_run_that_ended() {
    let home = crate::home::Home {
        root: std::env::temp_dir().join(format!("dotori-ended-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);

    for ended in [FirstRun::Joined, FirstRun::Done] {
        write(&store, ended).expect("written");
        write(&store, FirstRun::At(Step::Look)).expect("written");
        assert_eq!(read(&store), ended);
    }
    let _ = std::fs::remove_dir_all(&home.root);
}
