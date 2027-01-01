use dotori_core::llm::CheckError;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;

use crate::settings::ModelSettings;
use crate::settings::ProviderSettings;
use crate::settings::SubSessionSettings;
use crate::settings::served::Listed;

use super::super::tests::pages;
use super::super::tests::text_of;
use super::*;

const HERE: &str = "https://models.example.com/v1";
const ELSEWHERE: &str = "https://elsewhere.example.com/v1";

fn listing(list: fn(Asked) -> Listed) -> Pages {
    let mut pages = pages();
    std::sync::Arc::get_mut(&mut pages.lookups)
        .expect("one owner")
        .list = list;
    pages
}

fn set(pages: &Pages, row: &str, value: &str) -> SettingsPage {
    pages.set(SettingsPart::Model, row, value, None)
}

fn kept(pages: &Pages) -> Settings {
    Settings::load(&pages.path).expect("settings")
}

fn compatible(base_url: &str, model: &str) -> ModelSettings {
    ModelSettings::OpenaiCompatible {
        base_url: base_url.to_owned(),
        model: model.to_owned(),
        max_tokens: None,
        context_window: None,
        summary_context_window: None,
        effort: None,
        summary_model: None,
    }
}

fn ids(page: &SettingsPage) -> Vec<&str> {
    page.rows.iter().map(|row| row.id.as_str()).collect()
}

fn row_of<'a>(page: &'a SettingsPage, id: &str) -> &'a SettingsRow {
    page.rows.iter().find(|row| row.id == id).expect("a row")
}

#[test]
fn the_part_holds_what_the_settings_window_shows_for_the_models_under_the_same_names() {
    let pages = pages();
    let said = &words().settings;

    let page = pages.page(SettingsPart::Model);

    assert_eq!(
        ids(&page),
        [
            PROVIDER,
            ADDRESS,
            CHAT_MODEL,
            SUMMARY_MODEL,
            API_KEY,
            EFFORT,
            CONTEXT_WINDOW,
            SUMMARY_CONTEXT_WINDOW,
            MAX_TOKENS,
            "search:by",
            "search:model",
        ]
    );
    assert_eq!(row_of(&page, EFFORT).group, said.model_title);
    assert_eq!(row_of(&page, "search:by").group, said.search_title);
}

#[test]
fn a_provider_that_still_lacks_something_is_kept_only_once_it_is_whole() {
    let pages = listing(|_| Ok(vec![(String::from("local"), String::from("local"))]));
    set(&pages, CHAT_MODEL, "claude-opus-5-5");

    let chosen = set(&pages, PROVIDER, "openai_compatible");
    assert_eq!(chosen.note, None);
    assert_eq!(
        text_of(&chosen, PROVIDER).as_deref(),
        Some("openai_compatible")
    );
    assert_eq!(kept(&pages).model.provider(), Provider::Anthropic);

    set(&pages, ADDRESS, HERE);
    assert_eq!(kept(&pages).model.provider(), Provider::Anthropic);
    assert!(pages.settle(SettingsPart::Model));
    let whole = set(&pages, CHAT_MODEL, "local");
    assert_eq!(whole.note, None);
    assert_eq!(kept(&pages).model, compatible(HERE, "local"));

    let back = set(&pages, PROVIDER, "anthropic");
    assert_eq!(
        text_of(&back, CHAT_MODEL).as_deref(),
        Some("claude-opus-5-5")
    );
    assert_eq!(kept(&pages).model.chat_model(), "claude-opus-5-5");
}

#[test]
fn a_change_made_on_the_pc_meanwhile_ends_what_a_phone_began() {
    let pages = pages();
    set(&pages, PROVIDER, "openai_compatible");

    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = compatible(HERE, "from-the-pc");
    })
    .expect("saved");

    let page = pages.page(SettingsPart::Model);
    assert_eq!(text_of(&page, ADDRESS).as_deref(), Some(HERE));
    assert_eq!(text_of(&page, CHAT_MODEL).as_deref(), Some("from-the-pc"));
}

#[test]
fn a_kept_key_never_follows_an_address_to_another_place() {
    let pages = pages();
    let name = Provider::OpenaiCompatible.key_name();
    let key = || {
        pages
            .vault
            .get(name)
            .expect("vault")
            .map(|kept| kept.expose().clone())
    };
    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = compatible(HERE, "local");
    })
    .expect("saved");
    pages.vault.set(name, "sk-here", 1).expect("kept");

    set(&pages, ADDRESS, "https://models.example.com/v2");
    assert_eq!(key().as_deref(), Some("sk-here"));

    let page = set(&pages, ADDRESS, ELSEWHERE);

    assert_eq!(page.note, None);
    assert_eq!(kept(&pages).model, compatible(ELSEWHERE, "local"));
    assert_eq!(key(), None);
    assert!(matches!(
        row_of(&page, API_KEY).value,
        SettingsValue::Secret { set: false, .. }
    ));
}

