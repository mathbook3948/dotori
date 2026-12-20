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
    let pages = Pages::new(folder.join("settings.sqlite3"));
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
    assert_eq!(opened, [SettingsPart::General, SettingsPart::Instructions]);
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
