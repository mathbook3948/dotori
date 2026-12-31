use crate::releases::Newest;
use crate::settings::ModelSettings;
use crate::settings::Provider;
use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsValue;

use super::model::API_KEY;
use super::model::CHAT_MODEL;
use super::*;

const MODEL: &str = "model";

pub(super) fn pages() -> Pages {
    Pages::new(&Home {
        root: dotori_testing::folder("pages"),
    })
}

pub(super) fn text_of(page: &SettingsPage, row: &str) -> Option<String> {
    page.rows
        .iter()
        .find(|shown| shown.id == row)
        .and_then(|shown| match &shown.value {
            SettingsValue::Text { text, .. } => Some(text.clone()),
            SettingsValue::Choice { chosen, .. } => Some(chosen.clone()),
            _ => None,
        })
}

#[test]
fn the_index_opens_each_part_a_phone_can_change() {
    let pages = pages();

    let index = pages.page(SettingsPart::Index);

    let opened: Vec<SettingsPart> = index
        .rows
        .iter()
        .filter_map(|row| match row.value {
            SettingsValue::Opens { part } => Some(part),
            _ => None,
        })
        .collect();
    assert_eq!(
        opened,
        [
            SettingsPart::General,
            SettingsPart::Instructions,
            SettingsPart::Model,
            SettingsPart::Connectors,
            SettingsPart::Vault,
            SettingsPart::About,
        ]
    );
}

#[test]
fn a_phone_renames_the_assistant_and_this_pc_and_picks_the_language() {
    let pages = pages();

    pages.set(SettingsPart::General, ASSISTANT, "  밤톨 ", None);
    pages.set(SettingsPart::General, PC, "서재", None);
    let page = pages.set(SettingsPart::General, LANGUAGE, "en", None);

    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, ASSISTANT).as_deref(), Some("밤톨"));
    assert_eq!(text_of(&page, PC).as_deref(), Some("서재"));
    assert_eq!(text_of(&page, LANGUAGE).as_deref(), Some("en"));
    let kept = Settings::load(&pages.path).expect("settings");
    assert_eq!(kept.language, Some(Language::English));
    assert_eq!(kept.pc.and_then(|pc| pc.name).as_deref(), Some("서재"));
}

#[test]
fn a_name_the_settings_window_refuses_is_refused_with_its_words_and_nothing_changes() {
    let pages = pages();
    let long = "가".repeat(ASSISTANT_NAME_LONGEST + 1);

    let page = pages.set(SettingsPart::General, ASSISTANT, &long, None);

    assert_eq!(
        page.note,
        Some((words().settings.name_too_long)(ASSISTANT_NAME_LONGEST))
    );
    assert_eq!(
        text_of(&page, ASSISTANT).as_deref(),
        Some(super::super::ASSISTANT_NAME)
    );
}

#[test]
fn a_phone_writes_the_instructions_and_too_long_ones_are_refused() {
    let pages = pages();

    let page = pages.set(
        SettingsPart::Instructions,
        INSTRUCTIONS,
        "존댓말로 말해 줘",
        None,
    );
    let refused = pages.set(
        SettingsPart::Instructions,
        INSTRUCTIONS,
        &"가".repeat(instructions::MAX_LENGTH + 1),
        None,
    );

    assert_eq!(
        text_of(&page, INSTRUCTIONS).as_deref(),
        Some("존댓말로 말해 줘")
    );
    assert!(refused.note.is_some());
    assert_eq!(
        text_of(&refused, INSTRUCTIONS).as_deref(),
        Some("존댓말로 말해 줘")
    );
}

#[test]
fn a_row_a_phone_cannot_change_says_so() {
    let pages = pages();

    let page = pages.set(SettingsPart::General, "browser", "/bin/true", None);

    assert_eq!(page.note.as_deref(), Some(words().settings.not_on_phone));
}

