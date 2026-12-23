use super::*;
use crate::settings::Ask;
use crate::settings::DictationSettings;
use crate::settings::PeerSettings;
use crate::settings::TranscriptionSettings;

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
            dictation: Some(DictationSettings {
                api: Some(TranscriptionSettings {
                    base_url: String::from("http://d"),
                    model: String::from("d"),
                }),
            }),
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
            .take(empty.times, empty.shared.clone(), Vec::new(), false)
            .expect("checked")
    );
    assert!(
        fresh
            .take(set.times, set.shared.clone(), Vec::new(), false)
            .expect("taken")
    );
    assert_eq!(
        Settings::load(&fresh.settings).expect("loaded").slack,
        Some(slack("U1"))
    );
    assert!(
        Settings::load(&fresh.settings)
            .expect("loaded")
            .dictation
            .and_then(|dictation| dictation.api)
            .is_some(),
        "a dictation server is shared with every PC"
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
            .take(edited.times, edited.shared, Vec::new(), false)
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
            .take(theirs.times, theirs.shared.clone(), Vec::new(), false)
            .expect("checked")
    );
    assert!(
        joining
            .take(theirs.times, theirs.shared, Vec::new(), true)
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
            .take(theirs.times, theirs.shared, Vec::new(), true)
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
            .take(changed.times, changed.shared, Vec::new(), false)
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
            .take(theirs.times, theirs.shared, Vec::new(), true)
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
        here.take(chosen.times, chosen.shared, Vec::new(), false)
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

    assert!(here.take(times, shared, Vec::new(), false).expect("taken"));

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
        .take(from_english.times, from_english.shared, Vec::new(), false)
        .expect("taken");
    english
        .take(from_korean.times, from_korean.shared, Vec::new(), false)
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

    assert!(here.take(times, shared, Vec::new(), false).expect("taken"));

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
    here.take(times, shared, Vec::new(), false).expect("taken");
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
    here.take(times, shared, Vec::new(), false).expect("taken");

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
            .take(sent.times, sent.shared.clone(), Vec::new(), false)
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

    assert!(
        second
            .take(emptied.times, message, Vec::new(), false)
            .expect("taken")
    );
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

    here.take(times, older, Vec::new(), false).expect("looked");

    assert_eq!(
        crate::instructions::read(&here.settings).expect("read"),
        "답은 짧게 해 줘"
    );
}

fn connector(name: &str, url: &str) -> RelaySettings {
    RelaySettings {
        name: name.to_owned(),
        url: Some(url.to_owned()),
        ..RelaySettings::default()
    }
}

fn program(name: &str) -> RelaySettings {
    RelaySettings {
        name: name.to_owned(),
        command: Some(String::from("npx")),
        ..RelaySettings::default()
    }
}

fn connectors_of(copies: &SettingsCopies) -> Vec<RelaySettings> {
    let mut connectors = Settings::load(&copies.settings).expect("loaded").mcp;
    connectors.sort_by(|a, b| a.name.cmp(&b.name));
    connectors
}

fn swap(one: &SettingsCopies, other: &SettingsCopies) {
    let from_one = one.current().expect("read");
    let from_other = other.current().expect("read");
    other
        .take(from_one.times, from_one.shared, from_one.connectors, false)
        .expect("taken");
    one.take(
        from_other.times,
        from_other.shared,
        from_other.connectors,
        false,
    )
    .expect("taken");
}

#[test]
fn connectors_added_on_two_pcs_end_up_on_both() {
    let desk = pc("connectors-desk");
    let laptop = pc("connectors-laptop");
    save(
        &desk,
        &Settings {
            mcp: vec![connector("notion", "https://mcp.notion.com/mcp")],
            ..Settings::default()
        },
    );
    save(
        &laptop,
        &Settings {
            mcp: vec![connector("linear", "https://mcp.linear.app/mcp")],
            ..Settings::default()
        },
    );

    swap(&desk, &laptop);

    let both = vec![
        connector("linear", "https://mcp.linear.app/mcp"),
        connector("notion", "https://mcp.notion.com/mcp"),
    ];
    assert_eq!(connectors_of(&desk), both);
    assert_eq!(connectors_of(&laptop), both);
}

