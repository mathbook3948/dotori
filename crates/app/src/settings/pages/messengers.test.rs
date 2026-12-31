use dotori_connectors::channel::link::Block;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;

use crate::settings::SLACK_APP_KEY;
use crate::settings::SLACK_BOT_KEY;
use crate::settings::TELEGRAM_KEY;

use super::super::tests::pages;
use super::super::tests::text_of;
use super::*;

fn set(pages: &Pages, row: &str, value: &str) -> SettingsPage {
    pages.set(SettingsPart::Messengers, row, value, None)
}

fn kept(pages: &Pages) -> Settings {
    Settings::load(&pages.path).expect("settings")
}

fn ids(page: &SettingsPage) -> Vec<&str> {
    page.rows.iter().map(|row| row.id.as_str()).collect()
}

fn token(pages: &Pages, name: &str) -> Option<String> {
    pages
        .vault
        .get(name)
        .expect("vault")
        .map(|token| token.expose().clone())
}

fn with_telegram(pages: &Pages) {
    set(pages, "telegram", "on");
    set(pages, "telegram:owner", "42");
    set(pages, &format!("telegram:{TELEGRAM_KEY}"), "123:abc");
}

#[test]
fn a_messenger_that_is_off_is_only_a_switch_and_one_that_is_on_asks_for_what_it_needs() {
    let pages = pages();

    let page = pages.page(SettingsPart::Messengers);
    assert_eq!(ids(&page), ["slack", "telegram", "discord"]);

    let page = set(&pages, "slack", "on");
    assert_eq!(page.note, None);
    assert_eq!(
        ids(&page),
        [
            "slack",
            "slack:steps",
            "slack:owner",
            "slack:SLACK_APP_TOKEN",
            "slack:SLACK_BOT_TOKEN",
            "telegram",
            "discord",
        ]
    );
    assert_eq!(kept(&pages).slack, None);
}

#[test]
fn a_messenger_is_kept_only_once_nothing_it_needs_is_missing() {
    let pages = pages();
    let said = &words().settings;
    set(&pages, "slack", "on");

    let page = set(&pages, &format!("slack:{SLACK_APP_KEY}"), "xapp-1");
    assert_eq!(
        page.note,
        Some((said.channel_missing)(
            "Slack",
            &[said.missing_bot_token, said.missing_member_id]
        ))
    );
    assert_eq!(token(&pages, SLACK_APP_KEY), None);

    set(&pages, &format!("slack:{SLACK_BOT_KEY}"), "xoxb-1");
    let page = set(&pages, "slack:owner", "nobody");
    assert_eq!(page.note.as_deref(), Some(said.slack_owner_shape));
    assert_eq!(text_of(&page, "slack:owner").as_deref(), Some("nobody"));
    assert_eq!(kept(&pages).slack, None);

    let page = set(&pages, "slack:owner", "u012ab3cd");
    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, "slack:owner").as_deref(), Some("U012AB3CD"));
    assert!(kept(&pages).slack.is_some());
    assert_eq!(token(&pages, SLACK_APP_KEY).as_deref(), Some("xapp-1"));
    assert_eq!(token(&pages, SLACK_BOT_KEY).as_deref(), Some("xoxb-1"));
}

#[test]
fn turning_a_messenger_off_drops_its_token_and_turning_it_on_again_brings_it_back() {
    let pages = pages();
    with_telegram(&pages);
    assert!(kept(&pages).telegram.is_some());

    set(&pages, "telegram", "off");
    assert_eq!(kept(&pages).telegram, None);
    assert_eq!(token(&pages, TELEGRAM_KEY), None);

    let page = set(&pages, "telegram", "on");
    assert_eq!(text_of(&page, "telegram:owner").as_deref(), Some("42"));
    assert!(kept(&pages).telegram.is_some());
    assert_eq!(token(&pages, TELEGRAM_KEY).as_deref(), Some("123:abc"));
}

#[test]
fn a_token_already_kept_is_never_sent_and_leaving_its_field_empty_keeps_it() {
    let pages = pages();
    with_telegram(&pages);

    let page = set(&pages, &format!("telegram:{TELEGRAM_KEY}"), "");

    assert_eq!(token(&pages, TELEGRAM_KEY).as_deref(), Some("123:abc"));
    let said = serde_json::to_string(&page).expect("json");
    assert!(!said.contains("123:abc"), "{said}");
}

#[test]
fn a_messenger_that_lost_its_link_says_so_while_it_is_on() {
    let pages = pages();
    let blocked = Link::Blocked(Block::Token);
    pages
        .store
        .keep_channel_state("telegram", blocked)
        .expect("kept");
    let status = |page: &SettingsPage| {
        page.rows
            .iter()
            .find(|row| row.id == "telegram")
            .and_then(|row| row.status.clone())
    };
    assert_eq!(status(&pages.page(SettingsPart::Messengers)), None);

    with_telegram(&pages);

    let said = status(&pages.page(SettingsPart::Messengers)).expect("a status");
    assert_eq!(said.tone, ConnectorTone::Danger);
    assert_eq!(
        Some(said.text.as_str()),
        (words().settings.channel_link)(blocked)
    );
}

#[test]
fn a_row_no_messenger_has_is_refused() {
    let pages = pages();

    for row in ["irc", "slack:TELEGRAM_BOT_TOKEN", "slack:steps"] {
        assert_eq!(
            set(&pages, row, "x").note.as_deref(),
            Some(words().settings.not_on_phone),
            "{row}"
        );
    }
}
