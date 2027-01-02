use dotori_connectors::channel::link::Block;
use dotori_connectors::channel::link::Link;
use dotori_connectors::sandbox::Blocked;
use dotori_core::llm::Failure;
use dotori_mcp::oauth::Snag;
use dotori_mcp::relay::Trouble;
use dotori_mcp::skills::Trouble as SkillTrouble;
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
    let (chat, common, memory, onboarding, pcs, routines, screen, settings, skills) = (
        &words.chat,
        &words.common,
        &words.memory,
        &words.onboarding,
        &words.pcs,
        &words.routines,
        &words.screen,
        &words.settings,
        &words.skills,
    );
    let mut said = vec![
        ("chat.also_sent", (chat.also_sent)("Telegram")),
        ("chat.sent_to", (chat.sent_to)("Slack")),
        ("chat.sent_from", (chat.sent_from)("Slack")),
        ("chat.waiting_cards", (chat.waiting_cards)(2)),
        ("chat.direct", (chat.direct)("Slack")),
        ("chat.thread", (chat.thread)("Slack #general")),
        ("chat.act_in", (chat.act_in)("KakaoTalk")),
        (
            "chat.act_press",
            (chat.act_press)(&(chat.act_in)("KakaoTalk"), "Family"),
        ),
        (
            "chat.act_double_click",
            (chat.act_double_click)(&(chat.act_in)("KakaoTalk"), "Family"),
        ),
        (
            "chat.act_spot",
            (chat.act_spot)(&(chat.act_in)("KakaoTalk")),
        ),
        (
            "chat.act_spot_double",
            (chat.act_spot_double)(&(chat.act_in)("KakaoTalk")),
        ),
        (
            "chat.act_key",
            (chat.act_key)(&(chat.act_in)("KakaoTalk"), "Message", "Enter"),
        ),
        (
            "chat.act_set_text",
            (chat.act_set_text)(&(chat.act_in)("KakaoTalk"), "Message"),
        ),
        (
            "chat.act_focus",
            (chat.act_focus)(&(chat.act_in)("KakaoTalk"), "Message"),
        ),
        (
            "chat.skill_origin_note",
            (chat.skill_origin_note)("https://example.com"),
        ),
        (
            "chat.routine_tool_label",
            [
                "read_file",
                "read_document",
                "read_desktop",
                "screenshot_desktop",
                "act_on_desktop",
                "read_page",
                "run_in_browser",
                "fill_login",
                "fetch_url",
                "search_memory",
                "search_web",
                "read_skill",
            ]
            .into_iter()
            .filter_map(chat.routine_tool_label)
            .collect::<Vec<_>>()
            .join("\n"),
        ),
        ("chat.related_records", (chat.related_records)(2)),
        ("chat.erase_count", (chat.erase_count)(2, 3)),
        ("chat.more_records", (chat.more_records)(3)),
        ("chat.in_browser_hint", (chat.in_browser_hint)()),
        ("chat.closed", (chat.closed)()),
        ("chat.unreachable", (chat.unreachable)()),
        ("chat.not_connected", (chat.not_connected)()),
        ("chat.other_build", (chat.other_build)()),
        ("chat.input_card_on_pc", (chat.input_card_on_pc)()),
        ("chat.only_owner", (chat.only_owner)("Mina")),
        ("chat.rest_on_pc", (chat.rest_on_pc)()),
        ("chat.keep_account", (chat.keep_account)("example.com")),
        ("chat.log_in_to", (chat.log_in_to)("example.com")),
        ("chat.pressed", (chat.pressed)("Next")),
        ("chat.filled", (chat.filled)("Wi-Fi")),
        ("chat.linked", (chat.linked)("example.com")),
        ("chat.lapsed", (chat.lapsed)("Wi-Fi")),
        (
            "chat.logged_in_with_kept",
            (chat.logged_in_with_kept)("example.com"),
        ),
        ("chat.login_declined", (chat.login_declined)("example.com")),
        ("chat.form_title", (chat.form_title)("todoist", false)),
        ("chat.form_hosts", (chat.form_hosts)("api.todoist.com")),
        ("chat.form_commands_at", (chat.form_commands_at)("10.0.0.8")),
        (
            "chat.form_replaces",
            (chat.form_replaces)("api.todoist.com"),
        ),
        ("chat.form_kept", (chat.form_kept)("todoist", false)),
        (
            "chat.grant_line",
            (chat.grant_line)("todoist", "api.todoist.com"),
        ),
        ("chat.connector_title", (chat.connector_title)("github")),
        ("chat.connector_kept", (chat.connector_kept)("github")),
        (
            "chat.job_step",
            (chat.job_step)(&dotori_core::sub_session::Step::Search(String::from(
                "weather",
            ))),
        ),
        ("chat.topic_instructions", (chat.topic_instructions)("work")),
        ("chat.job_handed", (chat.job_handed)("Dotori")),
        ("chat.job_count", (chat.job_count)(3)),
        ("chat.job_limited_today", (chat.job_limited_today)("5:00")),
        (
            "chat.job_limited_tomorrow",
            (chat.job_limited_tomorrow)("3:00"),
        ),
        ("chat.job_limited_on", (chat.job_limited_on)("12/9", "3:00")),
        ("chat.cut_note", (chat.cut_note)(700)),
        (
            "chat.decided_by",
            [true, false]
                .map(|allowed| (chat.decided_by)("Minji", allowed))
                .join("\n"),
        ),
        ("chat.retried_by", (chat.retried_by)("Minji")),
        (
            "chat.failure_reason",
            FAILURES
                .map(|failure| (chat.failure_reason)(failure))
                .join("\n"),
        ),
        (
            "chat.failure_reason_away",
            FAILURES
                .into_iter()
                .filter_map(|failure| (chat.failure_reason_away)(failure))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        (
            "chat.card_on_pc",
            [true, false]
                .map(|log_in| (chat.card_on_pc)("example.com", log_in))
                .join("\n"),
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
            THEMES.map(|name| (common.theme)(name)).join("\n"),
        ),
        ("onboarding.hello", (onboarding.hello)()),
        ("onboarding.key_use", (onboarding.key_use)()),
        ("onboarding.openai_key_use", (onboarding.openai_key_use)()),
        ("onboarding.elsewhere_hint", (onboarding.elsewhere_hint)()),
        ("onboarding.join_failed", (onboarding.join_failed)()),
        (
            "onboarding.join_here_failed",
            (onboarding.join_here_failed)("locked"),
        ),
        ("pcs.invite_left", (pcs.invite_left)(10)),
        ("pcs.link_left", (pcs.link_left)(10)),
        ("pcs.dropped", (pcs.dropped)(2)),
        ("pcs.joined", (pcs.joined)("laptop")),
        ("pcs.connected_through", (pcs.connected_through)("laptop")),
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
            .join("\n"),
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
                .join("\n"),
        ),
        ("routines.between", (routines.between)("9:00", "15:30")),
        ("routines.until", (routines.until)(date(2027, 1, 31))),
        ("routines.sent_to", (routines.sent_to)("Telegram")),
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
                .join("\n"),
        ),
        ("screen.page_connecting", (screen.page_connecting)()),
        ("screen.page_empty", (screen.page_empty)()),
        ("screen.asks", (screen.asks)("a code")),
        ("memory.learned_on", (memory.learned_on)(memory.recent, 2)),
        ("memory.overview", (memory.overview)(87, 4)),
        (
            "settings.account_signed_in_with",
            (settings.account_signed_in_with)("ChatGPT"),
        ),
        ("settings.name_too_long", (settings.name_too_long)(20)),
        ("settings.restore_ask", (settings.restore_ask)("15:20")),
        (
            "settings.restore_replaces",
            (settings.restore_replaces)("study, laptop"),
        ),
        (
            "settings.backup_made",
            (settings.backup_made)("/home/sora/backup.zip"),
        ),
        ("settings.elsewhere_about", (settings.elsewhere_about)()),
        ("settings.group_assistant", (settings.group_assistant)()),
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
            "settings.vault_id_taken",
            (settings.vault_id_taken)("minji@example.net"),
        ),
        (
            "settings.channel_link",
            [
                Link::Starting,
                Link::Up,
                Link::Retrying,
                Link::Blocked(Block::Token),
                Link::Blocked(Block::Permission),
                Link::Blocked(Block::ContentIntent),
                Link::Blocked(Block::Elsewhere),
                Link::Blocked(Block::Refused),
            ]
            .map(settings.channel_link)
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n"),
        ),
        (
            "settings.connector_failed",
            [
                Trouble::Unreached,
                Trouble::Refused(403),
                Trouble::Late,
                Trouble::Unspoken,
                Trouble::Other,
            ]
            .map(settings.connector_failed)
            .join("\n"),
        ),
        (
            "settings.connector_login_failed",
            [
                Snag::Unreached,
                Snag::Unusable,
                Snag::Ended,
                Snag::Late,
                Snag::Refused,
                Snag::Other,
            ]
            .map(settings.connector_login_failed)
            .join("\n"),
        ),
        (
            "settings.connector_not_added",
            [
                Snag::Unreached,
                Snag::Unusable,
                Snag::Ended,
                Snag::Late,
                Snag::Refused,
                Snag::Other,
            ]
            .map(settings.connector_not_added)
            .join("\n"),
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
            .join("\n"),
        ),
        (
            "onboarding.sandbox_blocked_why",
            [Blocked::WorkNotPlain, Blocked::Failed]
                .map(|blocked| (onboarding.sandbox_blocked_why)(blocked))
                .join("\n"),
        ),
    ];
    said.push(("skills.files", (skills.files)(3)));
    let usage = &words.usage;
    said.push(("usage.hour", (usage.hour)(9)));
    said.push(("usage.day", (usage.day)(date(2026, 12, 24))));
    #[cfg(target_os = "linux")]
    said.extend([
        ("server.joined", (words.server.joined)("laptop")),
        ("server.newest", (words.server.newest)("0.2.0")),
        ("server.fetching", (words.server.fetching)("0.2.0")),
        ("server.updated", (words.server.updated)("0.2.0")),
    ]);
    said.push(("usage.month_of", (usage.month_of)(date(2026, 12, 24))));
    said.push(("usage.tokens", (usage.tokens)(1_234_567)));
    said.push(("usage.total", (usage.total)(37_841_259)));
    said.push(("skills.about", (skills.about)()));
    let kinds = [
        SkillTrouble::Changed,
        SkillTrouble::Secret,
        SkillTrouble::Format,
        SkillTrouble::Other,
    ];
    said.push((
        "skills.save_failed",
        kinds.map(skills.save_failed).join("\n"),
    ));
    said.push((
        "skills.remove_failed",
        kinds.map(skills.remove_failed).join("\n"),
    ));
    said.push(("every string", format!("{words:?}")));
    said
}