#[test]
fn connectors_kept_before_they_had_times_are_shared_too() {
    let desk = pc("untimed-desk");
    let laptop = pc("untimed-laptop");
    save(
        &desk,
        &Settings {
            mcp: vec![connector("notion", "https://mcp.notion.com/mcp")],
            ..Settings::default()
        },
    );
    let path = folder_of(&desk).join("settings.sqlite3");
    let connection = rusqlite::Connection::open(&path).expect("opened");
    connection
        .execute("DELETE FROM part_times WHERE name LIKE 'connector:%'", [])
        .expect("forgotten");
    drop(connection);

    swap(&desk, &laptop);

    assert_eq!(
        connectors_of(&laptop),
        vec![connector("notion", "https://mcp.notion.com/mcp")]
    );
}

#[test]
fn a_connector_taken_away_stays_away_and_a_later_change_wins() {
    let desk = pc("removed-desk");
    let laptop = pc("removed-laptop");
    save(
        &desk,
        &Settings {
            mcp: vec![
                connector("notion", "https://mcp.notion.com/mcp"),
                connector("linear", "https://mcp.linear.app/mcp"),
            ],
            ..Settings::default()
        },
    );
    swap(&desk, &laptop);
    let old_laptop = laptop.current().expect("read");

    let mut changed = Settings::load(&desk.settings).expect("loaded");
    changed.mcp.retain(|connector| connector.name != "notion");
    changed.mcp[0].ask = Ask::Changes;
    save(&desk, &changed);
    swap(&desk, &laptop);

    let left = vec![RelaySettings {
        ask: Ask::Changes,
        ..connector("linear", "https://mcp.linear.app/mcp")
    }];
    assert_eq!(connectors_of(&laptop), left);

    desk.take(
        old_laptop.times,
        old_laptop.shared,
        old_laptop.connectors,
        false,
    )
    .expect("looked");
    assert_eq!(
        connectors_of(&desk),
        left,
        "an older copy brings back neither the removed connector nor the old setting"
    );
}

#[test]
fn an_older_dotori_reads_a_judged_connector_and_a_newer_one_gets_it_whole() {
    let desk = pc("judged-desk");
    let laptop = pc("judged-laptop");
    let judged = RelaySettings {
        ask: Ask::Auto,
        ..connector("notion", "https://mcp.notion.com/mcp")
    };
    save(
        &desk,
        &Settings {
            mcp: vec![judged.clone()],
            ..Settings::default()
        },
    );

    let message = desk.message().expect("a message");
    assert_eq!(
        message["connectors"][0]["connector"]["ask"], "changes",
        "a word that an older dotori does not know would make it refuse every setting: {message}"
    );

    let mut as_older = desk.current().expect("read");
    as_older.connectors[0].judged = false;
    laptop
        .take(as_older.times, as_older.shared, as_older.connectors, false)
        .expect("taken");
    assert_eq!(connectors_of(&laptop)[0].ask, Ask::Changes);

    swap(&laptop, &desk);
    assert_eq!(connectors_of(&laptop), vec![judged.clone()]);
    assert_eq!(connectors_of(&desk), vec![judged]);
}

#[test]
fn connectors_that_mean_something_on_one_pc_stay_there() {
    let desk = pc("local-desk");
    let laptop = pc("local-laptop");
    save(
        &desk,
        &Settings {
            mcp: vec![
                program("files"),
                connector("dev", "http://localhost:3000/mcp"),
                connector("loop", "http://127.0.0.1:9/mcp"),
            ],
            ..Settings::default()
        },
    );
    save(
        &laptop,
        &Settings {
            mcp: vec![program("dev")],
            ..Settings::default()
        },
    );

    swap(&desk, &laptop);

    assert_eq!(connectors_of(&laptop), vec![program("dev")]);

    let sent = vec![SharedConnector {
        name: String::from("tools"),
        at: now_ms(),
        connector: Some(program("tools")),
        judged: false,
    }];
    let here = laptop.current().expect("read");
    laptop
        .take(here.times, here.shared, sent, false)
        .expect("looked");
    assert_eq!(
        connectors_of(&laptop),
        vec![program("dev")],
        "another PC never makes this one start a program"
    );

    let mut moved = Settings::load(&desk.settings).expect("loaded");
    moved
        .mcp
        .push(connector("notion", "https://mcp.notion.com/mcp"));
    save(&desk, &moved);
    swap(&desk, &laptop);
    let mut moved = Settings::load(&desk.settings).expect("loaded");
    let notion = moved
        .mcp
        .iter_mut()
        .find(|connector| connector.name == "notion")
        .expect("there");
    *notion = program("notion");
    save(&desk, &moved);
    swap(&desk, &laptop);
    assert_eq!(
        connectors_of(&laptop),
        vec![program("dev")],
        "a connector that turned into a program here leaves the other PCs"
    );
}