#[test]
fn a_key_kept_before_never_reaches_a_first_address_but_one_typed_for_it_does() {
    let pages = pages();
    let name = Provider::OpenaiCompatible.key_name();
    pages.vault.set(name, "sk-old", 1).expect("kept");
    set(&pages, PROVIDER, "openai_compatible");

    set(&pages, ADDRESS, HERE);
    assert!(pages.vault.get(name).expect("vault").is_none());

    let fresh = super::super::tests::pages();
    set(&fresh, PROVIDER, "openai_compatible");
    set(&fresh, API_KEY, "sk-new");
    set(&fresh, ADDRESS, HERE);
    assert!(fresh.vault.get(name).expect("vault").is_some());
}

#[test]
fn an_address_that_would_send_a_key_in_the_clear_is_refused_with_the_windows_words() {
    let pages = pages();

    let page = set(&pages, ADDRESS, "http://models.example.com");

    assert_eq!(
        page.note.as_deref(),
        Some(words().settings.key_address_not_https)
    );
    assert_eq!(text_of(&page, ADDRESS).as_deref(), Some(""));
}

#[test]
fn sizes_are_whole_numbers_and_a_reply_fits_the_window() {
    let pages = pages();
    let said = &words().settings;

    let page = set(&pages, CONTEXT_WINDOW, "many");
    assert_eq!(
        page.note,
        Some((said.capacity_range)(LARGEST_CONTEXT_WINDOW))
    );
    set(&pages, CONTEXT_WINDOW, "128000");
    let page = set(&pages, MAX_TOKENS, "200000");
    assert_eq!(page.note.as_deref(), Some(said.reply_exceeds_window));
    assert_eq!(text_of(&page, MAX_TOKENS).as_deref(), Some(""));
    assert_eq!(text_of(&page, CONTEXT_WINDOW).as_deref(), Some("128000"));
    let page = set(&pages, CONTEXT_WINDOW, "");
    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, CONTEXT_WINDOW).as_deref(), Some(""));
}

#[test]
fn summary_context_window_is_validated_kept_and_cleared() {
    let pages = pages();
    let said = &words().settings;

    let page = set(&pages, SUMMARY_CONTEXT_WINDOW, "many");
    assert_eq!(
        page.note,
        Some((said.capacity_range)(LARGEST_CONTEXT_WINDOW))
    );
    assert_eq!(kept(&pages).model.summary_context_window(), None);

    let page = set(&pages, SUMMARY_CONTEXT_WINDOW, "80000");
    assert_eq!(page.note, None);
    assert_eq!(
        text_of(&page, SUMMARY_CONTEXT_WINDOW).as_deref(),
        Some("80000")
    );
    assert_eq!(kept(&pages).model.summary_context_window(), Some(80_000));

    let page = set(&pages, SUMMARY_CONTEXT_WINDOW, "8000");
    assert_eq!(page.note, None);
    assert_eq!(kept(&pages).model.summary_context_window(), Some(8_000));

    let page = set(&pages, SUMMARY_CONTEXT_WINDOW, "");
    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, SUMMARY_CONTEXT_WINDOW).as_deref(), Some(""));
    assert_eq!(kept(&pages).model.summary_context_window(), None);
}

#[test]
fn effort_is_set_and_cleared_on_openai_and_openai_compatible_pages() {
    let pages = pages();
    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = compatible(HERE, "qwen3");
    })
    .expect("saved");

    let page = pages.page(SettingsPart::Model);
    assert_eq!(text_of(&page, EFFORT).as_deref(), Some(""));

    let page = set(&pages, EFFORT, "none");
    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, EFFORT).as_deref(), Some("none"));
    assert!(matches!(
        kept(&pages).model,
        ModelSettings::OpenaiCompatible { ref effort, .. } if effort.as_deref() == Some("none")
    ));

    let page = set(&pages, EFFORT, "");
    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, EFFORT).as_deref(), Some(""));
    assert!(matches!(
        kept(&pages).model,
        ModelSettings::OpenaiCompatible { effort: None, .. }
    ));

    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = ModelSettings::Openai {
            model: String::from("gpt-6"),
            base_url: None,
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        };
    })
    .expect("saved");

    let page = set(&pages, EFFORT, "low");
    assert_eq!(page.note, None);
    assert_eq!(text_of(&page, EFFORT).as_deref(), Some("low"));
    assert!(matches!(
        kept(&pages).model,
        ModelSettings::Openai { ref effort, .. } if effort.as_deref() == Some("low")
    ));

    let page = set(&pages, EFFORT, "");
    assert_eq!(page.note, None);
    assert!(matches!(
        kept(&pages).model,
        ModelSettings::Openai { effort: None, .. }
    ));
}

