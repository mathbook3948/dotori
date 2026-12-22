use std::sync::Arc;

use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;

use crate::provider_status::LoginTrouble;
use crate::provider_status::Model;

use super::super::tests::Folder;
use super::super::tests::pages;
use super::super::tests::text_of;
use super::*;

fn looking() -> (Folder, Pages) {
    let (folder, mut pages) = pages();
    let ways = &mut Arc::get_mut(&mut pages.lookups).expect("one owner").ways;
    ways.status = |runs, _| match (&runs.account, runs.kind) {
        (Some(_), _) => Status::Ready {
            version: String::from("2.0"),
            account: Some(String::from("mina@example.com")),
            plan: None,
        },
        (None, RunnerKind::ClaudeCode) => Status::SignedOut {
            version: String::from("2.0"),
        },
        (None, _) => Status::Present {
            version: String::from("1.0"),
        },
    };
    ways.models = |_, _| {
        vec![Model {
            value: String::from("fast"),
            label: String::from("Fast one"),
        }]
    };
    (folder, pages)
}

fn set(pages: &Pages, row: &str, value: &str) -> SettingsPage {
    pages.set(SettingsPart::SubSessions, row, value, None)
}

fn runners(pages: &Pages) -> Vec<ProviderSettings> {
    Settings::load(&pages.path)
        .expect("settings")
        .sub_sessions
        .unwrap_or_default()
        .providers
}

fn row_of<'a>(page: &'a SettingsPage, field: &str, id: &str) -> Option<&'a SettingsRow> {
    let id = format!("{field}:{id}");
    page.rows.iter().find(|row| row.id == id)
}

#[test]
fn a_phone_adds_names_and_removes_runners_as_the_window_does() {
    let (_folder, pages) = looking();

    set(&pages, ADD, "codex");
    let page = set(&pages, ADD, "codex");
    let ids: Vec<String> = runners(&pages)
        .into_iter()
        .map(|runner| runner.id)
        .collect();
    let groups: Vec<&str> = page.rows.iter().map(|row| row.group.as_str()).collect();
    assert!(groups.contains(&"Codex") && groups.contains(&"Codex 2"));

    let taken = set(&pages, &format!("{NAME}:{}", ids[1]), "codex");
    assert_eq!(
        taken.note.as_deref(),
        Some(words().settings.provider_label_problem)
    );
    set(&pages, &format!("{NAME}:{}", ids[1]), " 회사 ");
    assert_eq!(runners(&pages)[1].label, "회사");

    set(&pages, &format!("{REMOVE}:{}", ids[0]), "");
    let left = runners(&pages);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, ids[1]);
    assert!(set(&pages, ADD, "unknown").note.is_some());
    assert!(set(&pages, &format!("{NAME}:gone"), "x").note.is_none());
    assert_eq!(runners(&pages), left);
}

#[test]
fn the_state_and_the_models_of_a_runner_come_after_the_page() {
    let (_folder, pages) = looking();
    let first = set(&pages, ADD, "opencode");
    let id = runners(&pages)[0].id.clone();
    assert_eq!(
        row_of(&first, NAME, &id).and_then(|row| row.under.clone()),
        None
    );

    assert!(pages.settle(SettingsPart::SubSessions));
    let looked = pages.page(SettingsPart::SubSessions);
    assert!(
        row_of(&looked, NAME, &id)
            .and_then(|row| row.under.as_deref())
            .is_some_and(|under| under.starts_with(words().settings.account_present))
    );
    assert!(row_of(&looked, ACCOUNT, &id).is_none());

    assert!(pages.settle(SettingsPart::SubSessions));
    assert!(!pages.settle(SettingsPart::SubSessions));
    let model = format!("{MODEL}:{id}");
    let page = set(&pages, &model, "fast");
    assert_eq!(text_of(&page, &model).as_deref(), Some("fast"));
    assert!(matches!(
        row_of(&page, MODEL, &id).map(|row| &row.value),
        Some(SettingsValue::Choice { options, .. }) if options.len() == 2
    ));
    assert_eq!(runners(&pages)[0].model.as_deref(), Some("fast"));
}

#[test]
fn a_runner_signs_in_only_with_an_account_this_pc_keeps_and_a_failed_start_says_why() {
    let (_folder, mut pages) = looking();
    Arc::get_mut(&mut pages.lookups)
        .expect("one owner")
        .ways
        .sign_in = |_, _| Err(LoginTrouble::Missing);
    set(&pages, ADD, "claude-code");
    let id = runners(&pages)[0].id.clone();
    provider_status::remember(
        &pages.home,
        RunnerKind::ClaudeCode,
        "claude-1",
        &Status::Ready {
            version: String::new(),
            account: Some(String::from("mina@example.com")),
            plan: None,
        },
    );
    let account = format!("{ACCOUNT}:{id}");

    assert!(set(&pages, &account, "claude-unknown").note.is_some());
    let page = set(&pages, &account, "claude-1");
    assert_eq!(page.note, None);
    assert_eq!(runners(&pages)[0].account.as_deref(), Some("claude-1"));

    set(&pages, &account, "");
    pages.settle(SettingsPart::SubSessions);
    let signed_out = pages.page(SettingsPart::SubSessions);
    assert!(row_of(&signed_out, SIGN_IN, &id).is_some());
    let page = set(&pages, &format!("{SIGN_IN}:{id}"), "");
    assert_eq!(
        page.note.as_deref(),
        Some(words().settings.account_login_missing)
    );
}