#[test]
fn a_phone_changes_the_models_and_keeps_a_new_key_without_ever_reading_it() {
    let pages = pages();

    let before = pages.page(SettingsPart::Model);
    pages.set(SettingsPart::Model, CHAT_MODEL, "claude-opus-5-5", None);
    let page = pages.set(SettingsPart::Model, API_KEY, " sk-ant-new ", None);

    assert!(matches!(
        before
            .rows
            .iter()
            .find(|row| row.id == API_KEY)
            .map(|row| &row.value),
        Some(SettingsValue::Secret { set: false, .. })
    ));
    assert!(matches!(
        page.rows
            .iter()
            .find(|row| row.id == API_KEY)
            .map(|row| &row.value),
        Some(SettingsValue::Secret { set: true, .. })
    ));
    assert_eq!(
        text_of(&page, CHAT_MODEL).as_deref(),
        Some("claude-opus-5-5")
    );
    assert_eq!(
        pages
            .vault
            .get(Provider::Anthropic.key_name())
            .expect("vault")
            .map(|kept| kept.expose().clone())
            .as_deref(),
        Some("sk-ant-new")
    );
    assert!(
        !serde_json::to_string(&page)
            .expect("json")
            .contains("sk-ant-new")
    );
}

#[test]
fn an_openai_model_cannot_be_left_empty() {
    let pages = pages();
    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = ModelSettings::Openai {
            model: String::from("gpt-5"),
            base_url: None,
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        };
    })
    .expect("saved");

    let page = pages.set(SettingsPart::Model, CHAT_MODEL, "  ", None);

    assert_eq!(
        page.note.as_deref(),
        Some(words().settings.openai_needs_model)
    );
    assert_eq!(text_of(&page, CHAT_MODEL).as_deref(), Some("gpt-5"));
}

#[test]
fn instructions_written_elsewhere_while_the_phone_typed_are_kept() {
    let pages = pages();
    pages.set(
        SettingsPart::Instructions,
        INSTRUCTIONS,
        "존댓말로 말해 줘",
        None,
    );
    instructions::edit(&pages.path, "", "답은 짧게").expect("added elsewhere");

    let page = pages.set(
        SettingsPart::Instructions,
        INSTRUCTIONS,
        "존댓말로 말해 줘\n표는 쓰지 마",
        Some("존댓말로 말해 줘"),
    );

    let text = text_of(&page, INSTRUCTIONS).unwrap_or_default();
    assert!(text.contains("표는 쓰지 마"), "{text}");
    assert!(text.contains("답은 짧게"), "{text}");
}

#[test]
fn the_about_part_says_the_version_and_the_vault_part_only_names() {
    let pages = pages();
    secrets::keep(
        &pages.vault,
        "bank",
        "hunter2",
        crate::secrets::Terms {
            hosts: &[String::from("bank.example")],
            id: None,
            commands: false,
        },
    )
    .expect("kept");

    let about = pages.page(SettingsPart::About);
    let vault = pages.page(SettingsPart::Vault);

    assert!(matches!(
        about.rows.first().map(|row| &row.value),
        Some(SettingsValue::Shown { text, .. }) if text == about::VERSION
    ));
    assert_eq!(vault.rows.len(), 1);
    assert_eq!(vault.rows[0].label, "bank");
    assert!(
        !serde_json::to_string(&vault)
            .expect("json")
            .contains("hunter2")
    );
}

#[test]
fn the_vault_part_names_the_site_accounts_kept_beside_the_secrets() {
    let pages = pages();
    secrets::keep(
        &pages.vault,
        "books",
        "hunter2",
        crate::secrets::Terms {
            hosts: &[String::from("api.books.example")],
            id: None,
            commands: false,
        },
    )
    .expect("a secret");
    secrets::keep_login(
        &pages.vault,
        "Books",
        "books.example",
        "reader",
        "correct horse",
    )
    .expect("an account");

    let vault = pages.page(SettingsPart::Vault);

    let rows: Vec<(&str, &SettingsValue)> = vault
        .rows
        .iter()
        .map(|row| (row.label.as_str(), &row.value))
        .collect();
    assert_eq!(
        rows,
        [
            ("books", &shown("api.books.example")),
            ("Books", &shown("reader"))
        ]
    );
    assert_ne!(vault.rows[0].id, vault.rows[1].id);
    let sent = serde_json::to_string(&vault).expect("json");
    assert!(!sent.contains("hunter2") && !sent.contains("correct horse"));
}

