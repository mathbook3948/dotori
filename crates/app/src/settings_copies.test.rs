use super::*;
use crate::settings::PeerSettings;

fn pc(name: &str) -> SettingsCopies {
    let folder =
        std::env::temp_dir().join(format!("dotori-settings-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    SettingsCopies::new(folder.join("settings.sqlite3"))
}

fn folder_of(copies: &SettingsCopies) -> &std::path::Path {
    copies.settings.parent().expect("a folder")
}

fn save(copies: &SettingsCopies, settings: &Settings) {
    settings.save(&copies.settings).expect("saved");
}

fn slack(owner: &str) -> SlackSettings {
    SlackSettings {
        owner: Some(owner.to_owned()),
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
            peers: Some(PeerSettings { off: true }),
            ..Settings::default()
        },
    );
    save(&fresh, &Settings::default());
    let set = configured.current().expect("read");
    let empty = fresh.current().expect("read");
    assert!(set.times.slack > UNCHOSEN_MS);
    assert_eq!(empty.times.slack, 0);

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
        max_tokens: None,
        context_window: None,
        summary_model: None,
    };
    save(&fresh, &changed);
    let edited = fresh.current().expect("read");
    assert!(edited.times.model > set.times.slack);
    assert_eq!(
        edited.times.slack, set.times.slack,
        "a part taken keeps the time of the PC it came from"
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
    assert_eq!(now.peers, Some(PeerSettings { off: true }));
}

#[test]
fn a_pc_joining_in_first_run_takes_a_language_it_only_settled_and_a_set_up_pc_does_not() {
    let running = pc("settled-running");
    let joining = pc("settled-joining");
    let set_up = pc("settled-set-up");
    save(
        &running,
        &Settings {
            language: Some(Language::Korean),
            ..Settings::default()
        },
    );
    for copies in [&joining, &set_up] {
        save(
            copies,
            &Settings {
                language: Some(Language::English),
                ..Settings::default()
            },
        );
    }
    let theirs = running.current().expect("read");
    assert_eq!(
        (
            theirs.times.language,
            joining.current().expect("read").times.language
        ),
        (UNCHOSEN_MS, UNCHOSEN_MS),
        "both settled on their own"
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
        Settings::load(&joining.settings).expect("loaded").language,
        Some(Language::Korean)
    );
    assert_eq!(
        Settings::load(&set_up.settings).expect("loaded").language,
        Some(Language::English)
    );
}

#[test]
fn a_pc_joining_keeps_what_its_owner_set_here_since_even_against_an_older_time() {
    let model = |url: &str| ModelSettings::OpenaiCompatible {
        base_url: url.to_owned(),
        model: String::from("m"),
        max_tokens: None,
        context_window: None,
        summary_model: None,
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
    assert_eq!(after.shared.language, None);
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

#[test]
fn a_part_taken_from_another_pc_is_kept_with_that_pcs_time_and_nothing_else_gets_one() {
    let here = pc("taken-time");
    save(&here, &Settings::default());
    let mut shared = here.current().expect("read").shared;
    shared.slack = Some(slack("U9"));
    let times = Times {
        slack: 1_700_000_000_000,
        ..Times::default()
    };

    assert!(here.take(times, shared, false).expect("taken"));

    let (settings, kept) = Settings::load_timed(&here.settings).expect("loaded");
    assert_eq!(settings.slack, Some(slack("U9")));
    assert_eq!(kept.get("slack"), Some(&1_700_000_000_000));
    assert_ne!(kept.get("model"), Some(&1_700_000_000_000));
    assert_eq!(kept.len(), 2, "the model saved before, and the slack taken");
    assert_eq!(here.current().expect("read").times.slack, times.slack);
}

#[test]
fn a_part_taken_is_not_sent_back_as_a_change_made_here() {
    let here = pc("taken-not-sent");
    save(&here, &Settings::default());
    let mut shared = here.current().expect("read").shared;
    shared.slack = Some(slack("U9"));
    let times = Times {
        slack: 5,
        ..Times::default()
    };
    here.take(times, shared, false).expect("taken");
    let before = here.current().expect("read");

    save(
        &here,
        &Settings {
            slack: Some(slack("U9")),
            ..Settings::default()
        },
    );

    assert_eq!(here.current().expect("read"), before);
}

#[test]
fn a_part_changed_here_is_sent_with_the_time_it_was_saved_at() {
    let here = pc("saved-time");
    let before = now_ms();
    save(
        &here,
        &Settings {
            slack: Some(slack("U1")),
            ..Settings::default()
        },
    );
    let sent = here.current().expect("read");

    assert!(sent.times.slack >= before);
    assert_eq!(sent.times.memory, 0);
    assert_eq!(sent.shared.slack, Some(slack("U1")));
}

#[test]
fn nothing_reads_or_writes_a_settings_stamp_file() {
    let here = pc("no-stamp-file");
    let stamp = folder_of(&here).join("settings.stamp");
    let old = r#"{"times":{"model":99999999999999,"slack":99999999999999},"shared":{}}"#;
    std::fs::write(&stamp, old).expect("written");

    save(
        &here,
        &Settings {
            slack: Some(slack("U1")),
            ..Settings::default()
        },
    );
    let read = here.current().expect("read");
    let mut shared = read.shared.clone();
    shared.memory = Some(MemorySettings::default());
    let times = Times {
        memory: 7,
        ..Times::default()
    };
    here.take(times, shared, false).expect("taken");

    assert_eq!(std::fs::read_to_string(&stamp).expect("kept"), old);
    assert!(read.times.slack < 99_999_999_999_999);
    let others: Vec<_> = std::fs::read_dir(folder_of(&here))
        .expect("listed")
        .map(|entry| entry.expect("entry").file_name())
        .filter(|name| {
            name != "settings.stamp" && !name.to_string_lossy().starts_with("settings.sqlite3")
        })
        .collect();
    assert!(others.is_empty(), "{others:?}");
}

#[test]
fn instructions_changed_on_one_pc_reach_another_and_removing_the_last_one_does_too() {
    let first = pc("instructions-first");
    let second = pc("instructions-second");
    save(&second, &Settings::default());
    crate::instructions::edit(&first.settings, "", "존댓말로 답해 줘").expect("added");
    let sent = first.current().expect("read");
    assert_eq!(sent.shared.instructions, "존댓말로 답해 줘");

    assert!(
        second
            .take(sent.times, sent.shared.clone(), false)
            .expect("taken")
    );
    assert_eq!(
        crate::instructions::read(&second.settings).expect("read"),
        "존댓말로 답해 줘"
    );

    std::thread::sleep(std::time::Duration::from_millis(2));
    crate::instructions::edit(&first.settings, "존댓말로 답해 줘", "").expect("removed");
    let emptied = first.current().expect("read");
    assert!(emptied.times.instructions > sent.times.instructions);
    let message: Shared =
        serde_json::from_value(serde_json::to_value(&emptied.shared).expect("sent"))
            .expect("read back");

    assert!(second.take(emptied.times, message, false).expect("taken"));
    assert!(
        crate::instructions::read(&second.settings)
            .expect("read")
            .is_empty()
    );
}

#[test]
fn settings_from_a_dotori_without_instructions_leave_them_alone() {
    let here = pc("instructions-older");
    crate::instructions::edit(&here.settings, "", "답은 짧게 해 줘").expect("added");
    let older: Shared = serde_json::from_value(serde_json::json!({})).expect("shared");
    let times: Times = serde_json::from_value(serde_json::json!({ "model": 1 })).expect("times");

    here.take(times, older, false).expect("looked");

    assert_eq!(
        crate::instructions::read(&here.settings).expect("read"),
        "답은 짧게 해 줘"
    );
}