fn fixed_strings(words: &Words) -> Vec<(String, String)> {
    strings_in(&format!("{words:?}"))
}

fn strings_in(shown: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut rest = shown;
    while let Some(at) = rest.find(": \"") {
        let name_from = rest[..at]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |before| before + 1);
        let name = rest[name_from..at].to_owned();
        let body = &rest[at + 3..];
        let mut escaped = false;
        let end = body
            .char_indices()
            .find(|&(_, c)| {
                let closes = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                closes
            })
            .map_or(body.len(), |(end, _)| end);
        found.push((name, body[..end].to_owned()));
        rest = &body[(end + 1).min(body.len())..];
    }
    found
}

#[test]
fn no_caption_says_what_an_empty_field_does() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        assert!(
            fixed_strings(words)
                .iter()
                .any(|(name, _)| name == "connector_name_hint"),
            "the fixed strings are read by name"
        );
        let functions = every_function(words)
            .into_iter()
            .map(|(name, text)| (name.to_owned(), text));
        for (name, text) in fixed_strings(words).into_iter().chain(functions) {
            let caption = name.ends_with("_hint") || name.ends_with("_about");
            let empty = text.contains("비워") || text.to_lowercase().contains("empty");
            assert!(
                !(caption && empty),
                "{name} says what an empty field does, which belongs in its placeholder: {text}"
            );
        }
    }
}