#[test]
fn a_phone_chooses_how_a_connector_asks_as_the_window_does_and_sees_only_messengers_turned_on() {
    let pages = pages();
    Settings::change_part(&pages.path, CONNECTORS, |settings| {
        settings.mcp = vec![super::super::RelaySettings {
            name: String::from("notion"),
            url: Some(String::from("https://mcp.notion.example")),
            ask: Ask::Every,
            ..super::super::RelaySettings::default()
        }];
    })
    .expect("saved");
    Settings::change_part(&pages.path, "telegram", |settings| {
        settings.telegram = Some(super::super::TelegramSettings::default());
    })
    .expect("saved");

    let shown = pages.page(SettingsPart::Connectors);
    let ids: Vec<&str> = shown.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["telegram", "ask:notion"]);
    let SettingsValue::Choice {
        chosen, options, ..
    } = &shown.rows[1].value
    else {
        panic!("a choice");
    };
    assert_eq!(chosen, "every");
    let said = &words().settings;
    let labels: Vec<&str> = options.iter().map(|option| option.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            said.connector_ask_auto,
            said.connector_ask_never,
            said.connector_ask_changes,
            said.connector_ask_every
        ]
    );

    for unchosen in ["on", "off", "", "Never"] {
        let page = pages.set(SettingsPart::Connectors, "ask:notion", unchosen, None);
        assert!(page.note.is_some(), "{unchosen:?} is no choice");
        let kept = Settings::load(&pages.path).expect("settings");
        assert_eq!(kept.mcp[0].ask, Ask::Every, "{unchosen:?} changes nothing");
    }

    let page = pages.set(SettingsPart::Connectors, "ask:notion", "changes", None);
    assert_eq!(page.note, None);
    assert!(matches!(
        &page.rows[1].value,
        SettingsValue::Choice { chosen, .. } if chosen == "changes"
    ));
    let kept = Settings::load(&pages.path).expect("settings");
    assert_eq!(kept.mcp[0].ask, Ask::Changes);
}

#[test]
fn an_unnamed_pc_shows_the_name_it_goes_by_and_every_row_has_a_label() {
    let pages = pages();

    let general = pages.page(SettingsPart::General);

    let pc = general
        .rows
        .iter()
        .find(|row| row.id == PC)
        .expect("pc row");
    assert!(matches!(
        &pc.value,
        SettingsValue::Text { text, blank, .. } if text.is_empty() && *blank == crate::peers::unnamed()
    ));
    for part in [
        SettingsPart::Index,
        SettingsPart::General,
        SettingsPart::Instructions,
        SettingsPart::Model,
        SettingsPart::Connectors,
        SettingsPart::Vault,
        SettingsPart::About,
    ] {
        for row in pages.page(part).rows {
            assert!(!row.label.trim().is_empty(), "{part:?} {}", row.id);
        }
    }
}