#[test]
fn changing_a_connector_kept_on_one_pc_leaves_another_pcs_shared_one_of_that_name() {
    let desk = pc("own-desk");
    let laptop = pc("own-laptop");
    save(
        &desk,
        &Settings {
            mcp: vec![program("github")],
            ..Settings::default()
        },
    );
    swap(&desk, &laptop);
    let mut added = Settings::load(&laptop.settings).expect("loaded");
    added
        .mcp
        .push(connector("github", "https://api.githubcopilot.com/mcp"));
    save(&laptop, &added);
    swap(&desk, &laptop);

    let mut changed = Settings::load(&desk.settings).expect("loaded");
    changed.mcp[0].ask = Ask::Changes;
    save(&desk, &changed);
    swap(&desk, &laptop);

    assert_eq!(
        connectors_of(&laptop),
        vec![connector("github", "https://api.githubcopilot.com/mcp")]
    );
}

#[test]
fn addresses_on_this_pc_are_told_in_every_spelling() {
    for address in [
        "http://localhost:3000/mcp",
        "http://LOCALHOST./mcp",
        "http://127.0.0.2/mcp",
        "http://[::1]:9/mcp",
        "http://[::ffff:127.0.0.1]/mcp",
        "http://0.0.0.0/mcp",
    ] {
        assert!(!connector("x", address).shared(), "{address}");
    }
    assert!(connector("x", "https://mcp.notion.com/mcp").shared());
}

#[test]
fn commands_made_to_ask_on_one_pc_ask_on_another_and_stop_there_too() {
    let here = pc("commands-ask-here");
    let there = pc("commands-ask-there");
    for copies in [&here, &there] {
        save(copies, &Settings::default());
    }
    for ask in [true, false] {
        Settings::change_part(&here.settings, COMMANDS_ASK, |settings| {
            settings.commands_ask = ask;
        })
        .expect("kept");
        let changed = here.current().expect("read");

        assert!(
            there
                .take(changed.times, changed.shared, Vec::new(), false)
                .expect("taken")
        );

        let taken = Settings::load(&there.settings).expect("loaded");
        assert_eq!(taken.commands_ask, ask);
    }
}

#[test]
fn the_agent_chosen_for_the_conversation_on_one_pc_is_taken_by_another() {
    let here = pc("chat-agent-here");
    let there = pc("chat-agent-there");
    for copies in [&here, &there] {
        save(copies, &Settings::default());
    }
    here.current().expect("read");
    let before = there.current().expect("read");
    save(
        &here,
        &Settings {
            chat_agent: Some(RunnerKind::Codex),
            ..Settings::default()
        },
    );
    let changed = here.current().expect("read");
    assert!(changed.times.chat_agent > before.times.chat_agent);

    assert!(
        there
            .take(changed.times, changed.shared, Vec::new(), false)
            .expect("taken")
    );

    assert_eq!(
        Settings::load(&there.settings).expect("loaded").chat_agent,
        Some(RunnerKind::Codex)
    );
}

#[test]
fn a_part_dated_far_ahead_is_left_out_and_the_rest_is_taken() {
    let configured = pc("dated-configured");
    let fresh = pc("dated-fresh");
    save(
        &configured,
        &Settings {
            slack: Some(slack("U1")),
            memory: Some(MemorySettings::default()),
            mcp: vec![
                connector("notion", "https://mcp.notion.com/mcp"),
                connector("linear", "https://mcp.linear.app/mcp"),
            ],
            ..Settings::default()
        },
    );
    save(&fresh, &Settings::default());
    let mut sent = configured.current().expect("read");
    let ahead = now_ms() + FUTURE_TAKEN + 60_000;
    sent.times.slack = ahead;
    for shared in &mut sent.connectors {
        if shared.name == "linear" {
            shared.at = ahead;
        }
    }
    let heard = Heard {
        line: 0,
        public_key: String::from("key"),
        device: String::from("configured"),
        message: json!({
            "kind": "settings",
            "times": sent.times,
            "shared": sent.shared,
            "connectors": sent.connectors,
        }),
    };

    assert!(fresh.take_heard(&heard, false));

    let now = Settings::load(&fresh.settings).expect("loaded");
    assert_eq!(now.slack, None);
    assert_eq!(now.memory, Some(MemorySettings::default()));
    assert_eq!(
        connectors_of(&fresh),
        vec![connector("notion", "https://mcp.notion.com/mcp")]
    );
}