#[test]
fn an_optional_field_says_it_is_optional_instead_of_suggesting_what_to_put() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        let optional: Vec<(String, String)> = fixed_strings(words)
            .into_iter()
            .filter(|(name, _)| name == "optional" || name.ends_with("_optional"))
            .collect();
        assert!(
            optional.len() >= 2,
            "the placeholders of optional fields are read by name"
        );
        for (name, text) in optional {
            assert!(
                ["선택 사항", "Optional"].contains(&text.as_str()),
                "{name} is the placeholder of a field that may stay empty, so it says so: {text}"
            );
        }
    }
}

#[test]
fn a_way_to_go_on_is_suggested_rather_than_said_to_be_enough() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        let functions = every_function(words)
            .into_iter()
            .map(|(name, text)| (name.to_owned(), text));
        for (name, text) in fixed_strings(words).into_iter().chain(functions) {
            let enough = ["면 돼요", "면 되요", "면 됩니다"]
                .iter()
                .any(|said| text.contains(said));
            let lower = text.to_lowercase();
            let allowed = lower.contains("you can ") || lower.contains("you may ");
            assert!(
                !(enough || allowed),
                "{name} tells the owner what is enough or allowed instead of suggesting it: {text}"
            );
        }
    }
}

const OFFHAND: &str = include_str!("../../../../guards/offhand-words.txt");

