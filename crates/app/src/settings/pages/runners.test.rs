use dotori_link::window::RanTone;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;

use crate::settings::SubSessionSettings;

use super::super::Pages;
use super::super::tests::pages;
use super::*;

const OWN: &str = "claude-code-1";

fn signed_in(_: RunnerKind, _: Option<&Path>, account: Option<&Path>, _: &[String]) -> Status {
    match account {
        Some(_) => Status::SignedOut {
            version: String::from("2.0"),
        },
        None => Status::Ready {
            version: String::from("2.0"),
            account: Some(String::from("owner@example.com")),
            plan: Some(String::from("max")),
        },
    }
}

fn one_model(_: RunnerKind, _: Option<&Path>, _: Option<&Path>, _: &[String]) -> Vec<Model> {
    vec![Model {
        value: String::from("sonnet"),
        label: String::from("Sonnet"),
    }]
}

fn answering() -> Pages {
    let mut pages = pages();
    pages.runners = Arc::new(Runners::reading(&pages.home, signed_in, one_model));
    pages
}

fn runner(id: &str, label: &str) -> ProviderSettings {
    ProviderSettings {
        id: id.to_owned(),
        label: label.to_owned(),
        kind: RunnerKind::ClaudeCode,
        command: Some(PathBuf::from("/opt/claude")),
        model: Some(String::from("sonnet")),
        account: Some(OWN.to_owned()),
        skip_permissions: false,
    }
}

fn keep(pages: &Pages, providers: Vec<ProviderSettings>) {
    Settings::change_part(&pages.path, PART, |settings| {
        settings.sub_sessions = Some(SubSessionSettings { providers });
    })
    .expect("saved");
}

fn kept(pages: &Pages) -> Vec<ProviderSettings> {
    providers(&Settings::load(&pages.path).expect("settings")).to_vec()
}

fn set(pages: &Pages, row: &str, value: &str) -> SettingsPage {
    pages.set(SettingsPart::SubSessions, row, value, None)
}

fn read(page: &SettingsPage) -> (Vec<Runner>, Option<RunnerForm>) {
    match &page.rows[..] {
        [
            SettingsRow {
                value: SettingsValue::Runners { items, form, .. },
                ..
            },
        ] => (items.clone(), form.as_deref().cloned()),
        rows => panic!("{rows:?}"),
    }
}

fn form(page: &SettingsPage) -> RunnerForm {
    read(page).1.expect("a form")
}

fn settled(pages: &Pages) -> SettingsPage {
    while pages.settle(SettingsPart::SubSessions) {}
    pages.page(SettingsPart::SubSessions)
}

#[test]
fn a_runner_is_shown_at_once_and_its_sign_in_and_model_follow() {
    let pages = answering();
    let mut unsigned = runner("a", "Mine");
    unsigned.account = None;
    keep(&pages, vec![unsigned]);

    let (items, _) = read(&pages.page(SettingsPart::SubSessions));
    assert_eq!(items[0].label, "Mine");
    assert_eq!((&items[0].model, &items[0].state), (&None, &None));

    let (items, _) = read(&settled(&pages));
    assert_eq!(items[0].model.as_deref(), Some("Sonnet"));
    assert_eq!(items[0].account, "owner@example.com");
    assert_eq!(
        items[0].state.as_ref().expect("a state").tone,
        RanTone::Quiet
    );
}

#[test]
fn a_new_runner_is_kept_once_it_is_saved_under_a_name_no_other_has() {
    let pages = answering();
    let name = RunnerKind::Codex.name();
    keep(&pages, vec![runner("a", name)]);

    let opened = form(&set(&pages, "open", "new:codex"));
    assert_eq!(opened.label, format!("{name} 2"));
    set(&pages, "name", name);
    let refused = form(&set(&pages, "save", ""));
    assert_eq!(
        refused.note.as_deref(),
        Some(words().settings.provider_label_problem)
    );
    assert_eq!(kept(&pages).len(), 1);

    set(&pages, "name", " Second ");
    set(&pages, "skip", "on");
    assert_eq!(read(&set(&pages, "save", "")).1, None);
    let added = &kept(&pages)[1];
    assert_eq!(
        (added.label.as_str(), added.kind),
        ("Second", RunnerKind::Codex)
    );
    assert!(added.skip_permissions);
    assert_eq!((&added.model, &added.account), (&None, &None));
}

#[test]
fn a_changed_runner_keeps_its_program_and_its_place() {
    let pages = answering();
    keep(&pages, vec![runner("a", "One"), runner("b", "Two")]);

    let opened = form(&set(&pages, "open", "a"));
    let accounts = opened.accounts.expect("accounts");
    assert_eq!(accounts.len(), 2);
    assert!(accounts[1].chosen);
    set(&pages, "model", "");
    set(&pages, "account", "");
    set(&pages, "save", "");

    let kept = kept(&pages);
    assert_eq!(
        kept[0],
        ProviderSettings {
            model: None,
            account: None,
            ..runner("a", "One")
        }
    );
    assert_eq!(kept[1], runner("b", "Two"));
}

#[test]
fn only_an_account_the_form_lists_can_be_chosen_or_removed() {
    let pages = answering();
    let folder = pages.home.account("../away");
    std::fs::create_dir_all(&folder).expect("folder");
    keep(&pages, vec![runner("a", "One")]);
    set(&pages, "open", "a");

    for row in ["account", "forget"] {
        assert_eq!(
            set(&pages, row, "../away").note.as_deref(),
            Some(words().settings.not_on_phone)
        );
    }
    set(&pages, "login", "../away");
    assert_eq!(form(&pages.page(SettingsPart::SubSessions)).login, None);
    assert!(folder.exists());
}

#[test]
fn an_account_removed_leaves_the_runners_that_used_it_on_the_usual_one() {
    let pages = answering();
    std::fs::create_dir_all(pages.home.account(OWN)).expect("folder");
    keep(&pages, vec![runner("a", "One")]);
    set(&pages, "open", "a");

    let accounts = form(&set(&pages, "forget", OWN))
        .accounts
        .expect("accounts");

    assert_eq!(accounts.len(), 1);
    assert!(accounts[0].chosen);
    assert_eq!(kept(&pages)[0].account, None);
    assert!(!pages.home.account(OWN).exists());
}

#[test]
fn a_removed_runner_closes_its_form() {
    let pages = answering();
    keep(&pages, vec![runner("a", "One"), runner("b", "Two")]);
    set(&pages, "open", "a");

    let (items, form) = read(&set(&pages, "remove", "a"));

    assert_eq!(items.len(), 1);
    assert_eq!(form, None);
}
