use dotori_connectors::sandbox::Blocked;
use dotori_core::llm::Failure;
use jiff::civil::Weekday;
use jiff::civil::date;

use super::*;
use crate::sandbox::Failure as SandboxFailure;

fn hangul(text: &str) -> bool {
    text.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
}

const FAILURES: [Failure; 6] = [
    Failure::Key,
    Failure::Missing,
    Failure::Busy,
    Failure::Unreachable,
    Failure::Unfinished,
    Failure::Other,
];

const THEMES: [&str; 5] = ["acorn", "graphite", "paper", "forest", "indigo"];

fn functions_in(words: &Words) -> usize {
    let shown = format!("{words:?}");
    shown.matches("0x").count()
}

fn every_function(words: &Words) -> Vec<(&'static str, String)> {
    let (chat, common, memory, onboarding, pcs, routines, screen, settings) = (
        &words.chat,
        &words.common,
        &words.memory,
        &words.onboarding,
        &words.pcs,
        &words.routines,
        &words.screen,
        &words.settings,
    );
    let mut said = vec![
        ("chat.asking", (chat.asking)("Dotori")),
        ("chat.also_sent", (chat.also_sent)("Telegram")),
        ("chat.sent_to", (chat.sent_to)("Slack")),
        ("chat.sent_from", (chat.sent_from)("Slack")),
        ("chat.asking_to_erase", (chat.asking_to_erase)("Dotori")),
        ("chat.related_records", (chat.related_records)(2)),
        ("chat.more_records", (chat.more_records)(3)),
        ("chat.in_browser_hint", (chat.in_browser_hint)()),
        ("chat.closed", (chat.closed)()),
        ("chat.unreachable", (chat.unreachable)()),
        ("chat.not_connected", (chat.not_connected)()),
        ("chat.other_build", (chat.other_build)()),
        ("chat.input_card_on_pc", (chat.input_card_on_pc)()),
        ("chat.rest_on_pc", (chat.rest_on_pc)()),
        ("chat.log_in_to", (chat.log_in_to)("example.com")),
        ("chat.say_to", (chat.say_to)()),
        ("chat.cut_note", (chat.cut_note)(700)),
        ("chat.thread", (chat.thread)("general")),
        (
            "chat.decided_by",
            [true, false]
                .map(|allowed| (chat.decided_by)("Minji", allowed))
                .join(" "),
        ),
        ("chat.retried_by", (chat.retried_by)("Minji")),
        (
            "chat.failure_reason",
            FAILURES
                .map(|failure| (chat.failure_reason)(failure))
                .join(" "),
        ),
        (
            "chat.failure_reason_away",
            FAILURES
                .into_iter()
                .filter_map(|failure| (chat.failure_reason_away)(failure))
                .collect::<Vec<_>>()
                .join(" "),
        ),
        (
            "chat.card_on_pc",
            [true, false]
                .map(|log_in| (chat.card_on_pc)("example.com", log_in))
                .join(" "),
        ),
        (
            "chat.log_in_with_kept",
            (chat.log_in_with_kept)("example.com", "Example"),
        ),
        (
            "chat.log_in_note",
            (chat.log_in_note)("Dotori", "example.com", "/login"),
        ),
        ("chat.log_in_as", (chat.log_in_as)("minji")),
        ("common.onboarding_title", (common.onboarding_title)()),
        ("common.browser_title", (common.browser_title)()),
        (
            "common.theme",
            THEMES.map(|name| (common.theme)(name)).join(" "),
        ),
        ("onboarding.hello", (onboarding.hello)()),
        ("onboarding.key_use", (onboarding.key_use)()),
        ("onboarding.elsewhere_hint", (onboarding.elsewhere_hint)()),
        ("onboarding.join_failed", (onboarding.join_failed)()),
        ("onboarding.joined", (onboarding.joined)("laptop")),
        ("onboarding.received", (onboarding.received)("laptop")),
        (
            "onboarding.join_here_failed",
            (onboarding.join_here_failed)("locked"),
        ),
        ("pcs.invite_left", (pcs.invite_left)(10)),
        ("pcs.dropped", (pcs.dropped)(2)),
        ("pcs.joined", (pcs.joined)("laptop")),
        ("routines.caption", (routines.caption)()),
        (
            "routines.weekday_short",
            [
                Weekday::Monday,
                Weekday::Tuesday,
                Weekday::Wednesday,
                Weekday::Thursday,
                Weekday::Friday,
                Weekday::Saturday,
                Weekday::Sunday,
            ]
            .map(|day| (routines.weekday_short)(day))
            .join(" "),
        ),
        ("routines.once", (routines.once)(date(2026, 12, 24), "8:00")),
        ("routines.month_days", (routines.month_days)(&[1, 15, -1])),
        (
            "routines.month_weekday",
            (routines.month_weekday)(-1, Weekday::Friday),
        ),
        ("routines.every_weeks", (routines.every_weeks)(2, "mon")),
        (
            "routines.every_minutes",
            [1, 15, 60, 120]
                .map(|minutes| (routines.every_minutes)(minutes))
                .join(" "),
        ),
        ("routines.between", (routines.between)("9:00", "15:30")),
        ("routines.until", (routines.until)(date(2027, 1, 31))),
        ("routines.sent_to", (routines.sent_to)("Telegram")),
        ("routines.check_failed", (routines.check_failed)("no price")),
        ("routines.broken", (routines.broken)("price")),
        (
            "routines.short_day",
            (routines.short_day)(date(2026, 12, 24)),
        ),
        ("routines.stopped", (routines.stopped)("price", 3)),
        (
            "routines.day_this_year",
            (routines.day_this_year)(date(2026, 11, 2)),
        ),
        (
            "routines.day_other_year",
            (routines.day_other_year)(date(2025, 11, 2)),
        ),
        (
            "routines.clock",
            [(0, 5), (12, 0), (15, 7)]
                .map(|(hour, minute)| (routines.clock)(hour, minute))
                .join(" "),
        ),
        ("screen.agent", (screen.agent)()),
        ("screen.owner", (screen.owner)()),
        ("screen.idle", (screen.idle)()),
        ("screen.page_connecting", (screen.page_connecting)()),
        ("screen.page_empty", (screen.page_empty)()),
        ("screen.asks", (screen.asks)("a code")),
        ("memory.about", (memory.about)()),
        ("memory.overview", (memory.overview)(87, 4)),
        ("settings.model_about", (settings.model_about)()),
        (
            "settings.account_signed_in_with",
            (settings.account_signed_in_with)("ChatGPT"),
        ),
        ("settings.browser_about", (settings.browser_about)()),
        ("settings.name_too_long", (settings.name_too_long)(20)),
        ("settings.elsewhere_about", (settings.elsewhere_about)()),
        ("settings.slack_about", (settings.slack_about)()),
        ("settings.telegram_about", (settings.telegram_about)()),
        ("settings.discord_about", (settings.discord_about)()),
        ("settings.search_about", (settings.search_about)()),
        (
            "settings.instructions_about",
            (settings.instructions_about)(),
        ),
        (
            "settings.instruction_too_long",
            (settings.instruction_too_long)(300),
        ),
        (
            "settings.capacity_range",
            (settings.capacity_range)(1_000_000),
        ),
        (
            "settings.channel_missing",
            (settings.channel_missing)("Slack", &[settings.missing_bot_token]),
        ),
        (
            "settings.connector_add_named",
            (settings.connector_add_named)("GitHub"),
        ),
        (
            "settings.connector_name_taken",
            (settings.connector_name_taken)("mail"),
        ),
        (
            "settings.connector_failed",
            (settings.connector_failed)("the program ended"),
        ),
        (
            "settings.connector_login_failed",
            (settings.connector_login_failed)("the browser did not come back"),
        ),
        (
            "onboarding.sandbox_failure",
            [
                SandboxFailure::Refused,
                SandboxFailure::NoPrompt,
                SandboxFailure::NoBubblewrap,
                SandboxFailure::NoAppArmor,
                SandboxFailure::NoNamespaces,
                SandboxFailure::StillOff,
                SandboxFailure::UnsafePlace,
                SandboxFailure::Other,
            ]
            .map(|failure| (onboarding.sandbox_failure)(failure))
            .join(" "),
        ),
        (
            "onboarding.sandbox_blocked_why",
            [Blocked::WorkNotPlain, Blocked::Failed]
                .map(|blocked| (onboarding.sandbox_blocked_why)(blocked))
                .join(" "),
        ),
    ];
    said.push(("every string", format!("{words:?}")));
    said
}