#[test]
fn no_string_says_offhand_what_has_a_settled_word() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        let functions = every_function(words)
            .into_iter()
            .filter(|(name, _)| *name != "every string")
            .map(|(name, text)| (name.to_owned(), text));
        let offhand: Vec<String> = fixed_strings(words)
            .into_iter()
            .chain(functions)
            .flat_map(|(name, text)| {
                OFFHAND
                    .lines()
                    .map(|line| line.split_once(" = ").expect("a word and the one to use"))
                    .filter(|(said, _)| text.to_lowercase().contains(said))
                    .map(|(said, settled)| format!("{name} says {said}, not {settled}: {text}"))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert!(offhand.is_empty(), "{}", offhand.join("\n"));
    }
}

#[test]
fn a_button_that_removes_is_worded_with_its_question() {
    const TAKES_NOTHING_AWAY: [&str; 5] = [
        "asked_to_erase",
        "asked_to_remove_skill",
        "asked_to_remove_connector",
        "leave_group",
        "take_off",
    ];
    let words = of(Language::Korean);
    let mut elsewhere = format!("{words:?}");
    let removals = format!("{:?}", words.removals);
    assert!(elsewhere.contains(&removals));
    elsewhere = elsewhere.replace(&removals, "");
    for (name, text) in strings_in(&elsewhere) {
        assert!(
            TAKES_NOTHING_AWAY.contains(&name.as_str())
                || !["삭제", "제거", "해제", "초기화", "지우기", "끊기", "비우기"]
                    .iter()
                    .any(|verb| text.ends_with(verb)),
            "{name} names a button that removes something, so its words and its question go in \
             words/removals.rs and `removal::asks` draws it: {text}"
        );
    }
}

#[test]
fn no_korean_string_is_formal_or_a_bare_order() {
    let words = of(Language::Korean);
    let functions = every_function(words)
        .into_iter()
        .map(|(name, text)| (name.to_owned(), text));
    for (name, text) in fixed_strings(words).into_iter().chain(functions) {
        let formal = text.contains("니다");
        let bare_order = text
            .replace("안녕하세요", "")
            .replace("보세요", "")
            .replace("주세요", "")
            .contains("세요");
        assert!(
            !(formal || bare_order),
            "{name} is not in 해요체, or orders without 보세요 or 주세요: {text}"
        );
    }
}

