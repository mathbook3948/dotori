use super::*;
use crate::settings::PeerSettings;

fn pc(name: &str) -> SettingsCopies {
    let folder =
        std::env::temp_dir().join(format!("dotori-settings-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    SettingsCopies::new(folder.join("settings.toml"), folder.join("settings.stamp"))
}

fn save(copies: &SettingsCopies, settings: &Settings) {
    settings.save(&copies.settings).expect("saved");
}

fn slack(owner: &str) -> SlackSettings {
    SlackSettings {
        owner: Some(owner.to_owned()),
        ..SlackSettings::default()
    }
}

#[test]
fn a_new_pc_takes_a_configured_pcs_settings_and_one_part_changed_leaves_the_others() {
    let configured = pc("configured");
    let fresh = pc("fresh");
    save(
        &configured,
        &Settings {
            slack: Some(slack("U1")),
            memory: Some(MemorySettings::default()),
            peers: Some(PeerSettings {
                name: Some(String::from("데스크톱")),
                ..PeerSettings::default()
            }),
            ..Settings::default()
        },
    );
    save(&fresh, &Settings::default());
    let set = configured.current().expect("read");
    let empty = fresh.current().expect("read");
    assert_eq!((set.times.slack, empty.times.slack), (1, 0));

    assert!(
        !configured
            .take(empty.times, empty.shared.clone(), false)
            .expect("checked")
    );
    assert!(
        fresh
            .take(set.times, set.shared.clone(), false)
            .expect("taken")
    );
    assert_eq!(
        Settings::load(&fresh.settings).expect("loaded").slack,
        Some(slack("U1"))
    );

    let mut changed = Settings::load(&fresh.settings).expect("loaded");
    changed.model = ModelSettings::OpenaiCompatible {
        base_url: String::from("http://x"),
        model: String::from("m"),
        api_key_env: None,
        max_tokens: None,
        context_window: None,
    };
    save(&fresh, &changed);
    let edited = fresh.current().expect("read");
    assert!(edited.times.model > 1);
    assert_eq!(
        edited.times.slack, set.times.slack,
        "taking is not a change here"
    );

    assert!(
        configured
            .take(edited.times, edited.shared, false)
            .expect("taken")
    );
    let now = Settings::load(&configured.settings).expect("loaded");
    assert_eq!(now.model, changed.model);
    assert_eq!(now.slack, Some(slack("U1")));
    assert!(now.memory.is_some());
    assert_eq!(
        now.peers.and_then(|peers| peers.name).as_deref(),
        Some("데스크톱")
    );
}

#[test]
fn a_change_here_always_comes_after_the_time_it_replaces() {
    assert_eq!(next(100, true, 50), 101);
    assert_eq!(next(100, true, 500), 500);
    assert_eq!(next(100, false, 500), 100);
}

#[test]
fn a_pc_joining_in_first_run_takes_settings_as_old_as_its_own_and_a_set_up_pc_does_not() {
    let model = |url: &str| ModelSettings::OpenaiCompatible {
        base_url: url.to_owned(),
        model: String::from("m"),
        api_key_env: None,
        max_tokens: None,
        context_window: None,
    };
    let running = pc("running");
    let joining = pc("joining");
    let set_up = pc("set-up");
    save(
        &running,
        &Settings {
            model: model("http://running"),
            ..Settings::default()
        },
    );
    for copies in [&joining, &set_up] {
        save(
            copies,
            &Settings {
                model: model("http://here"),
                ..Settings::default()
            },
        );
    }
    let theirs = running.current().expect("read");
    assert_eq!(
        (
            theirs.times.model,
            joining.current().expect("read").times.model
        ),
        (1, 1),
        "both were set before either kept a time"
    );

    assert!(
        !set_up
            .take(theirs.times, theirs.shared.clone(), false)
            .expect("checked")
    );
    assert!(
        joining
            .take(theirs.times, theirs.shared, true)
            .expect("taken")
    );

    assert_eq!(
        Settings::load(&joining.settings).expect("loaded").model,
        model("http://running")
    );
    assert_eq!(
        Settings::load(&set_up.settings).expect("loaded").model,
        model("http://here")
    );
}

#[test]
fn a_pc_joining_keeps_what_its_owner_set_here_since_even_against_an_older_time() {
    let model = |url: &str| ModelSettings::OpenaiCompatible {
        base_url: url.to_owned(),
        model: String::from("m"),
        api_key_env: None,
        max_tokens: None,
        context_window: None,
    };
    let running = pc("running-older");
    let joining = pc("joining-edited");
    save(
        &running,
        &Settings {
            model: model("http://running"),
            ..Settings::default()
        },
    );
    save(
        &joining,
        &Settings {
            model: model("http://here"),
            ..Settings::default()
        },
    );
    let theirs = running.current().expect("read");
    joining.current().expect("stamped before the owner edits");
    save(
        &joining,
        &Settings {
            model: model("http://edited"),
            ..Settings::default()
        },
    );

    assert!(
        !joining
            .take(theirs.times, theirs.shared, true)
            .expect("checked")
    );

    assert_eq!(
        Settings::load(&joining.settings).expect("loaded").model,
        model("http://edited")
    );
}

#[test]
fn a_language_changed_on_one_pc_is_taken_by_another() {
    let here = pc("language-here");
    let there = pc("language-there");
    for copies in [&here, &there] {
        save(
            copies,
            &Settings {
                language: Some(Language::Korean),
                ..Settings::default()
            },
        );
    }
    here.current().expect("read");
    let before = there.current().expect("read");
    save(
        &here,
        &Settings {
            language: Some(Language::English),
            ..Settings::default()
        },
    );
    let changed = here.current().expect("read");
    assert!(changed.times.language > before.times.language);

    assert!(
        there
            .take(changed.times, changed.shared, false)
            .expect("taken")
    );

    assert_eq!(
        Settings::load(&there.settings).expect("loaded").language,
        Some(Language::English)
    );
}

#[test]
fn a_pc_joining_in_first_run_with_no_language_takes_the_other_pcs() {
    let running = pc("language-running");
    let joining = pc("language-joining");
    save(
        &running,
        &Settings {
            language: Some(Language::Korean),
            ..Settings::default()
        },
    );
    save(&joining, &Settings::default());
    let theirs = running.current().expect("read");

    assert!(
        joining
            .take(theirs.times, theirs.shared, true)
            .expect("taken")
    );

    assert_eq!(
        Settings::load(&joining.settings).expect("loaded").language,
        Some(Language::Korean)
    );
}

#[test]
fn a_language_saved_where_none_was_kept_does_not_beat_another_pcs_choice() {
    let here = pc("language-settled");
    let there = pc("language-chosen");
    save(&here, &Settings::default());
    here.current().expect("read");
    save(
        &here,
        &Settings {
            language: Some(Language::Korean),
            ..Settings::default()
        },
    );
    let settled = here.current().expect("read");
    assert_eq!(settled.times.language, 1);

    save(
        &there,
        &Settings {
            language: Some(Language::Korean),
            ..Settings::default()
        },
    );
    there.current().expect("read");
    save(
        &there,
        &Settings {
            language: Some(Language::English),
            ..Settings::default()
        },
    );
    let chosen = there.current().expect("read");

    assert!(
        here.take(chosen.times, chosen.shared, false)
            .expect("taken")
    );
    assert_eq!(
        Settings::load(&here.settings).expect("loaded").language,
        Some(Language::English)
    );
}

#[test]
fn a_language_that_goes_missing_is_not_sent_as_a_change() {
    let here = pc("language-missing");
    save(
        &here,
        &Settings {
            language: Some(Language::Korean),
            ..Settings::default()
        },
    );
    let before = here.current().expect("read");
    save(&here, &Settings::default());
    let after = here.current().expect("read");
    assert_eq!(after.times.language, before.times.language);
    assert_eq!(after.shared.language, Some(Language::Korean));
}

#[test]
fn taking_one_part_leaves_the_language_in_the_file_alone() {
    let here = pc("language-kept");
    save(
        &here,
        &Settings {
            language: Some(Language::English),
            ..Settings::default()
        },
    );
    let mine = here.current().expect("read");
    let mut shared = mine.shared.clone();
    shared.language = None;
    shared.slack = Some(slack("U1"));
    let mut times = mine.times;
    times.slack = 100;
    times.language = 100;

    assert!(here.take(times, shared, false).expect("taken"));

    let kept = Settings::load(&here.settings).expect("loaded");
    assert_eq!(kept.slack, Some(slack("U1")));
    assert_eq!(kept.language, Some(Language::English));
}

#[test]
fn a_language_this_dotori_does_not_know_reads_as_none() {
    let shared: Shared = serde_json::from_value(json!({ "language": "xx" })).expect("read");
    assert_eq!(shared.language, None);
}

#[test]
fn two_pcs_that_each_saved_their_own_system_language_end_up_with_one() {
    let korean = pc("language-tie-ko");
    let english = pc("language-tie-en");
    for (pc, language) in [(&korean, Language::Korean), (&english, Language::English)] {
        save(
            pc,
            &Settings {
                language: Some(language),
                ..Settings::default()
            },
        );
    }
    let from_korean = korean.current().expect("read");
    let from_english = english.current().expect("read");
    assert_eq!(from_korean.times.language, from_english.times.language);

    korean
        .take(from_english.times, from_english.shared, false)
        .expect("taken");
    english
        .take(from_korean.times, from_korean.shared, false)
        .expect("taken");
    assert_eq!(
        Settings::load(&korean.settings).expect("loaded").language,
        Settings::load(&english.settings).expect("loaded").language,
    );
}