#[test]
fn the_english_strings_carry_no_korean() {
    let english = of(Language::English);
    let name = crate::window::identity::name();

    for (field, text) in every_function(english) {
        assert!(!hangul(&text.replace(&name, "")), "{field}: {text}");
    }
}

#[test]
fn no_string_calls_the_assistant_dotori_in_lowercase() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        let fixed = format!("{words:?}");
        assert!(
            !fixed.contains("dotori"),
            "a fixed string says dotori: {fixed}"
        );
        for (field, text) in every_function(words) {
            assert!(!text.contains("dotori"), "{field}: {text}");
        }
    }
}

#[test]
fn every_function_in_the_tables_is_called_by_the_check() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        assert_eq!(
            every_function(words).len() - 1,
            functions_in(words),
            "a function added to the tables needs a line in every_function"
        );
    }
}

#[test]
fn every_theme_has_a_name_in_each_language() {
    for name in THEMES {
        assert_ne!(
            (KOREAN.common.theme)(name),
            (KOREAN.common.theme)("unknown")
        );
        assert_ne!(
            (ENGLISH.common.theme)(name),
            (ENGLISH.common.theme)("unknown")
        );
    }
}

#[test]
fn a_test_can_speak_either_language_whatever_the_locale() {
    assert_eq!(speak(Language::English).chat.allow, "Allow");
    assert_eq!(words().chat.allow, "Allow");
    assert_eq!(speak(Language::Korean).chat.allow, "허락");
    assert_eq!(words().chat.allow, "허락");
}

#[test]
fn a_channel_names_every_missing_field_with_the_right_particles() {
    let said = &crate::words::settings::KOREAN;
    assert_eq!(
        (said.channel_missing)("Slack", &[said.missing_app_token, said.missing_member_id]),
        "Slack을 쓰려면 앱 토큰, 내 멤버 ID를 넣어 주세요."
    );
    assert_eq!(
        (said.channel_missing)("Discord", &[said.missing_bot_token]),
        "Discord를 쓰려면 봇 토큰을 넣어 주세요."
    );
    let said = &crate::words::settings::ENGLISH;
    assert_eq!(
        (said.channel_missing)(
            "Slack",
            &[
                said.missing_app_token,
                said.missing_bot_token,
                said.missing_member_id
            ]
        ),
        "To use Slack, enter the app token, the bot token and your member ID."
    );
}