#[test]
fn the_english_strings_carry_no_korean() {
    let english = of(Language::English);
    let name = crate::identity::name();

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
    assert_eq!(speak(Language::English).chat.allow, "Approve");
    assert_eq!(words().chat.allow, "Approve");
    assert_eq!(speak(Language::Korean).chat.allow, "승인");
    assert_eq!(words().chat.allow, "승인");
}

#[test]
fn a_channel_names_every_missing_field_with_the_right_particles() {
    let said = &crate::words::settings::KOREAN;
    assert_eq!(
        (said.channel_missing)("Slack", &[said.missing_app_token, said.missing_member_id]),
        "Slack을 사용하려면 앱 토큰, 내 멤버 ID를 입력해 주세요"
    );
    assert_eq!(
        (said.channel_missing)("Discord", &[said.missing_bot_token]),
        "Discord를 사용하려면 봇 토큰을 입력해 주세요"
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

#[test]
fn no_string_names_how_a_routine_works_inside() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        let functions = every_function(words)
            .into_iter()
            .map(|(name, text)| (name.to_owned(), text));
        for (name, text) in fixed_strings(words).into_iter().chain(functions) {
            let lower = text.to_lowercase();
            let script = text.contains("스크립트")
                || lower
                    .split(|c: char| !c.is_ascii_alphabetic())
                    .any(|word| word == "script" || word == "scripts");
            let file = lower.contains(".js");
            assert!(
                !(script || file),
                "{name} shows the owner how a routine works inside instead of what it does: {text}"
            );
        }
    }
}

#[test]
fn no_string_names_the_sandbox() {
    for language in [Language::Korean, Language::English] {
        let words = of(language);
        let functions = every_function(words)
            .into_iter()
            .filter(|(name, _)| *name != "every string")
            .map(|(name, text)| (name.to_owned(), text));
        for (name, text) in fixed_strings(words).into_iter().chain(functions) {
            let named = text.contains("샌드박스") || text.to_lowercase().contains("sandbox");
            assert!(
                !named,
                "{name} names the sandbox, which the owner never hears of: {text}"
            );
        }
    }
}

fn last_word(text: &str) -> &str {
    text.trim_end_matches(|c: char| !(hangul(&c.to_string()) || c.is_alphanumeric()))
        .rsplit(' ')
        .next()
        .unwrap_or_default()
}

fn ends_in_a_noun_made_from_a_verb(word: &str) -> bool {
    const ENDINGS: [&str; 7] = ["됨", "함", "짐", "뀜", "김", "음", "임"];
    const NAMES: [&str; 5] = ["다음", "처음", "낮음", "높음", "없음"];
    word == "중"
        || ENDINGS.iter().any(|end| word.ends_with(end))
            && !NAMES.iter().any(|name| word.ends_with(name))
}

#[test]
fn a_noun_made_from_a_verb_is_caught() {
    for said in [
        "로그인됨",
        "아직 연결되지 않음",
        "바뀜",
        "지워짐",
        "사용 중",
        "파일 고르는 중",
        "3분 전 끊김",
    ] {
        assert!(ends_in_a_noun_made_from_a_verb(last_word(said)), "{said}");
    }
    for said in [
        "이름",
        "지침",
        "다음",
        "높음",
        "없음",
        "로그인",
        "지금 쓰고 있어요",
        "새 파일",
        "(끝부분만 보여요)",
    ] {
        assert!(!ends_in_a_noun_made_from_a_verb(last_word(said)), "{said}");
    }
}