#[test]
fn the_about_part_opens_the_source_and_issues_and_the_newer_version_once_it_is_known() {
    let mut pages = pages();
    std::sync::Arc::get_mut(&mut pages.lookups)
        .expect("one owner")
        .newest = Newest::new(|_| {
        Ok(Some(Release {
            version: String::from("9.9.9"),
            page: String::from("https://example.com/v9.9.9"),
            installer: None,
        }))
    });
    let links = |page: &SettingsPage| -> Vec<(String, String)> {
        page.rows
            .iter()
            .filter_map(|row| match &row.value {
                SettingsValue::Link { url, .. } => Some((row.id.clone(), url.clone())),
                _ => None,
            })
            .collect()
    };
    let own = [
        (String::from(SOURCE), String::from(about::SOURCE)),
        (String::from(ISSUES), String::from(about::ISSUES)),
    ];

    assert_eq!(links(&pages.page(SettingsPart::About)), own);
    assert!(!pages.settle(SettingsPart::Model));
    assert!(pages.settle(SettingsPart::About));
    assert!(!pages.settle(SettingsPart::About));

    let known = pages.page(SettingsPart::About);
    assert_eq!(known.rows[0].id, VERSION);
    let update = (
        String::from(UPDATE),
        String::from("https://example.com/v9.9.9"),
    );
    assert_eq!(links(&known)[0], update);
    assert_eq!(links(&known)[1..], own);
}

#[test]
fn a_part_with_nothing_in_it_says_so_and_the_about_part_names_no_folder() {
    let home = Home {
        root: dotori_testing::folder("pages-about"),
    };
    let pages = Pages::new(&home);

    assert_eq!(
        pages.page(SettingsPart::Vault).empty,
        words().settings.vault_empty
    );
    assert_eq!(
        pages.page(SettingsPart::Connectors).empty,
        words().settings.connections_empty
    );
    let about = serde_json::to_string(&pages.page(SettingsPart::About)).expect("json");
    assert!(!about.contains(&*home.root.to_string_lossy()));
}

#[test]
fn a_phone_sees_script_connectors_and_changes_ask_without_allowing_never() {
    let pages = pages();
    let meta = crate::script_connectors::ConnectorMeta {
        name: String::from("gmail"),
        description: String::from("Gmail IMAP"),
        hosts: vec![String::from("imap.gmail.com")],
        vault_names: Vec::new(),
        tools: vec![crate::script_connectors::file::ToolDef {
            name: String::from("list"),
            description: String::from("List"),
            read_only: true,
            input: serde_json::json!({ "type": "object", "properties": {} }),
        }],
    };
    let source =
        crate::script_connectors::file::format(&meta, "async function call() { return {}; }");
    let draft = crate::script_connectors::Draft {
        name: String::from("gmail"),
        meta,
        source,
        base_hash: None,
    };
    pages.script_connectors.save(&draft, 1000).expect("saved");
    crate::grants::allow_connector(&pages.vault, &draft.grant_name()).expect("granted");

    let shown = pages.page(SettingsPart::Connectors);
    let row = shown
        .rows
        .iter()
        .find(|row| row.id == "script_ask:gmail")
        .expect("script connector row");
    assert_eq!(row.under.as_deref(), Some("imap.gmail.com"));
    let SettingsValue::Choice {
        chosen, options, ..
    } = &row.value
    else {
        panic!("expected Choice");
    };
    assert_eq!(chosen, "auto");
    let option_ids: Vec<&str> = options.iter().map(|opt| opt.id.as_str()).collect();
    assert_eq!(option_ids, ["auto", "changes", "every"]);

    let rejected = pages.set(SettingsPart::Connectors, "script_ask:gmail", "never", None);
    assert!(rejected.note.is_some());

    let updated = pages.set(SettingsPart::Connectors, "script_ask:gmail", "every", None);
    assert_eq!(updated.note, None);
    assert_eq!(
        text_of(&updated, "script_ask:gmail").as_deref(),
        Some("every")
    );
    assert_eq!(
        pages
            .script_connectors
            .get("gmail")
            .expect("get")
            .expect("present")
            .ask,
        Ask::Every
    );
}