#[test]
fn the_models_of_a_server_come_after_the_page_and_can_be_typed_when_it_lists_none() {
    let pages = listing(|asked| {
        if asked.address == HERE {
            Ok(vec![(String::from("m1"), String::from("m1"))])
        } else {
            Err(CheckError::NoAnswer)
        }
    });
    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = compatible(HERE, "m1");
    })
    .expect("saved");
    let said = &words().settings;

    let asking = pages.page(SettingsPart::Model);
    assert_eq!(
        row_of(&asking, CHAT_MODEL).under.as_deref(),
        Some(said.models_asking)
    );
    assert!(pages.settle(SettingsPart::Model));
    assert!(!pages.settle(SettingsPart::Model));
    let listed = pages.page(SettingsPart::Model);
    assert_eq!(row_of(&listed, CHAT_MODEL).under, None);
    assert!(matches!(
        &row_of(&listed, CHAT_MODEL).value,
        SettingsValue::Choice { chosen, options, longest: Some(MODEL_LONGEST), .. }
            if chosen == "m1" && options.len() == 1
    ));

    let typed = set(&pages, CHAT_MODEL, " m1-tuned ");
    assert_eq!(typed.note, None);
    assert_eq!(text_of(&typed, CHAT_MODEL).as_deref(), Some("m1-tuned"));
    assert!(matches!(
        kept(&pages).model,
        ModelSettings::OpenaiCompatible { ref model, .. } if model == "m1-tuned"
    ));
    set(&pages, CHAT_MODEL, "m1");

    set(&pages, ADDRESS, ELSEWHERE);
    assert!(pages.settle(SettingsPart::Model));
    let failed = pages.page(SettingsPart::Model);
    assert_eq!(
        row_of(&failed, CHAT_MODEL).under.as_deref(),
        Some(said.models_failed)
    );
    assert!(matches!(
        &row_of(&failed, CHAT_MODEL).value,
        SettingsValue::Text { text, .. } if text == "m1"
    ));
}

#[test]
fn a_claude_model_is_only_picked() {
    let pages = pages();
    Settings::change_part(&pages.path, MODEL, |settings| {
        settings.model = ModelSettings::default();
    })
    .expect("saved");

    let page = pages.page(SettingsPart::Model);

    for id in [CHAT_MODEL, SUMMARY_MODEL] {
        assert!(matches!(
            &row_of(&page, id).value,
            SettingsValue::Choice { longest: None, options, .. } if !options.is_empty()
        ));
    }
}

#[test]
fn a_coding_agent_chosen_on_the_pc_is_only_named() {
    let pages = pages();
    Settings::change_part(&pages.path, "chat_agent", |settings| {
        settings.chat_agent = Some(RunnerKind::Codex);
    })
    .expect("saved");

    let page = set(&pages, CHAT_BY, "");

    assert_eq!(page.note.as_deref(), Some(words().settings.not_on_phone));
    assert_eq!(kept(&pages).chat_agent, Some(RunnerKind::Codex));
    assert_eq!(ids(&page)[..2], [CHAT_BY, "search:by"]);
    assert_eq!(row_of(&page, CHAT_BY).value, shown("Codex"));
    assert!(!pages.settle(SettingsPart::Model));
}

#[test]
fn who_carries_the_conversation_is_chosen_from_the_agents_registered_here() {
    let pages = pages();
    let page = pages.page(SettingsPart::DeskModel);
    assert!(!ids(&page).contains(&CHAT_BY));
    Settings::change_part(&pages.path, "sub_sessions", |settings| {
        settings.sub_sessions = Some(SubSessionSettings {
            providers: vec![ProviderSettings {
                id: String::from("codex"),
                label: String::from("Codex"),
                kind: RunnerKind::Codex,
                command: None,
                model: None,
                account: None,
                skip_permissions: false,
            }],
        });
    })
    .expect("saved");

    let set = |value: &str| pages.set(SettingsPart::DeskModel, CHAT_BY, value, None);

    let chosen = set("codex");
    assert_eq!(kept(&pages).chat_agent, Some(RunnerKind::Codex));
    assert_eq!(ids(&chosen)[..2], [CHAT_BY, "search:by"]);
    assert!(set("pi").note.is_some());
    assert_eq!(kept(&pages).chat_agent, Some(RunnerKind::Codex));
    let back = set("");
    assert_eq!(kept(&pages).chat_agent, None);
    assert_eq!(ids(&back)[..2], [CHAT_BY, PROVIDER]);
}

#[test]
fn memory_search_moves_to_an_api_once_it_has_an_address_and_a_model() {
    let pages = pages();
    let page = set(&pages, "search:by", API);
    assert_eq!(text_of(&page, "search:by").as_deref(), Some(API));
    set(&pages, "search:base_url", HERE);
    assert_eq!(kept(&pages).memory, None);
    set(&pages, "search:api_key", "sk-api");
    set(&pages, "search:model", "small");
    set(&pages, "search:dimensions", "512");

    let search = kept(&pages)
        .memory
        .and_then(|memory| memory.embeddings)
        .expect("an API");
    assert_eq!(
        (
            search.base_url.as_str(),
            search.model.as_str(),
            search.dimensions
        ),
        (HERE, "small", Some(512))
    );

    set(&pages, "search:by", LOCAL);
    assert_eq!(kept(&pages).memory, None);
    let again = set(&pages, "search:by", API);
    assert_eq!(text_of(&again, "search:base_url").as_deref(), Some(HERE));
    assert!(kept(&pages).memory.is_some());

    set(&pages, "search:base_url", ELSEWHERE);
    assert!(pages.vault.get(EMBEDDING_KEY).expect("vault").is_none());
}