#[test]
fn no_korean_string_says_a_state_in_a_noun_made_from_a_verb() {
    let words = of(Language::Korean);
    let functions = every_function(words)
        .into_iter()
        .filter(|(name, _)| *name != "every string")
        .map(|(name, text)| (name.to_owned(), text));
    for (name, text) in fixed_strings(words).into_iter().chain(functions) {
        for piece in text.split([',', '\n', '(', ')']) {
            assert!(
                !ends_in_a_noun_made_from_a_verb(last_word(piece)),
                "{name} says a state as a noun, such as 로그인됨, where it should say it in 해요체, such as 로그인했어요: {text}"
            );
        }
    }
}

fn first_sentence(text: &str) -> &str {
    let first = text.split(". ").next().unwrap_or_default();
    first.trim_end_matches(['.', '?', ')'])
}

#[test]
fn every_korean_caption_note_and_failure_is_a_sentence_in_haeyo() {
    let words = of(Language::Korean);
    let functions = every_function(words)
        .into_iter()
        .map(|(name, text)| (name.rsplit('.').next().unwrap_or(name).to_owned(), text));
    let telling: Vec<(String, String)> = fixed_strings(words)
        .into_iter()
        .chain(functions)
        .filter(|(name, text)| {
            ["_about", "_failed", "_help", "_note"]
                .iter()
                .any(|end| name.ends_with(end))
                || text.starts_with('(')
        })
        .collect();
    assert!(
        telling.len() >= 10,
        "captions, notes and failures are read by name"
    );
    for (name, text) in telling {
        assert!(
            first_sentence(&text).ends_with('요'),
            "{name} tells the owner something, so it is a sentence that ends in 요: {text}"
        );
    }
}

#[test]
fn facts_say_the_sentence_first_and_its_values_in_parentheses() {
    assert_eq!(facts("로그인했어요", &["2.1.0"]), "로그인했어요 (2.1.0)");
    assert_eq!(
        facts("지금 쓰고 있어요", &["max", "", "2.1.0"]),
        "지금 쓰고 있어요 (max, 2.1.0)"
    );
    assert_eq!(facts("설치돼 있어요", &[""]), "설치돼 있어요");
    assert_eq!(facts("", &["max"]), "max");
    assert_eq!(facts("", &[]), "");
}

fn sentence_ends_inside(text: &str) -> bool {
    ["요. ", "요? "].iter().any(|end| text.contains(end))
}

#[test]
fn a_korean_string_of_one_sentence_has_no_period_and_one_of_several_ends_each() {
    let words = of(Language::Korean);
    let functions = every_function(words)
        .into_iter()
        .filter(|(name, _)| *name != "every string")
        .map(|(name, text)| (name.to_owned(), text));
    let wrong: Vec<String> = fixed_strings(words)
        .into_iter()
        .chain(functions)
        .filter(|(_, text)| {
            text.lines().any(|text| {
                let text = text.trim_end();
                if sentence_ends_inside(text) {
                    text.ends_with('요') || text.ends_with("요)")
                } else {
                    text.ends_with("요.")
                }
            })
        })
        .map(|(name, text)| format!("{name}: {text}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "a lone sentence ends without a period, and every sentence of several ends with one:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn token_counts_are_grouped_by_thousands() {
    assert_eq!(super::usage::grouped(0), "0");
    assert_eq!(super::usage::grouped(999), "999");
    assert_eq!(super::usage::grouped(1_000), "1,000");
    assert_eq!(super::usage::grouped(79_202_757), "79,202,757");
}

#[test]
fn token_totals_are_round_and_short() {
    let korean = super::usage::KOREAN.total;
    assert_eq!(korean(0), "0 토큰");
    assert_eq!(korean(9_999), "9,999 토큰");
    assert_eq!(korean(37_841_259), "3,784만 토큰");
    assert_eq!(korean(300_000_000), "3억 토큰");
    assert_eq!(korean(1_234_567_890), "12억 3,456만 토큰");
    let english = super::usage::ENGLISH.total;
    assert_eq!(english(999), "999 tokens");
    assert_eq!(english(1_000), "1K tokens");
    assert_eq!(english(37_841_259), "37.8M tokens");
    assert_eq!(english(2_050_000_000), "2B tokens");
}