#[test]
fn legacy_connectors_part_reports_worst_state_across_multi_part_servers() {
    let pages = pages();
    Settings::change_part(&pages.path, CONNECTORS, |settings| {
        settings.mcp = vec![super::super::RelaySettings {
            name: String::from("suite"),
            parts: vec![
                super::super::RelayPart {
                    name: String::from("docs"),
                    url: String::from("https://suite.example.com/docs"),
                },
                super::super::RelayPart {
                    name: String::from("mail"),
                    url: String::from("https://suite.example.com/mail"),
                },
            ],
            ..super::super::RelaySettings::default()
        }];
    })
    .expect("saved");
    connector_states::write(
        &pages.store,
        crate::pc_store::Relayer::Daemon,
        &[
            (
                String::from("suite_docs"),
                State::Failed(dotori_mcp::relay::Trouble::Late),
            ),
            (String::from("suite_mail"), State::NeedsLogin),
        ],
    );

    let shown = pages.page(SettingsPart::Connectors);
    let row = shown
        .rows
        .iter()
        .find(|row| row.id == "ask:suite")
        .expect("suite row");
    assert_eq!(
        row.under.as_deref(),
        Some(words().settings.connector_needs_login)
    );
}

fn value_of(page: &SettingsPage, row: &str) -> SettingsValue {
    page.rows
        .iter()
        .find(|shown| shown.id == row)
        .map(|shown| shown.value.clone())
        .expect("the row")
}

#[test]
fn a_browser_dresses_the_character_and_a_dress_no_one_can_wear_is_refused() {
    let pages = pages();

    let page = pages.set(
        SettingsPart::Profile,
        "character",
        "seed stripe sky navy",
        None,
    );

    assert_eq!(page.note, None);
    let SettingsValue::Character { worn, rows } = value_of(&page, "character") else {
        panic!("the character row");
    };
    assert_eq!((worn.kind.as_str(), worn.top.as_str()), ("seed", "navy"));
    assert!(rows.iter().skip(1).all(|row| row.choices.contains(&worn)));
    pages.set(SettingsPart::Profile, ASSISTANT, "밤톨", None);
    let kept = Settings::load(&pages.path).expect("settings").assistant;
    assert!(kept.is_some_and(|kept| kept.character.is_some() && kept.name.is_some()));

    let refused = pages.set(SettingsPart::Profile, "character", "seed stripe", None);
    assert!(refused.note.is_some());
}

#[test]
fn a_browser_changes_what_the_settings_window_calls_general() {
    let pages = pages();

    pages.set(SettingsPart::Desk, "commands", "off", None);
    pages.set(SettingsPart::Desk, "login", "off", None);
    pages.set(SettingsPart::Desk, "look", "dark", None);
    pages.set(SettingsPart::Desk, "theme", "forest", None);
    let page = pages.set(SettingsPart::Desk, "zone", "Asia/Tokyo", None);

    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, "zone").as_deref(), Some("Asia/Tokyo"));
    for row in ["commands", "login"] {
        assert_eq!(value_of(&page, row), SettingsValue::Switch { on: false });
    }
    let kept = Settings::load(&pages.path).expect("settings");
    assert!(kept.commands_ask);
    let window = kept.window.expect("the look");
    assert_eq!(window.theme.as_deref(), Some("forest"));
    assert_eq!(window.look.as_deref(), Some("dark"));
    let own = pages.set(SettingsPart::Desk, "zone", "", None);
    assert_eq!(text_of(&own, "zone").as_deref(), Some(""));
}

#[test]
fn a_browser_path_is_kept_only_when_it_names_a_file() {
    let pages = pages();
    let program = pages.path.with_file_name("chrome");
    std::fs::create_dir_all(program.parent().expect("a folder")).expect("the folder");
    std::fs::write(&program, "").expect("the program");
    let program = program.display().to_string();

    let quoted = format!("\"{program}\"");
    let kept = pages.set(SettingsPart::Desk, "browser", &quoted, None);
    assert_eq!(text_of(&kept, "browser"), Some(program.clone()));

    let refused = pages.set(SettingsPart::Desk, "browser", "nowhere", None);
    assert_eq!(
        refused.note.as_deref(),
        Some(words().settings.browser_not_a_file)
    );
    assert_eq!(text_of(&refused, "browser"), Some(program));
}
