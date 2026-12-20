use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsValue;

use super::*;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pages() -> (Folder, Pages) {
    let folder = std::env::temp_dir().join(format!(
        "dotori-pages-{}-{}",
        std::process::id(),
        uuid::Uuid::now_v7()
    ));
    std::fs::create_dir_all(&folder).expect("folder");
    let pages = Pages::new(&Home {
        root: folder.clone(),
    });
    (Folder(folder), pages)
}

fn text_of(page: &SettingsPage, row: &str) -> Option<String> {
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
    let (_folder, pages) = pages();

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
    let (_folder, pages) = pages();

    pages.set(SettingsPart::General, ASSISTANT, "  밤톨 ");
    pages.set(SettingsPart::General, PC, "서재");
    let page = pages.set(SettingsPart::General, LANGUAGE, "en");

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
    let (_folder, pages) = pages();
    let long = "가".repeat(ASSISTANT_NAME_LONGEST + 1);

    let page = pages.set(SettingsPart::General, ASSISTANT, &long);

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
    let (_folder, pages) = pages();

    let page = pages.set(SettingsPart::Instructions, INSTRUCTIONS, "존댓말로 말해 줘");
    let refused = pages.set(
        SettingsPart::Instructions,
        INSTRUCTIONS,
        &"가".repeat(instructions::MAX_LENGTH + 1),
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
    let (_folder, pages) = pages();

    let page = pages.set(SettingsPart::General, "browser", "/bin/true");

    assert_eq!(page.note.as_deref(), Some(words().settings.not_on_phone));
}

#[test]
fn a_phone_changes_the_models_and_keeps_a_new_key_without_ever_reading_it() {
    let (_folder, pages) = pages();

    let before = pages.page(SettingsPart::Model);
    pages.set(SettingsPart::Model, CHAT_MODEL, "claude-opus-5-5");
    let page = pages.set(SettingsPart::Model, API_KEY, " sk-ant-new ");

    assert!(matches!(
        before
            .rows
            .iter()
            .find(|row| row.id == API_KEY)
            .map(|row| &row.value),
        Some(SettingsValue::Secret { set: false })
    ));
    assert!(matches!(
        page.rows
            .iter()
            .find(|row| row.id == API_KEY)
            .map(|row| &row.value),
        Some(SettingsValue::Secret { set: true })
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
    let (_folder, pages) = pages();
    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = ModelSettings::Openai {
            model: String::from("gpt-5"),
            base_url: None,
            max_tokens: None,
            context_window: None,
            summary_model: None,
        };
    })
    .expect("saved");

    let page = pages.set(SettingsPart::Model, CHAT_MODEL, "  ");

    assert_eq!(
        page.note.as_deref(),
        Some(words().settings.openai_needs_model)
    );
    assert_eq!(text_of(&page, CHAT_MODEL).as_deref(), Some("gpt-5"));
}

#[test]
fn the_about_part_says_the_version_and_the_vault_part_only_names() {
    let (_folder, pages) = pages();
    secrets::keep(
        &pages.vault,
        "bank",
        "hunter2",
        &[String::from("bank.example")],
    )
    .expect("kept");

    let about = pages.page(SettingsPart::About);
    let vault = pages.page(SettingsPart::Vault);

    assert!(matches!(
        about.rows.first().map(|row| &row.value),
        Some(SettingsValue::Shown { text }) if text == about::VERSION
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
fn a_phone_makes_a_connector_ask_before_each_call_and_sees_only_messengers_turned_on() {
    let (_folder, pages) = pages();
    Settings::change_part(&pages.path, CONNECTORS, |settings| {
        settings.mcp = vec![super::super::RelaySettings {
            name: String::from("notion"),
            url: Some(String::from("https://mcp.notion.example")),
            ..super::super::RelaySettings::default()
        }];
    })
    .expect("saved");
    Settings::change_part(&pages.path, "telegram", |settings| {
        settings.telegram = Some(super::super::TelegramSettings::default());
    })
    .expect("saved");

    let page = pages.set(SettingsPart::Connectors, "ask:notion", "on");

    assert_eq!(page.note, None);
    let ids: Vec<&str> = page.rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["telegram", "ask:notion"]);
    assert!(matches!(
        page.rows[1].value,
        SettingsValue::Toggle { on: true }
    ));
    let kept = Settings::load(&pages.path).expect("settings");
    assert!(kept.mcp[0].ask);
}
