use crate::worded::usage::shown as usage_worded;
use std::sync::atomic::Ordering;

use dotori_connectors::peer::hub::JoinError;
use dotori_connectors::peer::hub::Keep;
use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_mcp::oauth::Snag;
use dotori_mcp::relay::Auth;
use dotori_mcp::relay::Reach;
use dotori_mcp::relay::Trouble;
use dotori_memory::LocalModel;
use gpui::Modifiers;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;

use super::about::Fetch;
use super::about::Newer;
use super::about::filled;
use super::connectors::ConnectorBad;
use super::connectors::presets_left;
use super::general::COMMANDS_SWITCH;
use super::general::LOGIN_SWITCH;
use super::general::browser_file;
use super::providers::Signing;
use super::providers::plan_beside;
use super::providers::provider_key;
use super::vault::VaultBad;
use super::vault::VaultEdit;
use super::vault::VaultForm;
use super::*;
use crate::connector_add;
use crate::language;
use crate::language::Language;
use crate::link::Link;
use crate::link::Update;
use crate::pc_store::Relayer;
use crate::releases::Installer;
use crate::releases::Release;
use crate::releases::Unfetched;
use crate::screen_link::ScreenLink;
use crate::settings::ANTHROPIC_KEY;
use crate::settings::Ask;
use crate::settings::DISCORD_KEY;
use crate::settings::EMBEDDING_KEY;
use crate::settings::MODEL_KEY;
use crate::settings::MemorySettings;
use crate::settings::OPENAI_KEY;
use crate::settings::RunnerKind;
use crate::settings::SLACK_APP_KEY;
use crate::settings::SLACK_BOT_KEY;
use crate::settings::TELEGRAM_KEY;
use crate::settings::local_model;
use crate::update::Updated;
use crate::vault::Shown;
use crate::window::chat::ChatView;
use crate::window::sandbox::State as SandboxState;
use crate::window::sandbox::Work;
use crate::window::skeleton::Awaited;
use crate::window::table::Mark;
use crate::window::theme::Look;
use crate::window::tokens::CHOICE;
use crate::window::tokens::SIDEBAR;
use crate::words::connectors::PRESETS;
use dotori_core::clock::now_ms;

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn click_at_end(view: &Entity<SettingsView>, cx: &mut VisualTestContext, selector: &'static str) {
    view.update(cx, |view, _| {
        let end = view.scroll.max_offset().y;
        view.scroll.set_offset(gpui::point(px(0.), -end));
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    click(cx, selector);
}

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|window, _| window.refresh());
        cx.executor().advance_clock(
            crate::window::motion::EXPAND.duration / 2 + std::time::Duration::from_millis(16),
        );
        cx.run_until_parked();
    }
}

fn type_and_leave(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    field: fn(&SettingsView, &App) -> Entity<TextInput>,
    text: &str,
) {
    cx.update(|window, cx| {
        window.activate_window();
        let input = field(view.read(cx), cx);
        window.focus(&input.focus_handle(cx), cx);
        input.update(cx, |input, cx| input.set_text(text, cx));
        window.refresh();
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.blur(cx);
        window.refresh();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn picking_a_theme_and_a_look_saves_them_and_draws_with_them(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("dotori-look-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root: root.clone() };
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    click(cx, "theme-forest");
    click(cx, "look-dark");

    let saved = Settings::load(
        &Home {
            root: root.to_path_buf(),
        }
        .settings(),
    )
    .expect("loaded")
    .window
    .expect("a window section");
    assert_eq!(saved.theme.as_deref(), Some("forest"));
    assert_eq!(saved.look.as_deref(), Some("dark"));
    let (index, look) = crate::window::theme::chosen();
    assert_eq!(crate::window::theme::names().nth(index), Some("forest"));
    assert_eq!(look, Look::Dark);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_pasted_key_goes_into_the_vault_and_not_the_settings(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("dotori-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root: root.clone() };
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-model");
    type_and_leave(&view, cx, |view, _| view.api_key.clone(), "sk-ant-pasted");

    let vault = Vault::without_keychain(&root);
    assert_eq!(
        vault.get(ANTHROPIC_KEY).expect("read").shown(),
        Some("sk-ant-pasted")
    );
    assert!(view.read_with(cx, |view, cx| view.api_key.read(cx).text().is_empty()));
    let file = settings_file(&root);
    assert!(
        !file.contains("sk-ant-pasted"),
        "the key never reaches the settings file"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_key_typed_for_one_provider_is_not_saved_for_the_other(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("dotori-provider-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root: root.clone() };
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.api_key
            .update(cx, |input, cx| input.set_text("sk-ant-typed", cx));
        view.choose(Provider::OpenaiCompatible, cx);
    });

    assert!(view.read_with(cx, |view, cx| view.api_key.read(cx).text().is_empty()));
    let _ = std::fs::remove_dir_all(&root);
}

fn fill_provider(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    label: &str,
    command: &str,
    model: &str,
) {
    cx.update(|window, cx| {
        window.activate_window();
        let (label_input, command_input, model_input) = view.read_with(cx, |view, _| {
            let form = view.provider_form.get().expect("a provider form");
            (form.label.clone(), form.command.clone(), form.model.clone())
        });
        label_input.update(cx, |input, cx| input.set_text(label, cx));
        command_input.update(cx, |input, cx| input.set_text(command, cx));
        model_input.update(cx, |input, cx| input.set_text(model, cx));
        window.refresh();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn sub_session_providers_are_registered_labeled_and_edited(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    assert!(
        view.read_with(cx, |view, _| view.providers.is_empty()),
        "no runner is registered at first"
    );

    click(cx, "provider-add");
    click(cx, "provider-preset-codex");
    settle(cx);
    fill_provider(&view, cx, "Reviewer", "/opt/codex", "gpt-5.1-codex");
    click(cx, "provider-save");
    settle(cx);
    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    assert_eq!(section.providers.len(), 1);
    assert_eq!(section.providers[0].label, "Reviewer");
    assert_eq!(section.providers[0].kind, RunnerKind::Codex);
    assert_eq!(
        section.providers[0].command,
        Some(std::path::PathBuf::from("/opt/codex"))
    );
    assert_eq!(section.providers[0].model.as_deref(), Some("gpt-5.1-codex"));
    let id = section.providers[0].id.clone();
    assert_eq!(
        uuid::Uuid::parse_str(&id)
            .expect("a uuid")
            .get_version_num(),
        7
    );

    click(cx, "provider-0");
    settle(cx);
    fill_provider(&view, cx, "Reviewer 2", "/opt/codex", "gpt-5.1-codex");
    view.update(cx, |view, _| {
        if let Some(form) = view.provider_form.get_mut() {
            form.account = Some(String::from("codex-1"));
        }
    });
    click(cx, "provider-save");
    settle(cx);
    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    assert_eq!(section.providers[0].label, "Reviewer 2");
    assert_eq!(section.providers[0].account.as_deref(), Some("codex-1"));
    assert_eq!(section.providers[0].id, id, "renaming keeps the id");

    click(cx, "remove-provider-0");
    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    assert!(section.providers.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_runners_model_is_picked_from_its_agents_names_or_left_as_typed(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-model-pick", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.read_runner_models = opus_and_fable);
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-claude");
    settle(cx);

    click(cx, "runner-model-picker-toggle");
    click(cx, "runner-model-picker-opus");
    let model = view.read_with(cx, |view, cx| {
        view.provider_form
            .get()
            .expect("a provider form")
            .model
            .read(cx)
            .text()
            .to_owned()
    });
    assert_eq!(model, "opus");

    fill_provider(&view, cx, "Work", "claude", "claude-sonnet-5-5-20260101");
    click(cx, "provider-save");
    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    assert_eq!(
        section.providers[0].model.as_deref(),
        Some("claude-sonnet-5-5-20260101"),
        "a name the list does not hold is kept as the owner typed it"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_runners_row_names_its_model_as_the_picker_does(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-model-row", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.read_runner_models = opus_and_fable);
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-claude");
    settle(cx);
    click(cx, "runner-model-picker-toggle");
    click(cx, "runner-model-picker-opus");
    click(cx, "provider-save");
    settle(cx);

    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    assert_eq!(section.providers[0].model.as_deref(), Some("opus"));
    let row = view.read_with(cx, |view, _| view.runner_model_caption(0));
    assert_eq!(
        row,
        Awaited::Known(SharedString::from("Opus 5.5")),
        "the row shows the agent's name, not its value"
    );

    click(cx, "provider-0");
    settle(cx);
    click(cx, "runner-model-picker-toggle");
    let picked = view.read_with(cx, |view, cx| {
        view.shown_picks(cx)
            .expect("open")
            .1
            .into_iter()
            .find(|pick| pick.value == "opus")
            .expect("listed")
            .label
    });
    assert_eq!(
        row,
        Awaited::Known(picked),
        "the row and the picker name the model alike"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn gemini_cli_and_antigravity_are_offered_and_saved_as_their_own_kinds(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-acp-presets", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    for (preset, label) in [
        ("provider-preset-gemini", "Gemini"),
        ("provider-preset-antigravity", "Antigravity"),
    ] {
        click(cx, "provider-add");
        click(cx, preset);
        settle(cx);
        fill_provider(&view, cx, label, "", "");
        click(cx, "provider-save");
        settle(cx);
    }

    let saved = Settings::load(&home.settings()).expect("saved");
    let kinds: Vec<RunnerKind> = saved
        .sub_sessions
        .expect("a section")
        .providers
        .iter()
        .map(|provider| provider.kind)
        .collect();
    assert_eq!(kinds, [RunnerKind::Gemini, RunnerKind::Antigravity]);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_runners_row_waits_for_its_models_name_instead_of_showing_the_value(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-model-waits", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-claude");
    settle(cx);
    fill_provider(&view, cx, "Work", "claude", "opus");
    click(cx, "provider-save");
    settle(cx);
    let of = view.read_with(cx, |view, _| {
        let provider = &view.providers[0];
        view.models_of(
            provider.kind,
            &provider.command,
            provider.account.as_deref(),
        )
    });

    let checking = view.read_with(cx, |view, _| view.runner_model_caption(0));
    assert_eq!(
        checking,
        Awaited::Reading,
        "while the agent is checked, its models may still be read"
    );

    view.update(cx, |view, cx| {
        view.read_runner_models = |_, _, _, _| {
            vec![provider_status::Model {
                value: String::from("opus"),
                label: String::from("Opus 5.5"),
            }]
        };
        view.provider_checked(
            0,
            of.clone(),
            true,
            ProviderStatus::Present {
                version: String::from("1.0"),
            },
            cx,
        );
    });
    let reading = view.read_with(cx, |view, _| {
        (
            view.runner_models.reading.contains(&of),
            view.runner_model_caption(0),
        )
    });
    assert_eq!(
        reading,
        (true, Awaited::Reading),
        "the read begins as the check ends, so the value never shows between them"
    );

    cx.run_until_parked();
    let read = view.read_with(cx, |view, _| view.runner_model_caption(0));
    assert_eq!(read, Awaited::Known(SharedString::from("Opus 5.5")));

    view.update(cx, |view, _| {
        assert!(view.runner_models.begin(&of));
    });
    let again = view.read_with(cx, |view, _| view.runner_model_caption(0));
    assert_eq!(
        again,
        Awaited::Known(SharedString::from("Opus 5.5")),
        "reading the models again keeps the name already known"
    );

    view.update(cx, |view, _| {
        view.runner_models.end(of.clone(), Vec::new());
        view.provider_status[0] = ProviderStatus::Missing;
    });
    let unread = view.read_with(cx, |view, _| view.runner_model_caption(0));
    assert_eq!(
        unread,
        Awaited::Known(SharedString::from("opus")),
        "with no names to read, the model shows as it was typed"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn only_a_named_runner_model_waits_for_its_agents_names() {
    assert_eq!(
        picker::runner_model_shown(Awaited::Reading, "opus"),
        Awaited::Reading
    );
    assert_eq!(
        picker::runner_model_shown(Awaited::Reading, " "),
        Awaited::Known(SharedString::new_static(
            words().settings.provider_default_model
        )),
        "the default needs no names"
    );
    assert_eq!(
        picker::runner_model_shown(Awaited::Known(&[]), "opus"),
        Awaited::Known(SharedString::from("opus"))
    );
}

fn opus_and_fable(
    _: RunnerKind,
    _: Option<&Path>,
    _: Option<&Path>,
    _: &[String],
) -> Vec<provider_status::Model> {
    vec![
        provider_status::Model {
            value: String::from("opus"),
            label: String::from("Opus 5.5"),
        },
        provider_status::Model {
            value: String::from("fable"),
            label: String::from("Fable 5.2"),
        },
    ]
}

fn thirteen_models(
    _: RunnerKind,
    _: Option<&Path>,
    _: Option<&Path>,
    _: &[String],
) -> Vec<provider_status::Model> {
    (0..12)
        .map(|n| provider_status::Model {
            value: format!("opencode-go/model-{n}"),
            label: format!("Model {n}"),
        })
        .chain([provider_status::Model {
            value: String::from("other/deepseek-v4.1-flash"),
            label: String::from("DeepSeek V4.1 Flash"),
        }])
        .collect()
}

#[test]
fn a_runner_model_goes_by_its_agents_name_the_default_or_as_typed() {
    let models = [provider_status::Model {
        value: String::from("opus"),
        label: String::from("Opus 5.5"),
    }];
    assert_eq!(picker::runner_model_name(&models, "opus"), "Opus 5.5");
    assert_eq!(
        picker::runner_model_name(&models, " "),
        words().settings.provider_default_model
    );
    assert_eq!(
        picker::runner_model_name(&models, "claude-sonnet-5-5-20260101"),
        "claude-sonnet-5-5-20260101"
    );
    assert_eq!(picker::runner_model_name(&[], "opus"), "opus");
}

#[gpui::test]
fn a_long_runner_model_list_can_be_searched(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-model-search", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.read_runner_models = thirteen_models);
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-opencode");
    settle(cx);

    click(cx, "runner-model-picker-toggle");
    assert!(
        cx.debug_bounds("runner-model-picker-search").is_some(),
        "a long list offers a search"
    );
    cx.simulate_input("opencode go");
    cx.run_until_parked();
    let query = view.read_with(cx, |view, cx| view.search.read(cx).text().to_owned());
    assert_eq!(query, "opencode go");
    let shown = view.read_with(cx, |view, cx| view.shown_picks(cx).expect("open").1);
    assert!(shown.iter().any(|pick| pick.value == "opencode-go/model-3"));
    assert!(
        !shown
            .iter()
            .any(|pick| pick.value == "other/deepseek-v4.1-flash")
    );
    click(cx, "runner-model-picker-opencode-go/model-3");

    let model = view.read_with(cx, |view, cx| {
        view.provider_form
            .get()
            .expect("a provider form")
            .model
            .read(cx)
            .text()
            .to_owned()
    });
    assert_eq!(model, "opencode-go/model-3");
    let _ = std::fs::remove_dir_all(&root);
}

const LONG_MODEL: &str = "A model whose name is far too long for the one line that a list of models gives each of them, however wide the window it is drawn in may be";

fn a_short_and_a_long_model(
    _: RunnerKind,
    _: Option<&Path>,
    _: Option<&Path>,
    _: &[String],
) -> Vec<provider_status::Model> {
    [("short", "Short 5.5"), ("long", LONG_MODEL)]
        .map(|(value, label)| provider_status::Model {
            value: String::from(value),
            label: String::from(label),
        })
        .into()
}

fn rest_on(cx: &mut VisualTestContext, selector: &'static str) {
    let place = cx.debug_bounds(selector).expect("drawn").center();
    cx.simulate_mouse_move(place, None::<gpui::MouseButton>, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(600));
    cx.run_until_parked();
}

#[gpui::test]
fn a_picker_explains_a_name_only_while_it_is_cut(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("picker-cut-names", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    view.update(cx, |view, _| {
        view.read_runner_models = a_short_and_a_long_model;
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-opencode");
    settle(cx);
    click(cx, "runner-model-picker-toggle");
    rest_on(cx, "runner-model-picker-short");
    click(cx, "runner-model-picker-short");
    rest_on(cx, "runner-model-picker");
    assert!(
        cx.debug_bounds("tooltip").is_none(),
        "a name in full view needs no tooltip"
    );

    click(cx, "runner-model-picker-toggle");
    rest_on(cx, "runner-model-picker-long");
    let tooltip = cx
        .debug_bounds("tooltip")
        .expect("a cut name shows whole under the pointer");
    assert!(
        tooltip.size.height > gpui::px(60.),
        "a name that wraps gets room for each of its lines: {tooltip:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_row_that_adds_a_runner_lines_up_with_the_runners(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "providers-add-row",
        json!({
            "sub_sessions": {
                "providers": [
                    {
                        "id": "0192f0c8-0000-7000-8000-000000000001",
                        "label": "Pi",
                        "kind": "pi"
                    }
                ]
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    let runner = cx
        .debug_bounds("provider-0-lead")
        .expect("the runner is drawn");
    let add = cx
        .debug_bounds("provider-add-lead")
        .expect("the add row is drawn");
    assert_eq!(
        add.origin.x, runner.origin.x,
        "the plus sits where the runners' marks sit"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_runner_whose_state_is_not_read_yet_shows_a_spinner(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "providers-spinner",
        json!({
            "sub_sessions": {
                "providers": [
                    {
                        "id": "0192f0c8-0000-7000-8000-000000000001",
                        "label": "Claude",
                        "kind": "claude-code"
                    }
                ]
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    assert!(
        cx.debug_bounds("provider-checking-0").is_some(),
        "a runner whose state is not read yet turns a spinner"
    );
    assert!(
        cx.debug_bounds("skeleton").is_some(),
        "its model, account and version wait as a skeleton"
    );
    let loading = cx
        .debug_bounds("provider-0")
        .expect("the runner's row")
        .size
        .height;
    view.update(cx, |view, _| {
        view.provider_status = vec![ProviderStatus::Ready {
            version: String::from("1.0"),
            account: Some(String::from("owner@example.com")),
            plan: None,
        }];
    });
    cx.run_until_parked();
    let ready = cx
        .debug_bounds("provider-0")
        .expect("the runner's row")
        .size
        .height;
    assert_eq!(
        ready, loading,
        "the row does not grow when its words arrive"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_runner_whose_agent_lists_no_models_only_offers_the_default(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-model-none", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-codex");
    settle(cx);

    click(cx, "runner-model-picker-toggle");
    assert!(cx.debug_bounds("runner-model-picker-default").is_some());
    assert!(
        cx.debug_bounds("runner-model-picker-opus").is_none(),
        "nothing the agent did not name is offered"
    );

    click(cx, "runner-model-picker-default");
    let model = view.read_with(cx, |view, cx| {
        view.provider_form
            .get()
            .expect("a provider form")
            .model
            .read(cx)
            .text()
            .to_owned()
    });
    assert!(model.is_empty(), "the default leaves the field empty");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_signed_in_account_is_picked_for_a_runner(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-account", json!({}));
    let account = home.account("claude-1");
    std::fs::create_dir_all(&account).expect("an account folder");
    PcStore::new(&home)
        .remember_account(&crate::pc_store::AccountCard {
            id: String::from("claude-1"),
            kind: String::from("claude-code"),
            email: Some(String::from("owner@example.com")),
            plan: None,
        })
        .expect("a card");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-claude");
    settle(cx);
    let names = view.read_with(cx, |view, _| {
        view.provider_form.get().map(|form| {
            form.accounts
                .iter()
                .map(|account| account.named())
                .collect::<Vec<_>>()
        })
    });
    assert_eq!(names, Some(vec![Some(String::from("owner@example.com"))]));

    click(cx, "provider-account-claude-1");
    fill_provider(&view, cx, "Work", "claude", "sonnet");
    click(cx, "provider-save");

    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    assert_eq!(section.providers[0].account.as_deref(), Some("claude-1"));
    let _ = std::fs::remove_dir_all(&root);
}

fn card_states(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
) -> Option<Vec<(Option<String>, ProviderStatus)>> {
    view.read_with(cx, |view, _| {
        view.provider_form
            .get()
            .map(|form| form.card_status.clone())
    })
}

#[gpui::test]
fn cards_other_than_the_chosen_account_are_checked_too(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-card-status", json!({}));
    let account = home.account("claude-1");
    std::fs::create_dir_all(&account).expect("an account folder");
    PcStore::new(&home)
        .remember_account(&crate::pc_store::AccountCard {
            id: String::from("claude-1"),
            kind: String::from("claude-code"),
            email: Some(String::from("owner@example.com")),
            plan: Some(String::from("pro")),
        })
        .expect("a card");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-claude");
    settle(cx);
    let checked = card_states(&view, cx);
    assert_eq!(
        checked,
        Some(vec![(
            Some(String::from("claude-1")),
            ProviderStatus::Checking
        )]),
        "the account the owner is not working with is checked"
    );

    click(cx, "provider-account-claude-1");
    let checked = card_states(&view, cx);
    assert_eq!(
        checked,
        Some(vec![(None, ProviderStatus::Checking)]),
        "the default login is checked once another account is picked"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_runner_that_could_not_be_saved_says_so_after_its_form_closes(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-unsaved", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-codex");
    settle(cx);
    rusqlite::Connection::open(home.settings())
        .expect("opened")
        .execute(
            "INSERT OR REPLACE INTO parts (name, value) VALUES ('model', 'unreadable')",
            [],
        )
        .expect("a part that does not read");

    click(cx, "provider-save");

    let (open, failed) = view.read_with(cx, |view, _| {
        (
            view.provider_form.get().is_some(),
            matches!(view.note, Some(Note::Failed(_))),
        )
    });
    assert!(!open);
    assert!(failed, "the failure is still told");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn cancelling_a_new_runner_takes_it_away_at_once(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-cancel", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-codex");
    settle(cx);
    click(cx, "provider-close");
    assert!(
        view.read_with(cx, |view, _| view.provider_form.get().is_none()),
        "the new runner is gone without waiting for a fold"
    );
    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.unwrap_or_default();
    assert!(section.providers.is_empty(), "nothing was registered");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn two_providers_with_one_name_are_refused(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-dup", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-add");
    click(cx, "provider-preset-codex");
    settle(cx);
    fill_provider(&view, cx, "Same", "/opt/codex", "gpt-5.1-codex");
    click(cx, "provider-save");
    click(cx, "provider-add");
    click(cx, "provider-preset-codex");
    settle(cx);
    fill_provider(&view, cx, "same", "/opt/codex", "gpt-5.1-codex");
    click(cx, "provider-save");

    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    assert_eq!(section.providers.len(), 1);
    assert_eq!(section.providers[0].label, "Same");
    assert!(view.read_with(cx, |view, _| {
        view.provider_form
            .get()
            .is_some_and(|form| form.bad_label && form.note.is_some())
    }));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_owner_names_the_assistant_and_dresses_its_character(cx: &mut TestAppContext) {
    use crate::character::Character;
    use crate::character::Kind;
    use crate::character::PRESETS;
    use crate::character::Paint;
    use crate::character::Texture;

    let root = std::env::temp_dir().join(format!("dotori-identity-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root: root.clone() };
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    let kept = || {
        Settings::load(&Home { root: root.clone() }.settings())
            .expect("loaded")
            .assistant
            .expect("an assistant section")
    };

    type_and_leave(&view, cx, |view, _| view.name.clone(), "도토리");
    click(cx, "avatar");
    assert!(
        view.read_with(cx, |view, _| view.dressing),
        "the wardrobe opens"
    );
    click(cx, "preset-3");
    click(cx, "kind-bean");
    click(cx, "body-sky");

    let dressed = kept();
    assert_eq!(dressed.name.as_deref(), Some("도토리"));
    assert_eq!(
        dressed.character,
        Some(Character {
            kind: Kind::Bean,
            body: Paint::Sky,
            ..PRESETS[3]
        })
    );
    assert_eq!(PRESETS[3].texture, Texture::Scale, "the pattern stays");
    assert_eq!(
        crate::identity::character(),
        dressed.character.expect("dressed"),
        "every window wears it"
    );

    click(cx, "preset-0");
    let back = kept();
    assert_eq!(back.character, None, "dotori's own needs no setting");
    assert_eq!(back.name.as_deref(), Some("도토리"));
    click(cx, "avatar");
    assert!(
        !view.read_with(cx, |view, _| view.dressing),
        "the wardrobe closes"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_wardrobe_lists_the_parts_from_the_top_of_the_character_down(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("dotori-wardrobe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root: root.clone() };
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "avatar");
    cx.run_until_parked();

    let top = |cx: &mut VisualTestContext, selector: &'static str| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .top()
    };
    let rows = [
        top(cx, "preset-0"),
        top(cx, "kind-acorn"),
        top(cx, "top-bark"),
        top(cx, "body-acorn"),
        top(cx, "texture-plain"),
    ];
    assert!(
        rows.windows(2).all(|pair| pair[0] < pair[1]),
        "whole characters, then the top's paint, then the body's paint and pattern: {rows:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn each_linked_account_has_its_own_row_and_one_can_be_unlinked(cx: &mut TestAppContext) {
    use dotori_mcp::card::Account;
    use dotori_mcp::card::Accounts;

    let root = std::env::temp_dir().join(format!("dotori-sites-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let kept = accounts::VaultAccounts {
        vault: Arc::new(Vault::without_keychain(&root)),
    };
    let first = Account {
        site: String::from("쿠팡"),
        origin: String::from("https://www.coupang.com"),
        id_label: Some(String::from("아이디")),
        id: Some(String::from("minji.example@mail.com")),
        password_label: String::from("비밀번호"),
        password: Secret::from("hunter22!"),
        trusted: false,
        page: Some(String::from("/login")),
        kept_ms: 0,
    };
    let second = Account {
        id: Some(String::from("family@mail.com")),
        ..first.clone()
    };
    kept.keep(&first).expect("kept");
    kept.keep(&second).expect("kept");
    let home = Home { root: root.clone() };
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    let shown = view.read_with(cx, |view, _| view.sites.clone());
    let ids: Vec<Option<&str>> = shown.iter().map(|site| site.id.as_deref()).collect();
    assert_eq!(
        ids,
        [Some("family@mail.com"), Some("minji.example@mail.com")]
    );
    fn icon_for_coupang(folder: &Path, sources: &[Source]) -> bool {
        assert_eq!(
            sources,
            [Source::Site(String::from("https://www.coupang.com"))],
            "one site, asked once"
        );
        std::fs::create_dir_all(folder).expect("a folder");
        std::fs::write(folder.join("www.coupang.com.png"), [1]).expect("written");
        true
    }
    view.update(cx, |view, _| view.read_site_icons = icon_for_coupang);
    click(cx, "section-vault");
    assert_eq!(
        view.read_with(cx, |view, _| view.site_icons.clone()),
        HashMap::from([(
            Source::Site(String::from("https://www.coupang.com")),
            Some(root.join("cache/sites/www.coupang.com.png"))
        )]),
        "the site's icon shows once it is read"
    );
    let name = shown[1].name.clone();
    let selector: &'static str = Box::leak(format!("unlink-{name}").into_boxed_str());
    assert!(
        cx.debug_bounds(selector).is_some(),
        "each account has its own row"
    );

    view.update(cx, |view, cx| view.unlink(&name, cx));

    let left = view.read_with(cx, |view, _| view.sites.clone());
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id.as_deref(), Some("family@mail.com"));
    let ids: Vec<Option<String>> = kept
        .find("https://www.coupang.com")
        .expect("read")
        .into_iter()
        .map(|account| account.id)
        .collect();
    assert_eq!(ids, [second.id]);
    let _ = std::fs::remove_dir_all(&root);
}

fn onboarding_home(name: &str, settings: Value) -> (Home, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    let home = Home { root: root.clone() };
    written(&home, settings);
    (home, root)
}

fn written(home: &Home, settings: Value) {
    crate::settings::kept_at(&home.settings(), settings);
}

fn settings_file(root: &std::path::Path) -> String {
    let path = Home {
        root: root.to_path_buf(),
    }
    .settings();
    String::from_utf8_lossy(&std::fs::read(path).expect("settings")).into_owned()
}

fn walked(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Option<Step> {
    view.read_with(cx, |view, _| view.walk)
}

fn answered(answer: Result<(), CheckError>) -> oneshot::Receiver<Result<(), CheckError>> {
    let (tell, told) = oneshot::channel();
    let _ = tell.send(answer);
    told
}

fn checked_as(view: &Entity<SettingsView>, cx: &mut VisualTestContext, check: Check) {
    view.update(cx, |view, _| view.check = check);
}

fn walk_to(view: &Entity<SettingsView>, cx: &mut VisualTestContext, step: Step) {
    view.update(cx, |view, cx| {
        view.walk = Some(step);
        cx.notify();
    });
    cx.run_until_parked();
}

fn key_absent() -> Value {
    json!({"model": {"provider": "anthropic", "model": "m"}})
}

#[gpui::test]
fn onboarding_starts_at_the_greeting_and_holds_on_the_key_until_one_is_there(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("onboarding-key", key_absent());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    assert_eq!(walked(&view, cx), Some(Step::Welcome));

    click(cx, "next");
    assert_eq!(walked(&view, cx), Some(Step::Key));

    click(cx, "next");
    assert_eq!(walked(&view, cx), Some(Step::Key));
    let note = view.read_with(cx, |view, _| view.note.clone());
    assert!(matches!(note, Some(Note::Failed(error)) if error == words().settings.key_needed));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_openai_compatible_model_without_a_key_passes_the_key_step(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "onboarding-keyless",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "m"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Key);
    checked_as(&view, cx, |_, _, _| answered(Ok(())));

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Look));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_key_step_takes_an_openai_key_and_a_model_it_lists(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("onboarding-openai", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    walk_to(&view, cx, Step::Key);
    click(cx, "openai");
    type_and_leave(&view, cx, |view, _| view.api_key.clone(), "sk-openai");
    click(cx, "model-picker-toggle");
    click(cx, "model-picker-gpt-a");
    checked_as(&view, cx, |_, settings, typed| {
        assert!(matches!(settings, ModelSettings::Openai { .. }));
        assert_eq!(
            typed,
            Some((OPENAI_KEY.to_owned(), Secret::from("sk-openai")))
        );
        answered(Ok(()))
    });

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Look));
    let ModelSettings::Openai { model, .. } = saved_model(&home) else {
        panic!("an OpenAI model");
    };
    assert_eq!(model, "gpt-a");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_typed_key_is_kept_in_the_vault_and_the_walk_moves_on(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("onboarding-vault", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Key);
    view.update(cx, |view, cx| {
        view.api_key
            .update(cx, |input, cx| input.set_text("sk-ant-walked", cx));
    });
    checked_as(&view, cx, |_, _, typed| {
        assert_eq!(
            typed,
            Some((ANTHROPIC_KEY.to_owned(), Secret::from("sk-ant-walked"))),
            "the typed key is checked before it is kept"
        );
        answered(Ok(()))
    });

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Look));
    assert_eq!(
        Vault::without_keychain(&root)
            .get(ANTHROPIC_KEY)
            .expect("read")
            .shown(),
        Some("sk-ant-walked")
    );
    assert!(view.read_with(cx, |view, _| view.note.is_none()));
    let file = settings_file(&root);
    assert!(!file.contains("sk-ant-walked"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_refused_key_holds_the_walk_and_is_not_kept(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("onboarding-refused", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Key);
    view.update(cx, |view, cx| {
        view.api_key
            .update(cx, |input, cx| input.set_text("sk-ant-wrong", cx));
    });
    checked_as(&view, cx, |_, _, _| answered(Err(CheckError::KeyRefused)));

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Key));
    let note = view.read_with(cx, |view, _| view.note.clone());
    assert!(matches!(note, Some(Note::Failed(error)) if error == words().onboarding.key_refused));
    assert_eq!(
        Vault::without_keychain(&root)
            .get(ANTHROPIC_KEY)
            .expect("read"),
        None
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn back_goes_one_step_and_next_reaches_the_other_places(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("onboarding-walk", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Look);

    click(cx, "back");
    assert_eq!(walked(&view, cx), Some(Step::Key));

    walk_to(&view, cx, Step::Look);
    click(cx, "next");
    assert_eq!(walked(&view, cx), Some(Step::Elsewhere));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_channel_turned_on_without_its_details_keeps_the_last_step(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("onboarding-channel", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Elsewhere);

    click(cx, "telegram-switch");
    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Elsewhere));
    assert!(view.read_with(cx, |view, _| {
        view.gaps.iter().any(|gap| gap.part == "telegram")
    }));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_channel_left_half_done_does_not_hold_an_earlier_step(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "onboarding-back",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "m"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    checked_as(&view, cx, |_, _, _| answered(Ok(())));
    walk_to(&view, cx, Step::Elsewhere);
    click(cx, "slack-switch");
    click(cx, "back");
    click(cx, "back");

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Look));
    assert!(view.read_with(cx, |view, _| view.note.is_none()));
    let saved = Settings::load(&home.settings()).expect("saved");
    assert!(saved.slack.is_none(), "the channel waits for its own step");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_progress_bar_names_every_step_after_the_greeting() {
    assert_eq!(Step::Welcome.label(), None);
    assert_eq!(
        Step::ALL.iter().filter_map(|step| step.label()).count(),
        4,
        "the progress bar counts the steps after the greeting"
    );
}

static SANDBOX_RUNS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn sandboxed_by(view: &Entity<SettingsView>, cx: &mut VisualTestContext, work: Work) {
    view.update(cx, |view, cx| {
        let home = view.home.clone();
        let setup = cx.new(|cx| SandboxSetup::with(home, work, cx));
        view.watch_sandbox(setup, cx);
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_pc_whose_sandbox_is_off_sets_it_up_as_the_last_step(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    SANDBOX_RUNS.store(false, Ordering::SeqCst);
    let (home, root) = onboarding_home("sandbox-step", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    sandboxed_by(
        &view,
        cx,
        Work {
            works: |_| Ok(SANDBOX_RUNS.load(Ordering::SeqCst)),
            set_up: || {
                SANDBOX_RUNS.store(true, Ordering::SeqCst);
                Ok(())
            },
        },
    );
    walk_to(&view, cx, Step::Elsewhere);
    assert_eq!(
        view.read_with(cx, |view, cx| view.walked_steps(cx)),
        Step::ALL
    );

    click(cx, "next");
    assert_eq!(walked(&view, cx), Some(Step::Sandbox));
    assert_eq!(
        first_run::read(&PcStore::new(&home)),
        FirstRun::At(Step::Sandbox)
    );

    click(cx, "next");
    assert_eq!(
        walked(&view, cx),
        Some(Step::Sandbox),
        "installing keeps the step"
    );
    let state = view.read_with(cx, |view, cx| {
        view.sandbox.as_ref().map(|setup| setup.read(cx).state)
    });
    assert_eq!(state, Some(SandboxState::On));

    view.update(cx, |view, _| view.open_chat = |_, _| {});
    click(cx, "next");
    assert_eq!(first_run::read(&PcStore::new(&home)), FirstRun::Done);
    assert!(
        view.read_with(cx, |view, _| view.held()),
        "the last step stays until its window turns into the chat"
    );
    click(cx, "next");
    assert_eq!(
        walked(&view, cx),
        Some(Step::Sandbox),
        "nothing takes another step"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_other_places_wait_for_the_sandbox_check_before_ending(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("sandbox-checking", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    sandboxed_by(
        &view,
        cx,
        Work {
            works: |_| Ok(false),
            set_up: || panic!("nothing is installed"),
        },
    );
    view.update(cx, |view, cx| {
        if let Some(setup) = &view.sandbox {
            setup.update(cx, |setup, _| {
                setup.state = SandboxState::Checking;
                setup.needed = None;
            });
        }
    });
    walk_to(&view, cx, Step::Elsewhere);
    view.update(cx, |view, _| {
        view.open_chat = |_, _| panic!("the chat waits for the sandbox check")
    });

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Elsewhere));
    assert_ne!(first_run::read(&PcStore::new(&home)), FirstRun::Done);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn commands_refused_at_the_first_check_get_the_sandbox_step(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("sandbox-blocked", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    sandboxed_by(
        &view,
        cx,
        Work {
            works: |_| Err(dotori_connectors::sandbox::Blocked::WorkNotPlain),
            set_up: || panic!("nothing is installed"),
        },
    );
    walk_to(&view, cx, Step::Elsewhere);

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Sandbox));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_sandbox_step_can_be_left_for_later(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("sandbox-later", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    sandboxed_by(
        &view,
        cx,
        Work {
            works: |_| Ok(false),
            set_up: || panic!("nothing is installed"),
        },
    );
    walk_to(&view, cx, Step::Sandbox);
    view.update(cx, |view, _| view.open_chat = |_, _| {});

    click(cx, "sandbox-later");

    assert_eq!(first_run::read(&PcStore::new(&home)), FirstRun::Done);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_pc_whose_sandbox_is_on_ends_at_the_other_places(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("sandbox-on", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    sandboxed_by(
        &view,
        cx,
        Work {
            works: |_| Ok(true),
            set_up: || panic!("nothing is installed"),
        },
    );
    walk_to(&view, cx, Step::Elsewhere);
    assert!(
        !view
            .read_with(cx, |view, cx| view.walked_steps(cx))
            .contains(&Step::Sandbox)
    );
    view.update(cx, |view, _| view.open_chat = |_, _| {});

    click(cx, "next");

    assert_eq!(first_run::read(&PcStore::new(&home)), FirstRun::Done);
    let _ = std::fs::remove_dir_all(&root);
}

thread_local! {
    static LATER: std::cell::RefCell<Option<oneshot::Sender<Result<(), CheckError>>>> =
        const { std::cell::RefCell::new(None) };
}

fn answered_later(
    _: Home,
    _: ModelSettings,
    _: Option<(String, Secret<String>)>,
) -> oneshot::Receiver<Result<(), CheckError>> {
    let (tell, told) = oneshot::channel();
    LATER.with(|later| *later.borrow_mut() = Some(tell));
    told
}

fn answer_now(cx: &mut VisualTestContext, answer: Result<(), CheckError>) {
    let tell = LATER
        .with(|later| later.borrow_mut().take())
        .expect("a check waits");
    let _ = tell.send(answer);
    cx.run_until_parked();
}

fn key_typed(view: &Entity<SettingsView>, cx: &mut VisualTestContext, key: &str) {
    view.update(cx, |view, cx| {
        view.api_key.update(cx, |input, cx| input.set_text(key, cx));
    });
}

#[gpui::test]
fn the_key_that_was_checked_is_the_one_kept_whatever_changes_meanwhile(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("check-typed", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Key);
    key_typed(&view, cx, "sk-ant-checked");
    checked_as(&view, cx, answered_later);

    click(cx, "next");
    assert!(view.read_with(cx, |view, _| view.checking()));
    view.update_in(cx, |view, window, cx| {
        window.focus(&view.api_key.focus_handle(cx), cx)
    });
    cx.simulate_input("-typed");
    assert_eq!(
        view.read_with(cx, |view, cx| view.api_key.read(cx).text().to_owned()),
        "sk-ant-checked",
        "the field holds still while the key is checked"
    );
    click(cx, "openai-compatible");
    assert!(view.read_with(cx, |view, _| view.provider == Provider::Anthropic));
    key_typed(&view, cx, "sk-ant-other");

    answer_now(cx, Ok(()));

    assert_eq!(walked(&view, cx), Some(Step::Look));
    assert_eq!(
        Vault::without_keychain(&root)
            .get(ANTHROPIC_KEY)
            .expect("read")
            .shown(),
        Some("sk-ant-checked")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn back_waits_for_the_check_and_an_answer_after_the_walk_moved_is_dropped(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("check-back", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Key);
    key_typed(&view, cx, "sk-ant-late");
    checked_as(&view, cx, answered_later);

    click(cx, "next");
    click(cx, "back");
    assert_eq!(
        walked(&view, cx),
        Some(Step::Key),
        "back waits for the check"
    );

    view.update(cx, |view, cx| {
        view.walk = Some(Step::Welcome);
        view.moves += 1;
        cx.notify();
    });
    answer_now(cx, Ok(()));

    assert_eq!(walked(&view, cx), Some(Step::Welcome));
    assert_eq!(
        Vault::without_keychain(&root)
            .get(ANTHROPIC_KEY)
            .expect("read"),
        None
    );
    assert!(view.read_with(cx, |view, _| !view.checking()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn onboarding_opens_again_at_the_step_left_unfinished(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("resume", json!({}));
    first_run::write(&PcStore::new(&home), FirstRun::At(Step::Look)).expect("written");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    assert_eq!(walked(&view, cx), Some(Step::Look));

    click(cx, "next");
    assert_eq!(walked(&view, cx), Some(Step::Elsewhere));
    assert_eq!(
        first_run::read(&PcStore::new(&home)),
        FirstRun::At(Step::Elsewhere)
    );

    view.update(cx, |view, _| view.open_chat = |_, _| {});
    click(cx, "next");
    assert_eq!(first_run::read(&PcStore::new(&home)), FirstRun::Done);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn slack_turned_on_needs_its_tokens_and_a_channel_left_off_keeps_none(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("tokens", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Elsewhere);
    click(cx, "slack-switch");
    view.update(cx, |view, cx| {
        view.slack_owner
            .update(cx, |input, cx| input.set_text("U012AB3CD", cx));
        view.telegram_token
            .update(cx, |input, cx| input.set_text("123:telegram", cx));
    });

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Elsewhere));
    view.read_with(cx, |view, _| {
        let gaps = &view.gaps;
        assert_eq!(gaps.len(), 1, "Telegram is off");
        let gap = &gaps[0];
        assert_eq!(gap.part, "slack");
        assert_eq!(
            gap.fields,
            vec![
                view.slack_app_token.entity_id(),
                view.slack_bot_token.entity_id()
            ]
        );
        let said = &words().settings;
        assert_eq!(
            gap.words,
            (said.channel_missing)("Slack", &[said.missing_app_token, said.missing_bot_token])
        );
    });
    let vault = Vault::without_keychain(&root);
    assert_eq!(
        vault.get(TELEGRAM_KEY).expect("read"),
        None,
        "Telegram is off"
    );
    assert!(
        Settings::load(&home.settings())
            .expect("saved")
            .slack
            .is_none()
    );

    view.update(cx, |view, cx| {
        view.slack_app_token
            .update(cx, |input, cx| input.set_text("xapp-1", cx));
        view.slack_bot_token
            .update(cx, |input, cx| input.set_text("xoxb-1", cx));
        view.open_chat = |_, _| {};
    });
    click(cx, "next");

    assert_eq!(
        vault.get(SLACK_APP_KEY).expect("read").shown(),
        Some("xapp-1")
    );
    assert_eq!(
        vault.get(SLACK_BOT_KEY).expect("read").shown(),
        Some("xoxb-1")
    );
    assert_eq!(
        vault.get(TELEGRAM_KEY).expect("read"),
        None,
        "Telegram is off"
    );
    assert!(
        Settings::load(&home.settings())
            .expect("saved")
            .slack
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_channel_token_waits_for_its_own_step(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "token-step",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "m"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    checked_as(&view, cx, |_, _, _| answered(Ok(())));
    walk_to(&view, cx, Step::Elsewhere);
    click(cx, "discord-switch");
    view.update(cx, |view, cx| {
        view.discord_token
            .update(cx, |input, cx| input.set_text("discord-token", cx));
    });
    walk_to(&view, cx, Step::Key);

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Look));
    assert_eq!(
        Vault::without_keychain(&root)
            .get(DISCORD_KEY)
            .expect("read"),
        None
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_pages_a_channel_step_names_open_in_the_browser(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("step-links", model_here());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    view.update(cx, |view, cx| {
        view.section = Section::Messengers;
        view.discord_on = true;
        cx.notify();
    });
    cx.run_until_parked();

    click(cx, "discord-step-0-link-0");
    let discord = cx.opened_url();
    view.update(cx, |view, cx| {
        view.discord_on = false;
        view.telegram_on = true;
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "telegram-owner-link-0");
    let telegram = cx.opened_url();

    assert_eq!(
        discord.as_deref(),
        Some("https://discord.com/developers/applications")
    );
    assert_eq!(telegram.as_deref(), Some("https://t.me/userinfobot"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_onboarding_shows_how_to_set_up_a_channel(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("onboarding-step-links", model_here());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    checked_as(&view, cx, |_, _, _| answered(Ok(())));
    walk_to(&view, cx, Step::Elsewhere);
    click(cx, "telegram-switch");

    click(cx, "telegram-step-0-link-0");

    assert_eq!(cx.opened_url().as_deref(), Some("https://t.me/BotFather"));
    let _ = std::fs::remove_dir_all(&root);
}

fn model_here() -> Value {
    json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://127.0.0.1:1/v1",
            "model": "m"
        }
    })
}

fn a_code() -> String {
    dotori_link::Code {
        public_key: [1; 32],
        secret: Secret::new([2; 16]),
        addresses: vec![String::from("127.0.0.1:1")],
    }
    .write()
    .into_inner()
}

fn joined_laptop(
    _: &Home,
    _: dotori_link::Code,
    _: Vec<String>,
) -> oneshot::Receiver<Result<dotori_connectors::peer::Peer, JoinError>> {
    let (tell, told) = oneshot::channel();
    let _ = tell.send(Ok(dotori_connectors::peer::Peer {
        device: String::from("abcdef123456"),
        name: String::from("laptop"),
        public_key: String::from("aa"),
        address: Some(String::from("127.0.0.1:1")),
        since: 0,
        heard: 0,
        window: false,
    }));
    told
}

fn refused(
    _: &Home,
    _: dotori_link::Code,
    _: Vec<String>,
) -> oneshot::Receiver<Result<dotori_connectors::peer::Peer, JoinError>> {
    let (tell, told) = oneshot::channel();
    let _ = tell.send(Err(JoinError::There(String::from(
        "the other PC refused the code; make a new one there",
    ))));
    told
}

fn kept_nowhere(
    _: &Home,
    _: dotori_link::Code,
    _: Vec<String>,
) -> oneshot::Receiver<Result<dotori_connectors::peer::Peer, JoinError>> {
    let (tell, told) = oneshot::channel();
    let _ = tell.send(Err(JoinError::Here(String::from("the book is locked"))));
    told
}

fn joining(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> Option<onboarding::Joining> {
    view.read_with(cx, |view, _| {
        view.join.as_ref().map(|join| join.state.clone())
    })
}

fn code_typed(view: &Entity<SettingsView>, cx: &mut VisualTestContext, code: &str) {
    view.update(cx, |view, cx| {
        if let Some(join) = &view.join {
            join.code.update(cx, |input, cx| input.set_text(code, cx));
        }
    });
}

#[gpui::test]
fn a_pc_that_joins_another_opens_the_chat_at_once_without_waiting_for_its_settings(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("join", key_absent());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    view.update(cx, |view, _| {
        view.joiner = joined_laptop;
        view.open_chat = |_, _| {};
    });
    cx.run_until_parked();

    click(cx, "join-pc");
    assert_eq!(joining(&view, cx), Some(onboarding::Joining::Typing(None)));
    code_typed(&view, cx, &a_code());
    click(cx, "next");

    assert!(view.read_with(cx, |view, _| view.chat_opening));
    assert_eq!(first_run::read(&PcStore::new(&home)), FirstRun::Joined);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_code_that_does_not_read_stays_on_the_join_screen_and_says_why(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("join-unread", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    view.update(cx, |view, _| {
        view.joiner = |_, _, _| panic!("a code that does not read joins nothing");
    });
    cx.run_until_parked();
    click(cx, "join-pc");
    code_typed(&view, cx, "not a code");

    click(cx, "next");

    assert_eq!(
        joining(&view, cx),
        Some(onboarding::Joining::Typing(Some(
            onboarding::Failure::Typed(crate::joining::Unjoinable::UnreadableCode)
        )))
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_refused_join_says_so_and_back_returns_to_the_greeting(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("join-refused", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    view.update(cx, |view, _| view.joiner = refused);
    cx.run_until_parked();
    click(cx, "join-pc");
    code_typed(&view, cx, &a_code());

    click(cx, "next");

    assert_eq!(
        joining(&view, cx),
        Some(onboarding::Joining::Typing(Some(
            onboarding::Failure::Joining(SharedString::from((words().onboarding.join_failed)()))
        )))
    );
    click(cx, "back");
    assert_eq!(joining(&view, cx), None);
    assert_eq!(walked(&view, cx), Some(Step::Welcome));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_join_that_failed_on_this_pc_says_so_instead_of_blaming_the_other(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("join-here", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    view.update(cx, |view, _| view.joiner = kept_nowhere);
    cx.run_until_parked();
    click(cx, "join-pc");
    code_typed(&view, cx, &a_code());

    click(cx, "next");

    assert_eq!(
        joining(&view, cx),
        Some(onboarding::Joining::Typing(Some(
            onboarding::Failure::Joining(SharedString::from(
                (words().onboarding.join_here_failed)("the book is locked")
            ))
        )))
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn pc_named(view: &Entity<SettingsView>, cx: &mut VisualTestContext, name: &str) {
    click(cx, "section-pcs");
    type_and_leave(view, cx, |view, cx| view.pcs.read(cx).name.clone(), name);
}

#[gpui::test]
fn the_pc_name_typed_in_the_pcs_card_is_saved_without_turning_on_peers(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("pc-name", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    pc_named(&view, cx, "서재");

    let saved = Settings::load(&home.settings()).expect("saved");
    assert_eq!(saved.pc.and_then(|pc| pc.name).as_deref(), Some("서재"));
    assert!(
        saved.peers.is_none(),
        "naming this PC does not open it to others"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_empty_pc_name_goes_back_to_the_computer_name(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("pc-name-empty", json!({"pc": {"name": "서재"}}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    pc_named(&view, cx, "");

    let saved = Settings::load(&home.settings()).expect("saved");
    assert!(saved.pc.is_none());
    assert_eq!(crate::peers::name(&saved), crate::peers::unnamed());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_list_opens_one_section_at_a_time(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("sections", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.section), Section::Profile);

    for section in Section::ALL {
        let selector = match section {
            Section::Profile => "section-profile",
            Section::General => "section-general",
            Section::Model => "section-model",
            Section::SubSessions => "section-sub-sessions",
            Section::Usage => "section-usage",
            Section::Messengers => "section-messengers",
            Section::Connectors => "section-connectors",
            Section::Vault => "section-vault",
            Section::Pcs => "section-pcs",
            Section::About => "section-about",
        };
        click(cx, selector);
        assert_eq!(view.read_with(cx, |view, _| view.section), section);
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn leaving_a_field_saves_only_what_changed(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("leave", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    type_and_leave(&view, cx, |view, _| view.name.clone(), "");
    assert!(
        view.read_with(cx, |view, _| view.note.is_none()),
        "nothing changed, so nothing is saved"
    );

    type_and_leave(&view, cx, |view, _| view.name.clone(), "별");
    assert!(
        view.read_with(cx, |view, _| view.note.is_none()),
        "a save says nothing"
    );
    let saved = Settings::load(&home.settings()).expect("saved");
    assert_eq!(
        saved
            .assistant
            .and_then(|assistant| assistant.name)
            .as_deref(),
        Some("별")
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn browser_file_in(root: &std::path::Path, name: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(root).expect("a folder");
    let path = root.join(name);
    std::fs::write(&path, "").expect("a file");
    path
}

fn saved_browser(home: &Home) -> Option<std::path::PathBuf> {
    Settings::load(&home.settings())
        .expect("saved")
        .browser
        .and_then(|browser| browser.path)
}

#[gpui::test]
fn the_browser_path_is_typed_in_general_and_an_empty_one_goes_back_to_finding(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("browser-path", json!({}));
    let browser = browser_file_in(&root.join("bin"), "chrome");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    type_and_leave(
        &view,
        cx,
        |view, _| view.browser_path.clone(),
        &browser.display().to_string(),
    );

    assert_eq!(saved_browser(&home), Some(browser));

    type_and_leave(&view, cx, |view, _| view.browser_path.clone(), "");

    let saved = Settings::load(&home.settings()).expect("saved");
    assert!(saved.browser.is_none(), "an empty path finds one instead");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_copied_path_in_quotes_is_saved_and_shown_without_them(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("browser-quoted", json!({}));
    let browser = browser_file_in(&root.join("Program Files"), "chrome.exe");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    type_and_leave(
        &view,
        cx,
        |view, _| view.browser_path.clone(),
        &format!("  \"{}\"  ", browser.display()),
    );

    assert_eq!(saved_browser(&home), Some(browser.clone()));
    cx.update(|_, cx| {
        let shown = view.read(cx).browser_path.read(cx).text().to_owned();
        assert_eq!(shown, browser.display().to_string());
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_browser_path_that_is_no_file_is_refused_with_a_line_and_not_saved(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("browser-missing", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    for typed in [
        root.join("no-such-browser").display().to_string(),
        root.display().to_string(),
        String::from("chrome"),
    ] {
        type_and_leave(&view, cx, |view, _| view.browser_path.clone(), &typed);

        assert_eq!(saved_browser(&home), None, "{typed}");
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert!(view.gaps.iter().any(|gap| gap.part == "browser"), "{typed}");
            assert!(view.alarmed(&view.browser_path), "{typed}");
        });
    }

    let browser = browser_file_in(&root.join("bin"), "chrome");
    type_and_leave(
        &view,
        cx,
        |view, _| view.browser_path.clone(),
        &browser.display().to_string(),
    );

    assert_eq!(saved_browser(&home), Some(browser));
    cx.update(|_, cx| assert!(view.read(cx).gaps.is_empty()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_mac_app_bundle_stands_for_the_program_inside_it() {
    let root = std::env::temp_dir().join(format!("dotori-bundle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let bundle = root.join("Google Chrome.app");
    let program = browser_file_in(&bundle.join("Contents").join("MacOS"), "Google Chrome");

    assert_eq!(
        browser_file(&bundle.display().to_string()),
        program.display().to_string()
    );
    assert_eq!(
        browser_file(&program.display().to_string()),
        program.display().to_string()
    );
    assert_eq!(
        browser_file("  'C:\\a b\\chrome.exe' "),
        "C:\\a b\\chrome.exe"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_channel_switched_on_waits_quietly_for_its_tokens(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("switch", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-messengers");

    click(cx, "telegram-switch");

    assert!(view.read_with(cx, |view, _| view.note.is_none()));
    assert!(
        Settings::load(&home.settings())
            .expect("loaded")
            .telegram
            .is_none()
    );

    type_and_leave(&view, cx, |view, _| view.telegram_owner.clone(), "42");
    view.read_with(cx, |view, _| {
        assert_eq!(view.gaps[0].part, "telegram");
        assert!(view.alarmed(&view.telegram_token));
        assert!(!view.alarmed(&view.telegram_owner));
    });

    click(cx, "section-profile");
    type_and_leave(&view, cx, |view, _| view.name.clone(), "별");
    click(cx, "section-messengers");
    view.read_with(cx, |view, _| {
        assert!(
            view.alarmed(&view.telegram_token),
            "the ring stays until Telegram is tried again"
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}
#[gpui::test]
fn a_channel_turned_away_says_why_under_its_name_and_one_off_says_nothing(cx: &mut TestAppContext) {
    use dotori_connectors::channel::link::Block;
    use dotori_connectors::channel::link::Link as Connected;

    let (home, root) = onboarding_home(
        "channel-link",
        json!({ "discord": { "owner": "123456789012345678" } }),
    );
    let store = PcStore::new(&home);
    store
        .keep_channel_state("discord", Connected::Blocked(Block::ContentIntent))
        .expect("kept");
    store
        .keep_channel_state("slack", Connected::Retrying)
        .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-messengers");

    assert!(cx.debug_bounds("discord-link").is_some());
    assert!(
        cx.debug_bounds("slack-link").is_none(),
        "Slack is off, so how it was last connected is not shown"
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.channel_states.get("discord").copied()),
        Some(Connected::Blocked(Block::ContentIntent))
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn closing_the_window_on_the_settings_saves_the_field_still_being_typed(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("close", json!({}));
    let (updates_tx, updates) = mpsc::unbounded_channel();
    let (say, _said) = mpsc::unbounded_channel();
    let (_shown, seen) = mpsc::unbounded_channel();
    let (send, _browser) = mpsc::unbounded_channel();
    let (chat, cx) = cx.add_window_view(|window, cx| {
        ChatView::new(
            Link { updates, say },
            ScreenLink { seen, send },
            Some(home.clone()),
            true,
            window,
            cx,
        )
    });
    let _ = updates_tx.send(Update::Connected);
    cx.run_until_parked();
    let view = chat
        .read_with(cx, |chat, _| chat.settings.clone())
        .expect("the settings are open");
    view.update(cx, |view, cx| {
        view.name.update(cx, |input, cx| input.set_text("밤톨", cx));
    });
    drop((view, chat));

    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();

    let saved = Settings::load(&home.settings()).expect("saved");
    assert_eq!(
        saved
            .assistant
            .and_then(|assistant| assistant.name)
            .as_deref(),
        Some("밤톨")
    );
    drop(updates_tx);
    let _ = std::fs::remove_dir_all(&root);
}

fn named(names: &[(&str, &str)]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
        .collect()
}

fn listed(
    asked: crate::settings::served::Asked,
) -> oneshot::Receiver<Result<Vec<(String, String)>, CheckError>> {
    let (tell, told) = oneshot::channel();
    let names = if asked.provider == Provider::OpenaiCompatible {
        named(&[("gemma4", "gemma4"), ("qwen3", "qwen3")])
    } else if asked.provider == Provider::Openai {
        assert_eq!(asked.key.shown(), Some("sk-openai"));
        assert_eq!(asked.address, "https://api.openai.com/v1");
        named(&[("gpt-a", "gpt-a"), ("gpt-b", "gpt-b")])
    } else {
        assert_eq!(asked.key.shown(), Some("sk-ant-listed"));
        named(&[
            ("claude-opus-5-5", "Claude Opus 5.5"),
            ("claude-sonnet-5-6", "Claude Sonnet 5.6"),
            ("claude-opus-4-8", "Claude Opus 4.8"),
        ])
    };
    let _ = tell.send(Ok(names));
    told
}

fn unlisted(
    _: crate::settings::served::Asked,
) -> oneshot::Receiver<Result<Vec<(String, String)>, CheckError>> {
    let (tell, told) = oneshot::channel();
    let _ = tell.send(Err(CheckError::NoAnswer));
    told
}

fn unanswered(
    _: crate::settings::served::Asked,
) -> oneshot::Receiver<Result<Vec<(String, String)>, CheckError>> {
    let (tell, told) = oneshot::channel();
    std::mem::forget(tell);
    told
}

fn saved_model(home: &Home) -> ModelSettings {
    Settings::load(&home.settings()).expect("loaded").model
}

fn anthropic_address(home: &Home) -> Option<String> {
    match saved_model(home) {
        ModelSettings::Anthropic { base_url, .. } => base_url,
        ModelSettings::Openai { .. } | ModelSettings::OpenaiCompatible { .. } => {
            panic!("the model is Claude's")
        }
    }
}

fn typed_address(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, cx| view.base_url.read(cx).text().to_owned())
}

#[gpui::test]
fn a_claude_address_is_saved_and_an_empty_one_goes_back_to_anthropics_own(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("claude-address", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = unlisted);
    cx.run_until_parked();
    click(cx, "section-model");

    type_and_leave(
        &view,
        cx,
        |view, _| view.base_url.clone(),
        "https://proxy.example/anthropic",
    );
    assert_eq!(
        anthropic_address(&home).as_deref(),
        Some("https://proxy.example/anthropic")
    );

    type_and_leave(&view, cx, |view, _| view.base_url.clone(), "");
    assert_eq!(anthropic_address(&home), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn each_provider_keeps_its_own_address(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("claude-address-tabs", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = unlisted);
    cx.run_until_parked();
    click(cx, "section-model");
    type_and_leave(
        &view,
        cx,
        |view, _| view.base_url.clone(),
        "https://proxy.example/anthropic",
    );

    click(cx, "openai-compatible");
    assert_eq!(typed_address(&view, cx), "");
    type_and_leave(
        &view,
        cx,
        |view, _| view.base_url.clone(),
        "http://127.0.0.1:1/v1",
    );
    click(cx, "anthropic");
    assert_eq!(typed_address(&view, cx), "https://proxy.example/anthropic");
    assert_eq!(
        anthropic_address(&home).as_deref(),
        Some("https://proxy.example/anthropic")
    );
    click(cx, "openai-compatible");
    assert_eq!(typed_address(&view, cx), "http://127.0.0.1:1/v1");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_claude_model_and_its_effort_are_picked_from_lists(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("claude-picks", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "model-picker");
    click(cx, "model-picker-claude-opus-5-5");

    assert_eq!(view.read_with(cx, |view, _| view.open_picker), None);
    let ModelSettings::Anthropic { model, effort, .. } = saved_model(&home) else {
        panic!("a Claude model");
    };
    assert_eq!(model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(effort, None);

    click(cx, "effort-picker");
    click(cx, "effort-picker-high");
    let ModelSettings::Anthropic { effort, .. } = saved_model(&home) else {
        panic!("a Claude model");
    };
    assert_eq!(effort.as_deref(), Some("high"));

    click(cx, "effort-picker");
    click(cx, "effort-picker-default");
    click(cx, "model-picker");
    click(cx, "model-picker-default");
    let ModelSettings::Anthropic { model, effort, .. } = saved_model(&home) else {
        panic!("a Claude model");
    };
    assert_eq!(model, None, "the default model leaves the setting unset");
    assert_eq!(effort, None);

    click(cx, "effort-picker");
    click(cx, "effort-picker-high");
    let ModelSettings::Anthropic { effort, .. } = saved_model(&home) else {
        panic!("a Claude model");
    };
    assert_eq!(
        effort.as_deref(),
        Some("high"),
        "picking high saves it, since the default is medium"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_openai_compatible_model_picks_and_clears_its_effort(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "compatible-effort",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "qwen3"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "effort-picker");
    click(cx, "effort-picker-none");
    let ModelSettings::OpenaiCompatible { effort, .. } = saved_model(&home) else {
        panic!("an OpenAI compatible model");
    };
    assert_eq!(effort.as_deref(), Some("none"));

    click(cx, "effort-picker");
    click(cx, "effort-picker-low");
    let ModelSettings::OpenaiCompatible { effort, .. } = saved_model(&home) else {
        panic!("an OpenAI compatible model");
    };
    assert_eq!(effort.as_deref(), Some("low"));

    click(cx, "effort-picker");
    click(cx, "effort-picker-default");
    let ModelSettings::OpenaiCompatible { effort, .. } = saved_model(&home) else {
        panic!("an OpenAI compatible model");
    };
    assert_eq!(effort, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn openai_effort_choices_exclude_max_and_stay_isolated_across_providers(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "openai-effort-isolation",
        json!({
            "model": {
                "provider": "openai",
                "model": "gpt-6"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "effort-picker");
    let (_, picks) = view
        .read_with(cx, |view, cx| view.shown_picks(cx))
        .expect("effort menu open");
    assert!(picks.iter().any(|pick| pick.value == "none"));
    assert!(!picks.iter().any(|pick| pick.value == "max"));

    click(cx, "effort-picker-none");
    let ModelSettings::Openai { effort, .. } = saved_model(&home) else {
        panic!("an OpenAI model");
    };
    assert_eq!(effort.as_deref(), Some("none"));

    click(cx, "anthropic");
    let ModelSettings::Anthropic { effort, .. } = saved_model(&home) else {
        panic!("an Anthropic model");
    };
    assert_eq!(effort, None);

    click(cx, "openai");
    let ModelSettings::Openai { effort, .. } = saved_model(&home) else {
        panic!("an OpenAI model");
    };
    assert_eq!(effort.as_deref(), Some("none"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_summary_model_is_picked_from_the_claude_models_and_haiku_is_the_default(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("summary-claude", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "summary-model-picker");
    click(cx, "summary-model-picker-claude-opus-5-5");

    assert_eq!(view.read_with(cx, |view, _| view.open_picker), None);
    let ModelSettings::Anthropic {
        model,
        summary_model,
        ..
    } = saved_model(&home)
    else {
        panic!("a Claude model");
    };
    assert_eq!(model, None, "the chat model is left alone");
    assert_eq!(summary_model.as_deref(), Some("claude-opus-5-5"));

    click(cx, "summary-model-picker");
    click(cx, "summary-model-picker-default");
    let ModelSettings::Anthropic { summary_model, .. } = saved_model(&home) else {
        panic!("a Claude model");
    };
    assert_eq!(
        summary_model, None,
        "the default summary model leaves the setting unset"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn another_provider_offers_the_chat_model_as_the_default_summary_model(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "summary-served",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "gemma4"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "summary-model-picker-toggle");
    click(cx, "summary-model-picker-qwen3");
    let ModelSettings::OpenaiCompatible {
        model,
        summary_model,
        ..
    } = saved_model(&home)
    else {
        panic!("an OpenAI compatible model");
    };
    assert_eq!(model, "gemma4");
    assert_eq!(summary_model.as_deref(), Some("qwen3"));

    click(cx, "summary-model-picker-toggle");
    click(cx, "summary-model-picker-default");
    let ModelSettings::OpenaiCompatible { summary_model, .. } = saved_model(&home) else {
        panic!("an OpenAI compatible model");
    };
    assert_eq!(
        summary_model, None,
        "following the chat model is no setting"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_click_outside_the_list_closes_it(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("picker-out", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "model-picker");
    assert_eq!(
        view.read_with(cx, |view, _| view.open_picker),
        Some(picker::MODEL_PICKER)
    );
    click(cx, "anthropic");

    assert_eq!(view.read_with(cx, |view, _| view.open_picker), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_openai_compatible_server_offers_the_models_it_lists(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "served",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "gemma4"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "model-picker-toggle");
    click(cx, "model-picker-qwen3");

    let ModelSettings::OpenaiCompatible { model, .. } = saved_model(&home) else {
        panic!("an OpenAI compatible model");
    };
    assert_eq!(model, "qwen3");
    let _ = std::fs::remove_dir_all(&root);
}

fn compatible_model(home: &Home) -> (String, Option<String>) {
    let ModelSettings::OpenaiCompatible {
        model,
        summary_model,
        ..
    } = saved_model(home)
    else {
        panic!("an OpenAI compatible model");
    };
    (model, summary_model)
}

#[gpui::test]
fn a_model_the_server_does_not_list_is_typed_beside_the_ones_it_does(cx: &mut TestAppContext) {
    for (name, list) in [
        ("typed-listed", listed as picker::List),
        ("typed-unlisted", unlisted),
        ("typed-asking", unanswered),
    ] {
        let (home, root) = onboarding_home(
            name,
            json!({
                "model": {
                    "provider": "openai-compatible",
                    "base_url": "http://127.0.0.1:1/v1",
                    "model": "gemma4"
                }
            }),
        );
        let settings = Settings::load(&home.settings()).expect("loaded");
        let (view, cx) =
            cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
        view.update(cx, |view, _| view.list = list);
        cx.run_until_parked();
        click(cx, "section-model");

        cx.update(|window, _| window.activate_window());
        click(cx, "model-picker-text");
        cx.simulate_input("-tuned");
        click(cx, "summary-model-picker-text");
        cx.simulate_input("tiny");
        cx.update(|window, cx| {
            window.blur(cx);
            window.refresh();
        });
        cx.run_until_parked();

        assert_eq!(
            compatible_model(&home),
            (String::from("gemma4-tuned"), Some(String::from("tiny"))),
            "{name}"
        );
        assert!(
            cx.debug_bounds("model-picker-skeleton").is_none(),
            "a typed name stands as it is while the server is asked"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[gpui::test]
fn a_first_model_is_typed_on_a_server_that_lists_none(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("typed-first", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = unlisted);
    cx.run_until_parked();
    click(cx, "section-model");
    click(cx, "openai-compatible");
    type_and_leave(
        &view,
        cx,
        |view, _| view.base_url.clone(),
        "http://127.0.0.1:1/v1",
    );

    type_and_leave(&view, cx, |view, _| view.model.clone(), "my-model");

    assert_eq!(compatible_model(&home), (String::from("my-model"), None));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_model_waits_for_its_name_while_the_provider_is_asked(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "served-waits",
        json!({ "model": { "provider": "anthropic", "model": "claude-later" } }),
    );
    Vault::without_keychain(&root)
        .set(ANTHROPIC_KEY, "sk-ant-listed", 1)
        .expect("a key");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    view.update(cx, |view, _| view.list = unanswered);
    cx.run_until_parked();
    click(cx, "section-model");

    assert_eq!(
        view.read_with(cx, |view, _| view.served.clone()),
        Served::Asking
    );
    assert!(
        cx.debug_bounds("model-picker-skeleton").is_some(),
        "the model waits for the provider's name for it"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_model_the_server_named_shows_without_waiting(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "served-named",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "gemma4"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    assert!(cx.debug_bounds("model-picker-skeleton").is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_server_that_lists_nothing_says_so(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "unserved",
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://127.0.0.1:1/v1",
                "model": "gemma4"
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    view.update(cx, |view, _| view.list = unlisted);
    cx.run_until_parked();
    click(cx, "section-model");

    let line = view.read_with(cx, |view, cx| view.served_line(cx));
    assert_eq!(line, Some((words().settings.models_failed, true)));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_channel_turned_on_with_nothing_names_every_empty_field_at_once(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("all-gaps", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Elsewhere);
    click(cx, "slack-switch");

    click(cx, "next");

    view.read_with(cx, |view, _| {
        let gaps = &view.gaps;
        let gap = &gaps[0];
        assert_eq!(gap.fields.len(), 3);
        assert!(view.alarmed(&view.slack_owner));
        assert!(!view.alarmed(&view.telegram_owner));
        let said = &words().settings;
        assert_eq!(
            gap.words,
            (said.channel_missing)(
                "Slack",
                &[
                    said.missing_app_token,
                    said.missing_bot_token,
                    said.missing_member_id
                ]
            )
        );
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn every_channel_turned_on_shows_what_it_lacks_at_once(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("every-gap", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Elsewhere);
    click(cx, "slack-switch");
    click(cx, "telegram-switch");

    click(cx, "next");

    view.read_with(cx, |view, _| {
        let gaps = &view.gaps;
        let parts: Vec<&str> = gaps.iter().map(|gap| gap.part).collect();
        assert_eq!(parts, ["slack", "telegram"]);
        let said = &words().settings;
        assert_eq!(
            gaps[1].words,
            (said.channel_missing)("Telegram", &[said.missing_bot_token, said.missing_user_id])
        );
        assert!(view.alarmed(&view.slack_owner));
        assert!(view.alarmed(&view.telegram_token));
        assert!(view.alarmed(&view.telegram_owner));
        assert!(!view.alarmed(&view.discord_owner));
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_claude_key_lists_the_models_it_may_use(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("claude-listed", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");
    assert_eq!(
        view.read_with(cx, |view, _| view.served.clone()),
        Served::NoKey,
        "with no key the known Claude models are offered"
    );

    type_and_leave(&view, cx, |view, _| view.api_key.clone(), "sk-ant-listed");
    click(cx, "model-picker");
    click(cx, "model-picker-claude-opus-4-8");

    let ModelSettings::Anthropic { model, .. } = saved_model(&home) else {
        panic!("a Claude model");
    };
    assert_eq!(model.as_deref(), Some("claude-opus-4-8"));
    let _ = std::fs::remove_dir_all(&root);
}

fn moved_while(
    cx: &mut VisualTestContext,
    act: impl FnOnce(&mut VisualTestContext),
) -> Vec<&'static str> {
    cx.executor()
        .advance_clock(crate::window::motion::STEP.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let _ = crate::window::motion::seen::take();
    act(cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    crate::window::motion::seen::take()
}

#[gpui::test]
fn only_what_the_owner_moves_moves(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "still",
        json!({
            "sub_sessions": {
                "providers": [
                    {
                        "id": "0192f0c8-0000-7000-8000-000000000002",
                        "label": "Claude",
                        "kind": "claude-code"
                    }
                ]
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    assert_eq!(
        moved_while(cx, |cx| click(cx, "openai-compatible")),
        ["switch"],
        "a tab the owner picks slides"
    );
    click(cx, "section-messengers");
    assert_eq!(
        moved_while(cx, |cx| click(cx, "telegram-switch")),
        ["switch"],
        "a switch the owner flips slides"
    );

    for section in Section::ALL {
        let selector = format!("section-{}", section.id()).leak();
        assert_eq!(
            moved_while(cx, |cx| click(cx, selector)),
            Vec::<&str>::new(),
            "opening {selector} moves nothing"
        );
    }
    for section in [Section::Model, Section::Messengers] {
        let selector = format!("section-{}", section.id()).leak();
        assert_eq!(
            moved_while(cx, |cx| click(cx, selector)),
            Vec::<&str>::new(),
            "coming back to {selector} replays nothing"
        );
    }
    click(cx, "section-sub-sessions");
    assert_eq!(
        moved_while(cx, |cx| click(cx, "provider-0")),
        ["expand"],
        "a runner the owner opens folds out"
    );
    assert_eq!(
        moved_while(cx, |cx| click(cx, "provider-0")),
        ["expand"],
        "a runner the owner closes folds back in"
    );
    settle(cx);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_step_of_the_onboarding_slides_in_and_its_switches_stay_still(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("still-walk", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx
        .add_window_view(|window, cx| SettingsView::onboarding(home.clone(), settings, window, cx));
    cx.run_until_parked();
    checked_as(&view, cx, |_, _, _| answered(Ok(())));
    walk_to(&view, cx, Step::Key);
    click(cx, "openai-compatible");
    click(cx, "anthropic");

    let moved = moved_while(cx, |cx| click(cx, "back"));
    assert!(moved.contains(&"greet"), "the greeting plays in: {moved:?}");
    assert!(!moved.contains(&"switch"), "no tab slides again: {moved:?}");
    let moved = moved_while(cx, |cx| click(cx, "next"));
    assert!(moved.contains(&"step"), "a step slides in: {moved:?}");
    assert!(!moved.contains(&"switch"), "no tab slides again: {moved:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_time_zone_is_picked_in_general_from_a_list_that_can_be_searched(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("zone", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    click(cx, "zone-picker");
    cx.simulate_input("seoul");
    click(cx, "zone-picker-Asia/Seoul");

    let zone = || Routines::of(&home).zone_name().expect("read");
    assert_eq!(zone().as_deref(), Some("Asia/Seoul"));
    assert_eq!(view.read_with(cx, |view, _| view.open_picker), None);

    click(cx, "zone-picker");
    let shown = view.read_with(cx, |view, cx| view.shown_picks(cx).expect("open").1);
    let highlighted = view.read_with(cx, |view, _| view.highlight);
    assert_eq!(
        shown[highlighted].value, "Asia/Seoul",
        "the list opens at the zone in use"
    );
    cx.simulate_input(words().common.follow_system);
    click(cx, "zone-picker-default");
    assert_eq!(zone(), None, "back to each PC's own");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_time_zone_is_found_by_its_korean_name_and_picked_with_the_keys(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("zone-keys", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    cx.update(|cx| cx.bind_keys(crate::window::input::bindings(cx)));
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    click(cx, "zone-picker");
    cx.simulate_input("서울");
    cx.run_until_parked();
    assert!(cx.debug_bounds("zone-picker-Asia/Seoul").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    let zone = || Routines::of(&home).zone_name().expect("read");
    assert_eq!(zone().as_deref(), Some("Asia/Seoul"));
    assert_eq!(view.read_with(cx, |view, _| view.open_picker), None);

    click(cx, "zone-picker");
    cx.simulate_input("없는 도시");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("zone-picker-nothing").is_some(),
        "a search with no match says so"
    );
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.open_picker), None);
    assert_eq!(
        zone().as_deref(),
        Some("Asia/Seoul"),
        "escape picks nothing"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn enter_after_a_search_picks_the_first_time_zone_found(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("zone-first", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    cx.update(|cx| cx.bind_keys(crate::window::input::bindings(cx)));
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    click(cx, "zone-picker");
    cx.simulate_keystrokes("down down down");
    cx.simulate_input("Europe/");
    cx.run_until_parked();
    let shown = view.read_with(cx, |view, cx| view.shown_picks(cx).expect("open").1);
    assert!(shown.len() > 3, "{}", shown.len());
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();

    let zone = Routines::of(&home).zone_name().expect("read");
    assert_eq!(zone.as_deref(), Some(shown[1].value.as_str()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_arrow_keys_walk_a_list_that_has_no_search(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("language-keys", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    click(cx, "language-picker");
    cx.simulate_keystrokes("up up");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.highlight), 0);
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.highlight), 1);
    cx.simulate_keystrokes("up up up");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.highlight),
        0,
        "it stops at the top"
    );
    let speaking = language::chosen();
    let row = Language::ALL
        .iter()
        .position(|language| *language == speaking)
        .expect("listed");
    for _ in 0..row {
        cx.simulate_keystrokes("down");
    }
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(view.read_with(cx, |view, _| view.open_picker), None);
    assert_eq!(
        language::chosen(),
        speaking,
        "the other tests keep speaking what they spoke"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_language_is_picked_from_a_list(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("language", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    click(cx, "language-picker");

    assert_eq!(
        view.read_with(cx, |view, _| view.open_picker),
        Some(picker::LANGUAGE_PICKER)
    );
    for option in ["ko", "en"] {
        let selector = format!("language-picker-{option}").leak();
        assert!(cx.debug_bounds(selector).is_some(), "{selector} is offered");
    }
    assert!(
        cx.debug_bounds("language-picker-default").is_none(),
        "there is no choice to follow the system"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn going_to_any_part_opens_its_section_with_the_part_in_view(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("go-to", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.simulate_resize(gpui::size(px(880.), px(420.)));
    cx.run_until_parked();

    for part in Part::ALL {
        view.update(cx, |view, cx| view.go_to(part, cx));
        glided(cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.section),
            part.section(),
            "{part:?} opens its section"
        );
        let at = cx.debug_bounds(part.id()).expect("the part is drawn");
        let seen = cx.update(|window, _| window.viewport_size().height);
        assert!(
            at.top() >= px(0.) && at.top() < seen,
            "{part:?} starts in view: {at:?} in {seen:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

fn glided(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(crate::window::motion::GLIDE.duration / 2);
    }
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn a_link_glides_down_to_its_part_from_the_top(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("glide", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.simulate_resize(gpui::size(px(880.), px(420.)));
    cx.run_until_parked();

    let moved = moved_while(cx, |cx| {
        view.update(cx, |view, cx| view.go_to(Part::Zone, cx));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(crate::window::motion::GLIDE.duration / 3);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    });
    assert_eq!(moved, ["glide"], "the pane glides rather than jumps");
    let halfway = view.read_with(cx, |view, _| view.scroll.offset().y);
    glided(cx);
    let there = view.read_with(cx, |view, _| view.scroll.offset().y);
    assert!(
        halfway > there && halfway < px(0.),
        "it passed between the top and the part: {halfway:?} then {there:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn claude_account_settings() -> Value {
    json!({
        "sub_sessions": {
            "providers": [
                {
                    "id": "0192f0c8-0000-7000-8000-000000000003",
                    "label": "Claude",
                    "kind": "claude-code",
                    "account": "claude-1"
                },
                {
                    "id": "0192f0c8-0000-7000-8000-000000000004",
                    "label": "Work",
                    "kind": "claude-code",
                    "account": "claude-1"
                }
            ]
        }
    })
}

fn keep_account(home: &Home, id: &str) {
    let folder = home.account(id);
    std::fs::create_dir_all(&folder).expect("an account folder");
    PcStore::new(home)
        .remember_account(&crate::pc_store::AccountCard {
            id: id.to_owned(),
            kind: String::from("claude-code"),
            email: Some(String::from("owner@example.com")),
            plan: None,
        })
        .expect("a card");
}

#[gpui::test]
fn deleting_the_runner_being_edited_closes_its_form(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-edit-delete", claude_account_settings());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-0");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view
            .provider_form
            .get()
            .and_then(|form| form.at)),
        Some(0)
    );
    click(cx, "remove-provider-0");
    assert!(
        view.read_with(cx, |view, _| view.provider_form.get().is_none()),
        "the form closes with the runner"
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.providers.len()),
        1,
        "the runner is gone"
    );

    let saved = Settings::load(&home.settings()).expect("saved");
    let section = saved.sub_sessions.expect("a section");
    let labels: Vec<String> = section
        .providers
        .into_iter()
        .map(|provider| provider.label)
        .collect();
    assert_eq!(labels, ["Work"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_runner_can_skip_permissions_and_pi_hides_the_switch(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "providers-skip-permissions",
        json!({
            "sub_sessions": {
                "providers": [
                    {
                        "id": "0192f0c8-0000-7000-8000-000000000010",
                        "label": "Antigravity",
                        "kind": "antigravity"
                    },
                    {
                        "id": "0192f0c8-0000-7000-8000-000000000011",
                        "label": "Pi",
                        "kind": "pi"
                    }
                ]
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-1");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view
            .provider_form
            .get()
            .and_then(|form| form.at)),
        Some(1),
        "Pi row opened"
    );
    assert!(
        cx.debug_bounds("provider-skip-permissions").is_none(),
        "Pi never asks for permission so it hides the switch"
    );

    click(cx, "provider-0");
    settle(cx);
    assert!(
        cx.debug_bounds("provider-skip-permissions").is_some(),
        "Antigravity shows the skip-permissions switch"
    );
    click(cx, "provider-skip-permissions");
    click(cx, "provider-save");
    settle(cx);

    let saved = Settings::load(&home.settings()).expect("saved");
    let providers = saved.sub_sessions.expect("providers").providers;
    assert!(providers[0].skip_permissions);
    assert!(!providers[1].skip_permissions);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn another_runner_can_be_removed_while_one_is_being_edited(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-edit-remove", claude_account_settings());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-0");
    settle(cx);
    assert_eq!(
        view.read_with(cx, |view, _| view
            .provider_form
            .get()
            .and_then(|form| form.at)),
        Some(0)
    );
    click(cx, "remove-provider-1");
    assert_eq!(
        view.read_with(cx, |view, _| view.providers.len()),
        1,
        "another runner can be removed"
    );
    assert_eq!(
        view.read_with(cx, |view, _| view
            .provider_form
            .get()
            .and_then(|form| form.at)),
        Some(0),
        "the edit stays on the same runner"
    );
    fill_provider(&view, cx, "Claude 2", "", "");
    click(cx, "provider-save");
    settle(cx);

    let saved = Settings::load(&home.settings()).expect("saved");
    let labels: Vec<String> = saved
        .sub_sessions
        .expect("a section")
        .providers
        .into_iter()
        .map(|provider| provider.label)
        .collect();
    assert_eq!(labels, ["Claude 2"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_a_runner_above_the_edited_one_keeps_the_form_on_the_same_runner(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home(
        "providers-edit-shift",
        json!({
            "sub_sessions": {
                "providers": [
                    {"id": "0192f0c8-0000-7000-8000-000000000005", "label": "A", "kind": "claude-code"},
                    {"id": "0192f0c8-0000-7000-8000-000000000006", "label": "B", "kind": "claude-code"},
                    {"id": "0192f0c8-0000-7000-8000-000000000007", "label": "C", "kind": "claude-code"}
                ]
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-2");
    settle(cx);
    click(cx, "remove-provider-0");
    assert_eq!(
        view.read_with(cx, |view, _| view
            .provider_form
            .get()
            .and_then(|form| form.at)),
        Some(1),
        "the form follows the runner down one place"
    );
    fill_provider(&view, cx, "C 2", "", "");
    click(cx, "provider-save");
    settle(cx);

    let saved = Settings::load(&home.settings()).expect("saved");
    let labels: Vec<String> = saved
        .sub_sessions
        .expect("a section")
        .providers
        .into_iter()
        .map(|provider| provider.label)
        .collect();
    assert_eq!(labels, ["B", "C 2"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_an_account_frees_every_runner_that_used_it(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-account-remove", claude_account_settings());
    keep_account(&home, "claude-1");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-1");
    settle(cx);
    click(cx, "provider-account-remove-claude-1");
    assert!(
        view.read_with(cx, |view, _| view.ask.is_some()),
        "removing asks in a modal first"
    );
    assert!(
        home.account("claude-1").exists(),
        "nothing is gone before the answer"
    );
    click(cx, "modal-allow");
    settle(cx);
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));

    assert!(!home.account("claude-1").exists(), "the folder is gone");
    let saved = Settings::load(&home.settings()).expect("saved");
    let accounts: Vec<Option<String>> = saved
        .sub_sessions
        .expect("a section")
        .providers
        .into_iter()
        .map(|provider| provider.account)
        .collect();
    assert_eq!(accounts, [None, None]);
    assert!(view.read_with(cx, |view, _| {
        view.providers
            .iter()
            .all(|provider| provider.account.is_none())
    }));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_account_turned_down_in_the_modal_is_kept(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-account-keep", claude_account_settings());
    keep_account(&home, "claude-1");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-1");
    settle(cx);
    click(cx, "provider-account-remove-claude-1");
    click(cx, "modal-decline");
    settle(cx);

    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    assert!(home.account("claude-1").exists(), "the folder stays");
    let saved = Settings::load(&home.settings()).expect("saved");
    let accounts: Vec<Option<String>> = saved
        .sub_sessions
        .expect("a section")
        .providers
        .into_iter()
        .map(|provider| provider.account)
        .collect();
    assert!(accounts.contains(&Some(String::from("claude-1"))));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_default_account_can_be_signed_in_again(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-default-again", claude_account_settings());
    keep_account(&home, "claude-1");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-1");
    settle(cx);
    click(cx, "provider-account-again-default");
    settle(cx);

    let account = view.read_with(cx, |view, _| {
        view.provider_form
            .get()
            .expect("a provider form")
            .account
            .clone()
    });
    assert_eq!(account, None, "signing in again picks the default account");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn each_account_card_keeps_one_state_and_the_chosen_one_none(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-card-states", claude_account_settings());
    keep_account(&home, "claude-1");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-1");
    settle(cx);
    let kept = view.update(cx, |view, _| {
        let form = view.provider_form.get_mut().expect("a provider form");
        form.choose(None);
        form.choose(None);
        form.status = ProviderStatus::SignedOut {
            version: String::from("2.1.339"),
        };
        form.choose(Some(String::from("claude-1")));
        form.card_status.clone()
    });
    assert_eq!(
        kept,
        [(
            None,
            ProviderStatus::SignedOut {
                version: String::from("2.1.339"),
            }
        )],
        "the default card shows its last state once, and the chosen card is not kept"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_sign_in_that_does_not_finish_leaves_no_account_behind(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-login-undone", claude_account_settings());
    keep_account(&home, "claude-1");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-1");
    settle(cx);
    let fresh = home.account("claude-2");
    std::fs::create_dir_all(&fresh).expect("a folder the sign-in made");
    view.update(cx, |view, _| {
        let form = view.provider_form.get_mut().expect("a form");
        form.signing = Some(Signing {
            previous: form.account.clone(),
            id: Some(String::from("claude-2")),
        });
        form.account = Some(String::from("claude-2"));
    });
    view.update(cx, |view, cx| {
        view.set_account(Some(String::from("claude-1")), cx)
    });

    assert!(!fresh.exists(), "the empty folder is gone");
    assert!(home.account("claude-1").exists(), "a real account stays");
    let account = view.read_with(cx, |view, _| {
        view.provider_form
            .get()
            .and_then(|form| form.account.clone())
    });
    assert_eq!(account.as_deref(), Some("claude-1"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn adding_an_account_while_one_is_signing_in_gives_the_unfinished_one_up(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-login-twice", claude_account_settings());
    keep_account(&home, "claude-1");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-sub-sessions");
    click(cx, "provider-1");
    settle(cx);
    let unfinished = home.account("claude-2");
    std::fs::create_dir_all(&unfinished).expect("a folder the sign-in made");
    view.update(cx, |view, _| {
        let form = view.provider_form.get_mut().expect("a form");
        form.signing = Some(Signing {
            previous: form.account.clone(),
            id: Some(String::from("claude-2")),
        });
        form.account = Some(String::from("claude-2"));
    });

    click_at_end(&view, cx, "provider-account-add");

    assert!(
        !unfinished.exists(),
        "the unfinished account's folder is gone"
    );
    let account = view.read_with(cx, |view, _| {
        view.provider_form
            .get()
            .and_then(|form| form.account.clone())
    });
    assert_eq!(account.as_deref(), Some("claude-1"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_connector_added_in_the_settings_reaches_the_file_and_the_vault(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connectors", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-connectors");
    click_at_end(&view, cx, "connector-own");
    assert!(view.read_with(cx, |view, _| view.connector_form.get().is_some()));

    view.update(cx, |view, cx| {
        let form = view.connector_form.get_mut().expect("the fields");
        form.name
            .update(cx, |input, cx| input.set_text("notes", cx));
        form.address.update(cx, |input, cx| {
            input.set_text("https://notes.example/mcp", cx);
        });
        form.token
            .update(cx, |input, cx| input.set_text("notes-secret", cx));
    });
    click(cx, "connector-ask");
    click(cx, "connector-ask-every");
    view.update(cx, |view, cx| view.submit_connector(cx));

    let saved = Settings::load(&home.settings()).expect("loaded");
    assert_eq!(saved.mcp.len(), 1);
    let notes = &saved.mcp[0];
    assert_eq!(notes.name, "notes");
    assert_eq!(notes.url.as_deref(), Some("https://notes.example/mcp"));
    let kept = notes.token_name.clone().expect("a token");
    assert!(kept.starts_with("connector:notes#"), "{kept}");
    assert_eq!(
        Vault::without_keychain(&root)
            .get(&kept)
            .expect("read")
            .shown(),
        Some("notes-secret")
    );
    assert_eq!(
        Vault::without_keychain(&root)
            .get("NOTES_TOKEN")
            .expect("read"),
        None,
        "a connector of the same name on another PC never shares the token"
    );
    assert_eq!(notes.ask, Ask::Every);
    assert!(view.read_with(cx, |view, _| view.connector_form.get().is_none()));
    let file = settings_file(&root);
    assert!(
        !file.contains("notes-secret"),
        "the token never reaches the settings file"
    );

    view.update(cx, |view, cx| view.remove_connector("notes", cx));
    assert!(
        Settings::load(&home.settings())
            .expect("loaded")
            .mcp
            .is_empty()
    );
    assert_eq!(
        Vault::without_keychain(&root).get(&kept).expect("read"),
        None,
        "the token leaves the vault with its connector"
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn preset_named(name: &str) -> usize {
    PRESETS
        .iter()
        .position(|preset| preset.name == name)
        .expect("a preset of that name")
}

fn fill_connector(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    name: &str,
    token: &str,
) {
    view.update(cx, |view, cx| {
        view.begin_connector(None, cx);
        let form = view.connector_form.get_mut().expect("the fields");
        form.name.update(cx, |input, cx| input.set_text(name, cx));
        form.address.update(cx, |input, cx| {
            input.set_text("https://notes.example/mcp", cx);
        });
        form.token.update(cx, |input, cx| input.set_text(token, cx));
    });
    view.update(cx, |view, cx| view.submit_connector(cx));
}

#[gpui::test]
fn two_names_that_share_a_variable_do_not_share_a_token(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-twins", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    fill_connector(&view, cx, "a-b", "first");
    fill_connector(&view, cx, "a_b", "second");

    let saved = Settings::load(&home.settings()).expect("loaded");
    let vault = Vault::without_keychain(&root);
    let token = |at: usize| {
        let kept = saved.mcp[at].token_name.as_deref().expect("a token");
        vault.get(kept).expect("read")
    };
    assert_eq!(saved.mcp.len(), 2);
    assert_eq!(token(0).shown(), Some("first"));
    assert_eq!(token(1).shown(), Some("second"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_link_code_is_copied_and_opens_this_pc_to_the_others(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("invite", json!({"pc": {"name": "서재"}}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-pcs");

    click(cx, "invite");

    let saved = Settings::load(&home.settings()).expect("saved");
    assert!(
        saved.reachable().is_some(),
        "the others can reach this PC now"
    );
    assert_eq!(
        saved.pc.as_ref().and_then(|pc| pc.name.as_deref()),
        Some("서재")
    );
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("copied");
    let code = dotori_link::Code::read(&copied).expect("a code");
    assert_eq!(
        code.addresses,
        crate::peers::offered(None, &crate::peers::reaches())
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn choosing_a_way_makes_a_new_code_and_copies_it(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("rechoose", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-pcs");
    click(cx, "invite");
    let first = view.read_with(cx, |view, cx| view.pcs.read(cx).shown_code());

    view.update(cx, |view, cx| {
        view.pcs
            .update(cx, |pcs, cx| pcs.choose_via(crate::peers::Route::Local, cx));
    });
    cx.run_until_parked();

    let second = view.read_with(cx, |view, cx| view.pcs.read(cx).shown_code());
    assert!(
        second.is_some() && second != first,
        "a new code for the way chosen"
    );
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied, second);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn reach_an_invite_turned_on_is_off_again_after_it_though_the_window_closed(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("invite-reach", json!({"peers": {"off": true}}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let reachable = |home: &Home| {
        Settings::load(&home.settings())
            .expect("loaded")
            .reachable()
            .is_some()
    };
    {
        let (_view, cx) =
            cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
        cx.run_until_parked();
        click(cx, "section-pcs");
        click(cx, "invite");
        assert!(reachable(&home));
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
    }
    assert!(reachable(&home), "the invite is still good");

    let over = dotori_connectors::peer::now() + 601;
    let closed = crate::peers::close_opened_reach(&home, over).expect("closed");

    assert!(closed.is_some());
    assert!(!reachable(&home));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_code_shows_until_a_pc_joins_with_it_and_then_that_pc_is_named(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("joined", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-pcs");
    click(cx, "invite");
    let copied = cx
        .read_from_clipboard()
        .and_then(|item| item.text())
        .expect("copied");
    let shown = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let pcs = view.pcs.read(cx);
            (pcs.shown_code(), pcs.note.clone())
        })
    };
    assert_eq!(shown(cx), (Some(copied.clone()), None));

    let store = PcStore::new(&home);
    store
        .edit_book(&mut |book| {
            book.approve(dotori_connectors::peer::Peer {
                device: String::from("c9d8e7f6a5b4"),
                name: String::from("거실"),
                public_key: "c".repeat(64),
                address: None,
                since: dotori_connectors::peer::now(),
                heard: dotori_connectors::peer::now(),
                window: false,
            })
        })
        .expect("saved");
    assert!(store.invite().is_some());
    store.close_invite();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2) + std::time::Duration::from_millis(16));
    cx.run_until_parked();

    assert_eq!(
        shown(cx),
        (
            None,
            Some(Ok(SharedString::from((words().pcs.joined)("거실"))))
        )
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn memory_of(root: &std::path::Path) -> Option<MemorySettings> {
    Settings::load(
        &Home {
            root: root.to_path_buf(),
        }
        .settings(),
    )
    .expect("loaded")
    .memory
}

#[gpui::test]
fn memory_search_shows_the_model_of_the_language_until_an_api_is_chosen(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("search-local", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-model");

    assert_eq!(
        view.read_with(cx, |view, _| view.embedding.by),
        search::SearchBy::Local
    );
    let title = local_model(language::current()).title();
    let selector: &'static str = format!("search-model-{title}").leak();
    assert!(cx.debug_bounds(selector).is_some(), "{title} is drawn");
    assert_eq!(memory_of(&root), None, "looking saves nothing");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_chosen_api_is_saved_when_its_address_and_model_are_typed(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("search-api", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "search-api");
    type_and_leave(
        &view,
        cx,
        |view, _| view.embedding.base_url.clone(),
        "http://127.0.0.1:1/v1",
    );
    assert_eq!(memory_of(&root), None, "an API with no model saves nothing");
    assert!(
        view.read_with(cx, |view, _| view.note.is_none()),
        "and says nothing"
    );

    type_and_leave(
        &view,
        cx,
        |view, _| view.embedding.model.clone(),
        "text-embedding-3-small",
    );
    let saved = memory_of(&root)
        .and_then(|memory| memory.embeddings)
        .expect("embeddings");
    assert_eq!(saved.base_url, "http://127.0.0.1:1/v1");
    assert_eq!(saved.model, "text-embedding-3-small");

    click(cx, "search-local");
    assert_eq!(
        memory_of(&root),
        None,
        "the model on this PC leaves no table"
    );

    click(cx, "search-api");
    assert_eq!(
        memory_of(&root)
            .and_then(|memory| memory.embeddings)
            .map(|api| api.model),
        Some("text-embedding-3-small".to_owned()),
        "what was typed is kept"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_a_connector_takes_its_token_and_nothing_else(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "connector-keeps",
        json!({
            "mcp": [
                {
                    "name": "mine",
                    "url": "https://a.example/mcp",
                    "token_name": "connector:mine#1"
                },
                {
                    "name": "other",
                    "url": "https://b.example/mcp",
                    "token_name": "connector:other#1"
                }
            ]
        }),
    );
    let vault = Vault::without_keychain(&root);
    vault.set("connector:mine#1", "mine", 1).expect("kept");
    vault.set("connector:other#1", "other", 1).expect("kept");
    vault
        .set("connector:mine#2", "another PC's mine", 1)
        .expect("kept");
    vault
        .set("site:https://x.example#1", "account", 1)
        .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    view.update(cx, |view, cx| view.remove_connector("mine", cx));

    assert_eq!(vault.get("connector:mine#1").expect("read"), None);
    assert_eq!(
        vault.get("connector:other#1").expect("read").shown(),
        Some("other")
    );
    assert_eq!(
        vault.get("connector:mine#2").expect("read").shown(),
        Some("another PC's mine")
    );
    assert!(
        vault
            .get("site:https://x.example#1")
            .expect("read")
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_a_connector_with_a_login_and_a_client_secret_clears_all_three_from_the_vault(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home(
        "connector-clears",
        json!({
            "mcp": [{
                "name": "google",
                "parts": [
                    {"name": "gmail", "url": "https://a.example/mcp"},
                    {"name": "calendar", "url": "https://b.example/mcp"}
                ],
                "token_name": "connector:google#t",
                "login": "connector:google#l",
                "client_id": "mine.apps",
                "client_secret_name": "connector:google#s"
            }]
        }),
    );
    let vault = Vault::without_keychain(&root);
    for name in [
        "connector:google#t",
        "connector:google#l",
        "connector:google#s",
    ] {
        vault.set(name, "kept", 1).expect("kept");
    }
    vault.set("connector:other#l", "kept", 1).expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    view.update(cx, |view, cx| view.remove_connector("google", cx));

    for name in [
        "connector:google#t",
        "connector:google#l",
        "connector:google#s",
    ] {
        assert_eq!(vault.get(name).expect("read"), None, "{name}");
    }
    assert!(vault.get("connector:other#l").expect("read").is_some());
    assert!(
        Settings::load(&home.settings())
            .expect("loaded")
            .mcp
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_connector_added_without_a_token_is_sent_none_and_leaves_the_vault_alone(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("connector-leftover", json!({}));
    Vault::without_keychain(&root)
        .set("GITHUB_TOKEN", "someone else's", 1)
        .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.begin_connector(Some(preset_named("github")), cx)
    });
    view.update(cx, |view, cx| view.submit_connector(cx));
    assert!(
        Settings::load(&home.settings())
            .expect("loaded")
            .mcp
            .is_empty(),
        "a connector that needs a token is not added with another's"
    );

    Vault::without_keychain(&root)
        .set("NOTES_TOKEN", "left from before", 1)
        .expect("kept");
    fill_connector(&view, cx, "notes", "");
    view.update(cx, |view, cx| {
        view.draft_signed_in(Err(NotStarted::NotNeeded), cx);
    });
    let saved = Settings::load(&home.settings()).expect("loaded");
    assert_eq!(saved.mcp[0].name, "notes");
    assert_eq!(saved.mcp[0].token_name, None);
    let kept = Arc::new(Vault::without_keychain(&root));
    let logins: Arc<dyn dotori_mcp::oauth::Store> = Arc::clone(&kept) as _;
    let (relayed, _) = saved.relays(crate::vault::lookup(&kept), false, &[], &logins);
    assert_eq!(
        relayed[0].reach,
        Reach::Http {
            url: String::from("https://notes.example/mcp"),
            auth: Auth::None,
        },
        "a connector added without a token is sent none"
    );

    view.update(cx, |view, cx| view.remove_connector("notes", cx));
    assert_eq!(
        Vault::without_keychain(&root)
            .get("NOTES_TOKEN")
            .expect("read")
            .shown(),
        Some("left from before"),
        "what the vault keeps for others stays"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_connector_added_or_removed_keeps_what_the_settings_gained_since_the_window_opened(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("connector-fresh", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    written(
        &home,
        json!({"mcp": [{"name": "by-hand", "url": "https://h.example/mcp", "ask": "changes"}]}),
    );

    fill_connector(&view, cx, "notes", "secret");
    let names = |home: &Home| {
        Settings::load(&home.settings())
            .expect("loaded")
            .mcp
            .into_iter()
            .map(|server| server.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&home), ["by-hand", "notes"]);

    let mut edited = Settings::load(&home.settings()).expect("loaded");
    edited.mcp[0].url = Some(String::from("https://elsewhere.example/mcp"));
    edited
        .save_parts(&home.settings(), &["mcp"])
        .expect("saved");
    view.update(cx, |view, cx| view.remove_connector("notes", cx));

    let left = Settings::load(&home.settings()).expect("loaded").mcp;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].name, "by-hand");
    assert_eq!(
        left[0].url.as_deref(),
        Some("https://elsewhere.example/mcp")
    );
    assert_eq!(left[0].ask, Ask::Changes);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_ready_made_connector_that_can_act_for_the_owner_starts_judged(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-asks", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    let asks = |view: &Entity<SettingsView>, cx: &mut VisualTestContext, preset: Option<usize>| {
        view.update(cx, |view, cx| view.begin_connector(preset, cx));
        view.read_with(cx, |view, _| view.connector_form.get().expect("form").ask)
    };

    for name in [
        "kakao",
        "notion",
        "linear",
        "atlassian",
        "airtable",
        "monday",
        "miro",
        "zapier",
        "github",
    ] {
        assert_eq!(
            asks(&view, cx, Some(preset_named(name))),
            Ask::Auto,
            "{name} starts with the judge"
        );
    }
    for name in ["todoist", "exa", "firecrawl", "context7"] {
        assert_eq!(
            asks(&view, cx, Some(preset_named(name))),
            Ask::Never,
            "{name} does not ask first"
        );
    }
    assert_eq!(
        asks(&view, cx, None),
        Ask::Never,
        "a connector of the owner's own"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_embedding_key_goes_to_the_vault_under_its_own_name(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "search-key",
        json!({
            "memory": {
                "embeddings": {
                    "base_url": "http://127.0.0.1:1/v1",
                    "model": "m",
                    "dimensions": 256
                }
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    assert_eq!(
        view.read_with(cx, |view, _| view.embedding.by),
        search::SearchBy::Api,
        "a table in the settings opens as the API"
    );

    type_and_leave(
        &view,
        cx,
        |view, _| view.embedding.key.clone(),
        "sk-embedding",
    );

    assert_eq!(
        Vault::without_keychain(&root)
            .get(EMBEDDING_KEY)
            .expect("read")
            .shown(),
        Some("sk-embedding")
    );
    assert!(view.read_with(cx, |view, cx| view.embedding.key.read(cx).text().is_empty()));
    let saved = memory_of(&root)
        .and_then(|memory| memory.embeddings)
        .expect("embeddings");
    assert_eq!(saved.dimensions, Some(256), "dimensions are kept");
    let file = settings_file(&root);
    assert!(!file.contains("sk-embedding"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_join_screen_starts_with_the_copied_code(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("join-copied", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!(" {}\n", a_code())));

    click(cx, "join-pc");

    let typed = view.read_with(cx, |view, cx| {
        view.join
            .as_ref()
            .map(|join| join.code.read(cx).text().to_owned())
    });
    assert_eq!(typed, Some(a_code()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_greeting_pastes_a_code_copied_later_and_asks_an_address_only_after_no_answer(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("join-paste", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    view.update(cx, |view, _| view.joiner = refused);
    cx.run_until_parked();
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(String::from("nothing")));
    click(cx, "join-pc");
    let asks_address = |view: &Entity<SettingsView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.join.as_ref().is_some_and(|join| join.typing_address)
        })
    };
    assert!(!asks_address(&view, cx));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(a_code()));

    click(cx, "next");

    let typed = view.read_with(cx, |view, cx| {
        view.join
            .as_ref()
            .map(|join| join.code.read(cx).text().to_owned())
    });
    assert_eq!(typed, Some(a_code()));
    assert!(asks_address(&view, cx));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_connector_search_stays_in_the_head_while_the_list_scrolls(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-search", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    click(cx, "section-connectors");

    let head = cx.debug_bounds("section-title").expect("the head is drawn");
    let search = cx.debug_bounds("page-search").expect("the search is drawn");
    let first = cx.debug_bounds("preset-kakao").expect("the list is drawn");
    assert!(
        head.top() <= search.top() && search.bottom() <= head.bottom(),
        "the search is part of the head: {search:?} in {head:?}"
    );
    view.update(cx, |view, cx| {
        view.scroll.set_offset(gpui::point(px(0.), px(-200.)));
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        cx.debug_bounds("page-search").map(|moved| moved.top()),
        Some(search.top()),
        "scrolling the list leaves the search where it is"
    );
    assert!(
        cx.debug_bounds("preset-kakao")
            .is_none_or(|moved| moved.top() < first.top()),
        "the list scrolled"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_ready_made_connector_opens_with_its_address(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("presets", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-connectors");
    click(cx, "preset-github");

    let (name, address) = view.read_with(cx, |view, cx| {
        let form = view.connector_form.get().expect("the fields");
        (
            form.name.read(cx).text().to_owned(),
            form.address.read(cx).text().to_owned(),
        )
    });
    assert_eq!(name, "github");
    assert_eq!(address, "https://api.githubcopilot.com/mcp/");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_ready_made_connector_that_needs_a_token_is_not_added_without_one(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-token", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.begin_connector(Some(preset_named("github")), cx)
    });
    view.update(cx, |view, cx| view.submit_connector(cx));

    assert!(view.read_with(cx, |view, _| view.connector_note.is_some()));
    assert!(
        Settings::load(&home.settings())
            .expect("loaded")
            .mcp
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_vector_size_is_saved_and_a_wrong_one_is_refused(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "search-size",
        json!({"memory": {"embeddings": {"base_url": "http://127.0.0.1:1/v1", "model": "m"}}}),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    let size = |root: &std::path::Path| {
        memory_of(root)
            .and_then(|memory| memory.embeddings)
            .and_then(|api| api.dimensions)
    };

    type_and_leave(
        &view,
        cx,
        |view, _| view.embedding.dimensions.clone(),
        "512",
    );
    assert_eq!(size(&root), Some(512));

    type_and_leave(&view, cx, |view, _| view.embedding.dimensions.clone(), "0");
    assert_eq!(size(&root), Some(512), "a wrong size saves nothing");
    assert!(view.read_with(cx, |view, _| view.alarmed(&view.embedding.dimensions)));

    type_and_leave(&view, cx, |view, _| view.embedding.dimensions.clone(), "");
    assert_eq!(size(&root), None, "an empty field lets the server choose");
    assert!(!view.read_with(cx, |view, _| view.alarmed(&view.embedding.dimensions)));
    let _ = std::fs::remove_dir_all(&root);
}

fn embedding_api() -> Value {
    json!({"memory": {"embeddings": {"base_url": "http://127.0.0.1:1/v1", "model": "m"}}})
}

fn keep(root: &std::path::Path, names: &[&str]) {
    let vault = Vault::without_keychain(root);
    for name in names {
        vault.set(name, "sk-ant-listed", now_ms()).expect("kept");
    }
}

fn kept_in(root: &std::path::Path) -> Vec<String> {
    Vault::without_keychain(root).names().expect("names")
}

#[gpui::test]
fn a_key_nothing_uses_any_more_leaves_the_vault_when_the_owner_leaves_the_settings(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("prune-embedding", embedding_api());
    keep(&root, &[EMBEDDING_KEY, "NOT_NAMED_BY_ANY_SETTING"]);
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    assert_eq!(
        kept_in(&root).len(),
        2,
        "opening the window removes nothing"
    );

    click(cx, "search-local");

    assert_eq!(memory_of(&root), None);
    assert_eq!(
        kept_in(&root).len(),
        2,
        "the key stays while the settings are open"
    );

    view.update(cx, |view, cx| view.save_all(cx));

    assert_eq!(
        kept_in(&root),
        ["NOT_NAMED_BY_ANY_SETTING"],
        "only the key the old settings named is gone"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_suggestions_open_by_themselves_only_until_a_connector_is_added(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("picker-empty", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");
    assert!(view.read_with(cx, |view, _| view.picks_connector()));
    let _ = std::fs::remove_dir_all(&root);

    let (home, root) = onboarding_home(
        "picker-hidden",
        json!({"mcp": [{"name": "by-hand", "url": "https://h.example/mcp"}]}),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");
    assert!(!view.read_with(cx, |view, _| view.picks_connector()));
    click(cx, "connector-new");
    assert!(view.read_with(cx, |view, _| view.picks_connector()));
    click(cx, "connector-back");
    assert!(!view.read_with(cx, |view, _| view.picks_connector()));
    click(cx, "connector-new");
    click_at_end(&view, cx, "preset-github");
    assert!(view.read_with(cx, |view, _| !view.picks_connector()
        && view.connector_form.get().is_some()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_suggestions_leave_out_what_is_added_and_what_the_search_misses() {
    let names =
        |left: Vec<usize>| -> Vec<&str> { left.into_iter().map(|at| PRESETS[at].name).collect() };
    let all = names(presets_left(&[], ""));
    assert_eq!(all.len(), PRESETS.len());

    let github: RelaySettings =
        serde_json::from_value(json!({"name": "github", "url": "https://g.example"}))
            .expect("a connector");
    assert!(!names(presets_left(&[github], "")).contains(&"github"));

    assert_eq!(names(presets_left(&[], " GitH ")), ["github"]);
    assert!(presets_left(&[], "nothing-is-called-this").is_empty());
}

#[gpui::test]
fn the_reach_switch_turns_peers_on_and_off_and_a_code_can_be_revoked(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("reach", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-pcs");
    let peers_on = || {
        Settings::load(&home.settings())
            .expect("saved")
            .reachable()
            .is_some()
    };

    click(cx, "reach-switch");
    assert!(peers_on());
    click(cx, "reach-switch");
    assert!(!peers_on());

    click(cx, "invite");
    assert!(peers_on(), "a code opens this PC to the others");
    let store = PcStore::new(&home);
    assert!(store.invite().is_some());
    click(cx, "revoke");
    assert!(store.invite().is_none(), "a revoked code cannot be used");
    assert!(!peers_on(), "this PC is closed again as before the code");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn going_to_this_pc_and_back_keeps_the_embedding_key(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("prune-round-trip", embedding_api());
    keep(&root, &[EMBEDDING_KEY]);
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "search-local");
    click(cx, "search-api");
    view.update(cx, |view, cx| view.save_all(cx));

    assert!(
        memory_of(&root)
            .and_then(|memory| memory.embeddings)
            .is_some()
    );
    assert_eq!(kept_in(&root), [EMBEDDING_KEY]);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_code_leaves_this_pc_open_when_it_was_open_before_the_code(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("reach-before", json!({"peers": {}}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-pcs");

    click(cx, "invite");
    click(cx, "revoke");

    let saved = Settings::load(&home.settings()).expect("saved");
    assert!(saved.reachable().is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_claude_key_leaves_the_vault_when_the_model_moves_to_a_server(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("prune-model", json!({}));
    keep(&root, &[ANTHROPIC_KEY]);
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "openai-compatible");
    assert_eq!(kept_in(&root), [ANTHROPIC_KEY], "nothing is saved yet");
    type_and_leave(
        &view,
        cx,
        |view, _| view.base_url.clone(),
        "http://127.0.0.1:1/v1",
    );
    click(cx, "model-picker-toggle");
    click(cx, "model-picker-qwen3");
    view.update(cx, |view, cx| view.save_all(cx));

    let saved = Settings::load(
        &Home {
            root: root.to_path_buf(),
        }
        .settings(),
    )
    .expect("loaded");
    assert!(matches!(
        saved.model,
        ModelSettings::OpenaiCompatible { .. }
    ));
    assert!(kept_in(&root).is_empty(), "{:?}", kept_in(&root));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_code_that_cannot_be_made_does_not_open_this_pc(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("reach-failed", json!({}));
    std::fs::create_dir_all(home.pc()).expect("a folder where this PC's store goes");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-pcs");

    click(cx, "invite");

    let saved = Settings::load(&home.settings()).expect("saved");
    assert!(saved.reachable().is_none(), "nothing listens for no code");
    assert!(cx.read_from_clipboard().is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_key_for_an_openai_compatible_server_is_kept_under_dotoris_name(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("server-key", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "openai-compatible");
    type_and_leave(
        &view,
        cx,
        |view, _| view.base_url.clone(),
        "http://127.0.0.1:1/v1",
    );
    click(cx, "model-picker-toggle");
    click(cx, "model-picker-qwen3");
    type_and_leave(&view, cx, |view, _| view.api_key.clone(), "sk-server");
    view.update(cx, |view, cx| view.save_all(cx));

    assert!(matches!(
        Settings::load(&home.settings()).expect("loaded").model,
        ModelSettings::OpenaiCompatible { .. }
    ));
    assert_eq!(
        Vault::without_keychain(&root)
            .get(MODEL_KEY)
            .expect("read")
            .shown(),
        Some("sk-server")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_openai_key_lists_its_models_and_is_kept_under_openais_name(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("openai-key", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    view.update(cx, |view, _| view.list = listed);
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "openai");
    assert!(view.read_with(cx, |view, cx| view.served_line(cx).is_some()));
    type_and_leave(&view, cx, |view, _| view.api_key.clone(), "sk-openai");
    click(cx, "model-picker-toggle");
    click(cx, "model-picker-gpt-b");
    view.update(cx, |view, cx| view.save_all(cx));

    assert_eq!(
        Settings::load(&home.settings()).expect("loaded").model,
        ModelSettings::Openai {
            model: String::from("gpt-b"),
            base_url: None,
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        }
    );
    assert_eq!(
        Vault::without_keychain(&root)
            .get(OPENAI_KEY)
            .expect("read")
            .shown(),
        Some("sk-openai")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn each_provider_keeps_what_was_typed_for_it_while_another_is_shown(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("providers-kept", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    let typed = |view: &Entity<SettingsView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.base_url.read(cx).text().to_owned())
    };

    click(cx, "openai-compatible");
    type_and_leave(&view, cx, |view, _| view.base_url.clone(), "http://a/v1");
    click(cx, "openai");
    type_and_leave(&view, cx, |view, _| view.base_url.clone(), "http://b/v1");
    click(cx, "anthropic");
    let claude = typed(&view, cx);
    click(cx, "openai-compatible");
    let server = typed(&view, cx);
    click(cx, "openai");
    let openai = typed(&view, cx);

    assert_eq!(
        [claude.as_str(), server.as_str(), openai.as_str()],
        ["", "http://a/v1", "http://b/v1"]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_search_tab_slides_and_opening_models_moves_nothing(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("search-motion", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (_view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    assert_eq!(
        moved_while(cx, |cx| click(cx, "section-model")),
        Vec::<&str>::new(),
        "opening the section moves nothing"
    );
    assert_eq!(
        moved_while(cx, |cx| click(cx, "search-api")),
        ["switch"],
        "the tab the owner picks slides"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_code_is_read_through_what_chat_apps_wrap_around_it() {
    let code = a_code();
    let target = |text: &str| {
        crate::joining::join_target(text, "").map(|(code, addresses)| (code.addresses, addresses))
    };
    let read = Ok((
        vec![String::from("127.0.0.1:1")],
        vec![String::from("127.0.0.1:1")],
    ));

    for text in [
        format!("<{code}>"),
        format!("({code})."),
        format!("\"{code}\";"),
        format!("`{code}`"),
        format!(" {}\n{} ", &code[..20], &code[20..]),
    ] {
        assert_eq!(target(&text), read, "{text}");
    }
    assert_eq!(
        target(
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        ),
        Err(crate::joining::Unjoinable::UnreadableCode),
        "a code from before the address was written in it is not read"
    );
}

#[test]
fn the_local_model_is_the_one_for_the_language() {
    assert_eq!(local_model(Language::Korean), LocalModel::Korean);
    assert_eq!(local_model(Language::English), LocalModel::English);
}

#[gpui::test]
fn the_owner_sets_the_context_window_and_reply_limit(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("capacity", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    type_and_leave(&view, cx, |view, _| view.context_window.clone(), "400000");
    type_and_leave(&view, cx, |view, _| view.max_tokens.clone(), "8000");

    let ModelSettings::Anthropic {
        context_window,
        max_tokens,
        ..
    } = saved_model(&home)
    else {
        panic!("the provider is still Anthropic");
    };
    assert_eq!(context_window, Some(400_000));
    assert_eq!(max_tokens, Some(8_000));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_add_connector_form_does_not_scroll_the_pane(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("form-scroll", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");
    click_at_end(&view, cx, "connector-own");
    for width in [880., 720.] {
        cx.simulate_resize(gpui::size(px(width), px(640.)));
        cx.run_until_parked();
        let max = view.read_with(cx, |view, _| view.scroll.max_offset());
        assert_eq!(max.y, px(0.), "scroll at {width}");
    }
    click(cx, "connector-kind-program");
    for width in [880., 720.] {
        cx.simulate_resize(gpui::size(px(width), px(640.)));
        cx.run_until_parked();
        let max = view.read_with(cx, |view, _| view.scroll.max_offset());
        assert_eq!(max.y, px(0.), "program scroll at {width}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_section_in_a_wide_window_sits_centered_and_keeps_its_controls_their_size(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("form-wide", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.simulate_resize(gpui::size(px(1600.), px(900.)));
    cx.run_until_parked();
    click(cx, "section-connectors");
    click_at_end(&view, cx, "connector-own");
    let mut bounds = |selector: &'static str| cx.debug_bounds(selector).expect(selector);
    let part = bounds("part-connectors");
    assert_eq!(part.size.width, px(PAGE), "the section grows to size.page");
    let group = SETTINGS.min(1600.);
    let left = (1600. - group) / 2.;
    let pane = px((left + SIDEBAR + left + group - PANE_GAP) / 2.);
    assert!(
        (part.center().x - pane).abs() < px(1.),
        "the section {part:?} sits centered in its pane, which sits with the sections in a \
         group centered in the window"
    );
    let asks = bounds("connector-ask");
    let kind = bounds("connector-kind-address");
    let program = bounds("connector-kind-program");
    assert!(
        (asks.right() - program.right()).abs() < px(4.),
        "the ask picker ending at {:?} and the kind track ending at {:?} end in one column",
        asks.right(),
        program.right()
    );
    assert!(
        kind.left() - part.left() > px(PAGE) / 2.,
        "the track keeps its size at the row's end"
    );
    assert_eq!(
        kind.size.width, program.size.width,
        "the choices are as wide as each other"
    );
    assert!(
        kind.size.width >= px(CHOICE),
        "a choice is at least size.choice wide"
    );
    cx.simulate_resize(gpui::size(px(720.), px(640.)));
    cx.run_until_parked();
    let part = cx.debug_bounds("part-connectors").expect("part");
    let program = cx.debug_bounds("connector-kind-program").expect("program");
    assert!(
        program.right() <= part.right(),
        "the track {program:?} stays inside the section, which ends at {:?}",
        part.right()
    );
    let asks = cx.debug_bounds("connector-ask").expect("asks");
    assert!(
        asks.left() >= part.left() && asks.right() <= part.right(),
        "the ask picker {asks:?} stays inside the section {part:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn saving_the_model_pins_no_capacity_the_owner_did_not_type(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("capacity-unpinned", model_here());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    type_and_leave(
        &view,
        cx,
        |view, _| view.base_url.clone(),
        "http://127.0.0.1:2/v1",
    );

    let ModelSettings::OpenaiCompatible {
        base_url,
        max_tokens,
        context_window,
        ..
    } = saved_model(&home)
    else {
        panic!("the provider is still OpenAI compatible");
    };
    assert_eq!(base_url, "http://127.0.0.1:2/v1");
    assert_eq!((max_tokens, context_window), (None, None));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_anthropic_reply_limit_typed_as_the_default_is_not_kept(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("capacity-default", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    type_and_leave(&view, cx, |view, _| view.max_tokens.clone(), "8000");
    type_and_leave(&view, cx, |view, _| view.max_tokens.clone(), "16000");

    let ModelSettings::Anthropic { max_tokens, .. } = saved_model(&home) else {
        panic!("the provider is still Anthropic");
    };
    assert_eq!(max_tokens, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn each_provider_keeps_its_own_capacity(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "capacity-providers",
        json!({
            "model": {
                "provider": "anthropic",
                "max_tokens": 8000,
                "context_window": 200000
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    let shown = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            (
                view.context_window.read(cx).text().to_owned(),
                view.max_tokens.read(cx).text().to_owned(),
            )
        })
    };
    assert_eq!(shown(cx), (String::from("200000"), String::from("8000")));

    click(cx, "openai-compatible");
    assert_eq!(shown(cx), (String::new(), String::new()));
    type_and_leave(&view, cx, |view, _| view.context_window.clone(), "32000");
    type_and_leave(&view, cx, |view, _| view.max_tokens.clone(), "4000");

    click(cx, "anthropic");
    assert_eq!(shown(cx), (String::from("200000"), String::from("8000")));
    click(cx, "openai-compatible");
    assert_eq!(shown(cx), (String::from("32000"), String::from("4000")));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_capacity_that_is_not_a_sane_whole_number_is_refused(cx: &mut TestAppContext) {
    for (name, typed) in [
        ("words", "lots"),
        ("zero", "0"),
        ("negative", "-5"),
        ("huge", "4000000000"),
    ] {
        let (home, root) = onboarding_home(&format!("capacity-bad-{name}"), json!({}));
        let settings = Settings::load(&home.settings()).expect("loaded");
        let (view, cx) =
            cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
        cx.run_until_parked();
        click(cx, "section-model");

        type_and_leave(&view, cx, |view, _| view.context_window.clone(), typed);

        let ModelSettings::Anthropic { context_window, .. } = saved_model(&home) else {
            panic!("the provider is still Anthropic");
        };
        assert_eq!(context_window, None, "{typed} is not saved");
        assert!(
            view.read_with(cx, |view, _| view.alarmed(&view.context_window)),
            "{typed} marks the field"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[gpui::test]
fn a_reply_limit_larger_than_the_context_window_is_refused(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("capacity-over", model_here());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    type_and_leave(&view, cx, |view, _| view.context_window.clone(), "8000");
    type_and_leave(&view, cx, |view, _| view.max_tokens.clone(), "9000");

    let ModelSettings::OpenaiCompatible {
        max_tokens,
        context_window,
        ..
    } = saved_model(&home)
    else {
        panic!("the provider is still OpenAI compatible");
    };
    assert_eq!(max_tokens, None, "the larger limit is not saved");
    assert_eq!(context_window, Some(8000), "the window that fit was saved");
    assert!(view.read_with(cx, |view, _| view.alarmed(&view.max_tokens)));

    type_and_leave(&view, cx, |view, _| view.max_tokens.clone(), "2000");

    let ModelSettings::OpenaiCompatible { max_tokens, .. } = saved_model(&home) else {
        panic!("the provider is still OpenAI compatible");
    };
    assert_eq!(max_tokens, Some(2000));
    assert!(!view.read_with(cx, |view, _| view.alarmed(&view.max_tokens)));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_capacity_gap_does_not_stop_other_parts_from_saving(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("capacity-others", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    type_and_leave(&view, cx, |view, _| view.context_window.clone(), "lots");

    view.update(cx, |view, cx| {
        view.name.update(cx, |input, cx| input.set_text("Mori", cx));
        view.save_all(cx);
    });

    let saved = Settings::load(&home.settings()).expect("saved");
    assert_eq!(
        saved
            .assistant
            .and_then(|assistant| assistant.name)
            .as_deref(),
        Some("Mori")
    );
    let ModelSettings::Anthropic { context_window, .. } = saved.model else {
        panic!("the provider is still Anthropic");
    };
    assert_eq!(context_window, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_owner_sets_the_summary_context_window_and_invalid_input_alarms_it(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("summary-capacity", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    type_and_leave(
        &view,
        cx,
        |view, _| view.summary_context_window.clone(),
        "120000",
    );
    let ModelSettings::Anthropic {
        summary_context_window,
        ..
    } = saved_model(&home)
    else {
        panic!("the provider is still Anthropic");
    };
    assert_eq!(summary_context_window, Some(120_000));
    assert!(!view.read_with(cx, |view, _| view.alarmed(&view.summary_context_window)));

    type_and_leave(
        &view,
        cx,
        |view, _| view.summary_context_window.clone(),
        "8000",
    );
    let ModelSettings::Anthropic {
        summary_context_window,
        ..
    } = saved_model(&home)
    else {
        panic!("the provider is still Anthropic");
    };
    assert_eq!(summary_context_window, Some(8_000));
    assert!(!view.read_with(cx, |view, _| view.alarmed(&view.summary_context_window)));

    type_and_leave(
        &view,
        cx,
        |view, _| view.summary_context_window.clone(),
        "lots",
    );
    let ModelSettings::Anthropic {
        summary_context_window,
        ..
    } = saved_model(&home)
    else {
        panic!("the provider is still Anthropic");
    };
    assert_eq!(
        summary_context_window,
        Some(8_000),
        "invalid input does not overwrite the saved value"
    );
    assert!(view.read_with(cx, |view, _| view.alarmed(&view.summary_context_window)));

    type_and_leave(&view, cx, |view, _| view.summary_context_window.clone(), "");
    let ModelSettings::Anthropic {
        summary_context_window,
        ..
    } = saved_model(&home)
    else {
        panic!("the provider is still Anthropic");
    };
    assert_eq!(summary_context_window, None);
    assert!(!view.read_with(cx, |view, _| view.alarmed(&view.summary_context_window)));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn each_provider_keeps_its_own_summary_context_window(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "summary-capacity-providers",
        json!({
            "model": {
                "provider": "anthropic",
                "summary_context_window": 150000
            }
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    let shown = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.summary_context_window.read(cx).text().to_owned()
        })
    };
    assert_eq!(shown(cx), "150000");

    click(cx, "openai-compatible");
    assert_eq!(shown(cx), "");
    type_and_leave(
        &view,
        cx,
        |view, _| view.summary_context_window.clone(),
        "64000",
    );

    click(cx, "anthropic");
    assert_eq!(shown(cx), "150000");
    click(cx, "openai-compatible");
    assert_eq!(shown(cx), "64000");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn context_window_placeholders_follow_the_chosen_models(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("summary-capacity-placeholders", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");
    let placeholders = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            (
                view.context_window.read(cx).placeholder().to_owned(),
                view.summary_context_window
                    .read(cx)
                    .placeholder()
                    .to_owned(),
            )
        })
    };

    assert_eq!(
        placeholders(cx),
        (String::from("256000"), String::from("100000"))
    );

    type_and_leave(&view, cx, |view, _| view.context_window.clone(), "400000");
    assert_eq!(
        placeholders(cx),
        (String::from("256000"), String::from("100000"))
    );

    click(cx, "summary-model-picker");
    click(cx, "summary-model-picker-claude-sonnet-5-6");
    assert_eq!(
        placeholders(cx),
        (String::from("256000"), String::from("400000"))
    );

    click(cx, "summary-model-picker");
    click(cx, "summary-model-picker-claude-opus-5-5");
    assert_eq!(
        placeholders(cx),
        (String::from("256000"), String::from("256000"))
    );

    click(cx, "model-picker");
    click(cx, "model-picker-claude-haiku-5-5");
    assert_eq!(
        placeholders(cx),
        (String::from("100000"), String::from("256000"))
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_card_names_its_plan_once() {
    let ready = |account: Option<&str>, plan: Option<&str>| ProviderStatus::Ready {
        version: String::from("2.1.332"),
        account: account.map(String::from),
        plan: plan.map(String::from),
    };
    assert_eq!(
        plan_beside(Some("pro"), &ready(None, Some("plus"))),
        None,
        "the state already names the plan it read"
    );
    assert_eq!(
        plan_beside(Some("pro"), &ready(Some("owner@example.com"), Some("max"))),
        Some("max"),
        "the plan just read wins over the kept one"
    );
    assert_eq!(
        plan_beside(Some("pro"), &ready(Some("owner@example.com"), None)),
        Some("pro")
    );
    assert_eq!(
        plan_beside(
            Some("pro"),
            &ProviderStatus::SignedOut {
                version: String::new()
            }
        ),
        Some("pro")
    );
}

fn instructions_of(home: &Home) -> String {
    crate::instructions::read(&home.settings()).expect("read")
}

fn shown_instructions(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| view.instructions.shown.clone())
}

#[gpui::test]
fn the_owner_writes_the_instructions_in_one_field_in_the_profile(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "instructions",
        json!({"instructions": ["존댓말로 답해 줘"]}),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-profile");
    assert!(cx.debug_bounds("part-instructions").is_some());
    assert!(cx.debug_bounds("instruction-field").is_some());

    type_and_leave(
        &view,
        cx,
        |view, _| view.instructions.field.clone(),
        "존댓말로 답해 줘\n답은 짧게 해 줘",
    );

    assert_eq!(instructions_of(&home), "존댓말로 답해 줘\n답은 짧게 해 줘");
    assert_eq!(
        shown_instructions(&view, cx),
        "존댓말로 답해 줘\n답은 짧게 해 줘"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn enter_starts_another_instruction_and_nothing_saves_before_the_owner_leaves(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("instruction-enter", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-profile");

    cx.update(|window, _| window.activate_window());
    click(cx, "instruction-field");
    cx.simulate_input("첫 줄");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("둘째 줄");

    assert!(instructions_of(&home).is_empty(), "saved on leaving only");
    cx.update(|window, cx| {
        window.blur(cx);
        window.refresh();
    });
    cx.run_until_parked();

    assert_eq!(instructions_of(&home), "첫 줄\n둘째 줄");
    assert_eq!(shown_instructions(&view, cx), "첫 줄\n둘째 줄");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_too_long_instruction_is_refused_and_its_words_stay(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("instruction-long", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-profile");
    let long = "가".repeat(crate::instructions::MAX_LENGTH + 1);

    type_and_leave(&view, cx, |view, _| view.instructions.field.clone(), &long);

    assert!(instructions_of(&home).is_empty());
    let (refused, typed) = view.read_with(cx, |view, cx| {
        (
            view.instructions
                .refused
                .as_ref()
                .map(|refused| refused.to_string()),
            view.instructions.field.read(cx).text().to_owned(),
        )
    });
    assert!(refused.is_some(), "the card says why it was not kept");
    assert_eq!(typed, long, "the owner's words stay to be fixed");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_instruction_typed_but_not_left_is_kept_when_the_owner_leaves_the_window(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("instruction-leave", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");

    view.update(cx, |view, cx| {
        view.instructions.field.update(cx, |field, cx| {
            field.set_text("나를 민수 님이라고 불러 줘", cx)
        });
        view.save_all(cx);
    });
    assert_eq!(instructions_of(&home), "나를 민수 님이라고 불러 줘");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn instructions_changed_elsewhere_show_in_the_open_settings(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("instructions-elsewhere", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    crate::instructions::edit(&home.settings(), "", "존댓말로 답해 줘").expect("added");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(1100));
    cx.run_until_parked();

    assert_eq!(shown_instructions(&view, cx), "존댓말로 답해 줘");
    assert_eq!(
        view.read_with(cx, |view, cx| view
            .instructions
            .field
            .read(cx)
            .text()
            .to_owned()),
        "존댓말로 답해 줘",
        "the field shows what the main session or another PC kept"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_change_elsewhere_does_not_replace_what_the_owner_is_writing(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("instructions-typing", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-profile");
    cx.update(|window, _| window.activate_window());
    click(cx, "instruction-field");
    cx.simulate_input("내가 적는 중");

    crate::instructions::edit(&home.settings(), "", "다른 곳에서 더한 지침").expect("added");
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(1100));
    cx.run_until_parked();

    assert_eq!(shown_instructions(&view, cx), "다른 곳에서 더한 지침");
    assert_eq!(
        view.read_with(cx, |view, cx| view
            .instructions
            .field
            .read(cx)
            .text()
            .to_owned()),
        "내가 적는 중",
        "what the owner is writing stays"
    );

    view.update(cx, |view, cx| view.save_instructions(cx));

    assert_eq!(
        instructions_of(&home),
        "내가 적는 중\n다른 곳에서 더한 지침",
        "leaving keeps what was added elsewhere too"
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn signed_in_credential(token: &str) -> Credential {
    Credential {
        issuer: String::from("https://auth.example"),
        token_endpoint: dotori_http::WebAddress::parse("https://auth.example/token")
            .expect("a web address"),
        client_id: String::from("dotori"),
        client_secret: None,
        resources: vec![String::from("https://notes.example/mcp")],
        scope: None,
        access_token: Secret::from(token),
        refresh_token: Some(Secret::from("again")),
        expires_at_ms: None,
    }
}

#[gpui::test]
fn a_connector_that_wants_a_login_offers_one_and_waits_for_the_browser(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "connector-login",
        json!({ "mcp": [{ "name": "notes", "url": "https://notes.example/mcp" }] }),
    );
    connector_states::write(
        &PcStore::new(&home),
        Relayer::McpServer,
        &[(String::from("notes"), State::NeedsLogin)],
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");

    click(cx, "connector-login-notes");
    settle(cx);
    assert!(
        cx.debug_bounds("connector-logging-in-notes").is_some(),
        "the row waits for the browser"
    );
    assert!(view.read_with(cx, |view, _| view.connector_login.is_some()));

    click(cx, "connector-login-cancel-notes");
    assert!(view.read_with(cx, |view, _| view.connector_login.is_none()));
    click(cx, "connector-login-notes");
    assert!(
        view.read_with(cx, |view, _| view.connector_login.is_some()),
        "a cancelled login can start again"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_failed_connector_says_why_and_a_connected_one_says_nothing(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "connector-states",
        json!({ "mcp": [
            { "name": "notes", "url": "https://notes.example/mcp" },
            { "name": "files", "command": "files-mcp" }
        ] }),
    );
    connector_states::write(
        &PcStore::new(&home),
        Relayer::Daemon,
        &[
            (
                String::from("notes"),
                State::Connected {
                    tools: 3,
                    icon: None,
                },
            ),
            (String::from("files"), State::Failed(Trouble::Unreached)),
        ],
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");

    assert!(
        cx.debug_bounds("connector-login-notes").is_none(),
        "a connected connector offers no login"
    );
    assert!(
        cx.debug_bounds("connector-login-files").is_none(),
        "a program that failed offers no login"
    );
    assert_eq!(view.read_with(cx, |view, _| view.connector_states.len()), 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn signing_in_keeps_the_credential_and_lets_the_earlier_one_go(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "connector-signed-in",
        json!({ "mcp": [{
            "name": "notes",
            "url": "https://notes.example/mcp",
            "login": "connector:notes#old"
        }] }),
    );
    let vault = Vault::without_keychain(&root);
    vault
        .set(
            "connector:notes#old",
            &signed_in_credential("old").text(),
            1,
        )
        .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.login_connector("notes", cx);
        view.signed_in(
            "notes",
            Some(oauth::OwnClient {
                id: String::from("typed"),
                secret: Some(Secret::from("shh")),
            }),
            Ok(signed_in_credential("new")),
            cx,
        );
    });

    let saved = Settings::load(&home.settings()).expect("loaded");
    let kept = saved.mcp[0].login.clone().expect("a login");
    assert_ne!(kept, "connector:notes#old");
    assert_eq!(saved.mcp[0].client_id.as_deref(), Some("typed"));
    let secret = saved.mcp[0]
        .client_secret_name
        .clone()
        .expect("the secret has a name");
    assert_eq!(vault.get(&secret).expect("read").shown(), Some("shh"));
    let credential = vault
        .get(&kept)
        .expect("read")
        .and_then(|text| Credential::read(text.expose()))
        .expect("the credential");
    assert_eq!(credential.access_token.expose(), "new");
    assert_eq!(vault.get("connector:notes#old").expect("read"), None);

    view.update(cx, |view, cx| {
        view.login_connector("notes", cx);
        view.signed_in(
            "notes",
            Some(oauth::OwnClient {
                id: String::from("typed"),
                secret: Some(Secret::from("newer")),
            }),
            Ok(signed_in_credential("newest")),
            cx,
        );
    });
    assert_eq!(
        vault.get(&secret).expect("read"),
        None,
        "a new secret lets the earlier one go"
    );

    view.update(cx, |view, cx| view.remove_connector("notes", cx));
    assert_eq!(
        vault.get(&kept).expect("read"),
        None,
        "removing the connector lets its login go"
    );
    let _ = std::fs::remove_dir_all(&root);
}

fn signing(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| {
        view.connector_form
            .get()
            .is_some_and(|form| form.signing.is_some())
    })
}

#[gpui::test]
fn a_connector_that_takes_a_sign_in_is_kept_only_once_signed_in(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-signs-first", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");
    let nothing_kept = |cx: &mut VisualTestContext| {
        Settings::load(&home.settings())
            .expect("loaded")
            .mcp
            .is_empty()
            && view.read_with(cx, |view, _| {
                view.vault
                    .names()
                    .unwrap_or_default()
                    .iter()
                    .all(|name| !name.starts_with("connector:"))
            })
    };

    fill_connector(&view, cx, "ownwork", "");
    cx.run_until_parked();
    assert!(signing(&view, cx), "adding asks the server first");
    assert!(nothing_kept(cx), "nothing is kept while it signs in");
    assert!(cx.debug_bounds("connector-signing").is_some());
    view.update(cx, |view, cx| view.submit_connector(cx));
    assert!(signing(&view, cx), "a second press waits for the first");

    click(cx, "connector-signing-cancel");
    assert!(!signing(&view, cx));
    assert!(
        view.read_with(cx, |view, _| view.connector_form.get().is_some()),
        "cancelling keeps what was typed"
    );
    assert!(nothing_kept(cx), "a cancelled sign-in adds nothing");

    view.update(cx, |view, cx| view.submit_connector(cx));
    view.update(cx, |view, cx| {
        view.draft_signed_in(
            Err(NotStarted::Failed(dotori_mcp::oauth::Unsigned {
                snag: Snag::Late,
                why: String::from("the browser never came back"),
            })),
            cx,
        );
    });
    assert!(nothing_kept(cx), "a failed sign-in adds nothing");
    assert!(
        view.read_with(cx, |view, _| view.connector_note.as_ref().is_some_and(
            |note| note.as_ref() == (words().settings.connector_not_added)(Snag::Late)
        )),
        "the form says why in the owner's words"
    );
    view.update(cx, |view, cx| {
        view.draft_signed_in(Ok(signed_in_credential("late")), cx);
    });
    assert!(
        nothing_kept(cx),
        "an answer with no sign-in running is dropped"
    );

    view.update(cx, |view, cx| view.submit_connector(cx));
    view.update(cx, |view, cx| {
        view.draft_signed_in(Ok(signed_in_credential("ownwork")), cx);
    });
    let saved = Settings::load(&home.settings()).expect("loaded");
    assert_eq!(saved.mcp.len(), 1);
    let ownwork = &saved.mcp[0];
    assert_eq!(ownwork.url.as_deref(), Some("https://notes.example/mcp"));
    assert_eq!(ownwork.token_name, None);
    let login = ownwork.login.clone().expect("the login is kept with it");
    assert!(login.starts_with("connector:ownwork#"), "{login}");
    assert_eq!(
        Vault::without_keychain(&root)
            .get(&login)
            .expect("read")
            .and_then(|text| Credential::read(text.expose()))
            .map(|credential| credential.access_token.expose().to_owned()),
        Some(String::from("ownwork"))
    );
    assert!(view.read_with(cx, |view, _| view.connector_form.get().is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_new_connector_whose_server_signs_in_only_known_apps_asks_for_the_client_id(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("connector-add-client-id", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");

    fill_connector(&view, cx, "notes", "");
    view.update(cx, |view, cx| {
        view.draft_signed_in(Err(NotStarted::NeedsClientId), cx);
    });
    assert!(
        view.read_with(cx, |view, _| view
            .connector_form
            .get()
            .is_some_and(|form| form.asks_client)
            && view.connector_bad == Some(ConnectorBad::Client)),
        "the form shows and marks the client fields"
    );
    view.update(cx, |view, cx| view.submit_connector(cx));
    assert!(
        !signing(&view, cx),
        "no sign-in starts without the client id"
    );

    view.update(cx, |view, cx| {
        let form = view.connector_form.get_mut().expect("the fields");
        form.client_id
            .update(cx, |input, cx| input.set_text("registered", cx));
    });
    view.update(cx, |view, cx| view.submit_connector(cx));
    assert_eq!(
        view.read_with(cx, |view, _| view
            .connector_form
            .get()
            .and_then(|form| form.signing.as_ref())
            .and_then(|signing| signing.draft.client())),
        Some(oauth::OwnClient {
            id: String::from("registered"),
            secret: None,
        })
    );
    view.update(cx, |view, cx| {
        view.draft_signed_in(Ok(signed_in_credential("notes")), cx);
    });
    let saved = Settings::load(&home.settings()).expect("loaded");
    assert_eq!(saved.mcp[0].client_id.as_deref(), Some("registered"));
    assert_eq!(saved.mcp[0].client_secret_name, None);
    assert!(saved.mcp[0].login.is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_connector_with_a_token_or_a_program_is_kept_without_a_sign_in(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-no-sign-in", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    fill_connector(&view, cx, "notes", "secret");
    view.update(cx, |view, cx| {
        view.begin_connector(None, cx);
        let form = view.connector_form.get_mut().expect("the fields");
        form.by_program = true;
        form.name
            .update(cx, |input, cx| input.set_text("files", cx));
        form.program
            .update(cx, |input, cx| input.set_text("files-mcp", cx));
    });
    view.update(cx, |view, cx| view.submit_connector(cx));

    let saved = Settings::load(&home.settings()).expect("loaded");
    assert_eq!(
        saved
            .mcp
            .iter()
            .map(|server| server.name.as_str())
            .collect::<Vec<_>>(),
        ["notes", "files"]
    );
    assert!(saved.mcp.iter().all(|server| server.login.is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_connector_of_several_servers_is_one_card_in_the_worst_state_of_its_parts(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home(
        "connector-parts-card",
        json!({ "mcp": [{
            "name": "google",
            "parts": [
                {"name": "gmail", "url": "https://a.example/mcp"},
                {"name": "calendar", "url": "https://b.example/mcp"},
                {"name": "drive", "url": "https://c.example/mcp"}
            ]
        }] }),
    );
    connector_states::write(
        &PcStore::new(&home),
        Relayer::Daemon,
        &[
            (
                String::from("google_gmail"),
                State::Connected {
                    tools: 3,
                    icon: None,
                },
            ),
            (String::from("google_calendar"), State::NeedsLogin),
            (String::from("google_drive"), State::Failed(Trouble::Late)),
        ],
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");

    assert!(
        cx.debug_bounds("connector-login-google").is_some(),
        "a part that needs a login makes the one card offer the sign-in"
    );
    assert!(cx.debug_bounds("connector-login-google_gmail").is_none());
    assert!(cx.debug_bounds("forget-connector-google").is_some());

    connector_states::write(
        &PcStore::new(&home),
        Relayer::Daemon,
        &[
            (
                String::from("google_gmail"),
                State::Connected {
                    tools: 3,
                    icon: None,
                },
            ),
            (
                String::from("google_calendar"),
                State::Connected {
                    tools: 2,
                    icon: None,
                },
            ),
            (String::from("google_drive"), State::Failed(Trouble::Late)),
        ],
    );
    view.update(cx, |view, cx| {
        view.connector_states = connector_states::read(&PcStore::new(&home));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("connector-login-google").is_none(),
        "a failed part is shown, not signed in again"
    );

    view.update(cx, |view, cx| view.remove_connector("google", cx));
    assert!(
        view.read_with(cx, |view, _| view.connector_states.is_empty()),
        "removing it clears the states of every part"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_server_that_signs_in_only_known_apps_asks_for_the_client_id(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "connector-client-id",
        json!({ "mcp": [{ "name": "notes", "url": "https://notes.example/mcp" }] }),
    );
    connector_states::write(
        &PcStore::new(&home),
        Relayer::McpServer,
        &[(String::from("notes"), State::NeedsLogin)],
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");

    view.update(cx, |view, cx| {
        view.login_connector("notes", cx);
        view.signed_in("notes", None, Err(NotStarted::NeedsClientId), cx);
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("connector-client-id-login-notes").is_some(),
        "the row asks for the client ID"
    );

    view.update(cx, |view, cx| {
        view.signed_in("notes", None, Err(NotStarted::NotNeeded), cx);
    });
    assert!(
        view.read_with(cx, |view, _| view.connector_login.is_none()),
        "the next answer for the row replaces the ask"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_connectors_tile_waits_while_its_icon_is_looked_up_and_a_letter_shows_only_after(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home(
        "connector-icon-waits",
        json!({"mcp": [{"name": "plain", "url": "https://plain.example/mcp"}]}),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    fn none(_: &Path, _: &[Source]) -> bool {
        false
    }
    view.update(cx, |view, _| view.read_site_icons = none);
    click(cx, "section-connectors");

    let mark = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.connector_mark(&view.connectors[0]))
    };
    assert_eq!(
        mark(cx),
        Mark::Letter(String::from("P")),
        "the look found nothing"
    );

    view.update(cx, |view, _| {
        view.site_icons.clear();
        view.site_icons_task = Some(Task::ready(()));
    });
    assert_eq!(
        mark(cx),
        Mark::Reading,
        "while the icon is looked up, no letter stands in for it"
    );

    view.update(cx, |view, cx| {
        let source = view.connector_icon_sources(&view.connectors[0])[0].clone();
        view.show_site_icons(HashMap::from([(source, None)]), cx);
        view.keep_site_icons(HashMap::new(), cx);
    });
    assert_eq!(
        mark(cx),
        Mark::Letter(String::from("P")),
        "a look that cannot keep what it finds leaves the letter it showed, never the skeleton again"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_connector_of_ones_own_shows_the_icon_its_server_named_then_its_sites_then_a_letter(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home(
        "connector-icons",
        json!({"mcp": [
            {"name": "ownwork", "url": "https://ownwork.example/mcp"},
            {"name": "plain", "url": "https://plain.example/mcp"},
            {"name": "local", "command": "run-local"},
        ]}),
    );
    PcStore::new(&home)
        .keep_connector_states(
            Relayer::Daemon,
            &[(
                String::from("ownwork"),
                State::Connected {
                    tools: 1,
                    icon: Some(String::from("https://cdn.example/ownwork.png")),
                },
            )],
        )
        .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    fn icons(folder: &Path, sources: &[Source]) -> bool {
        assert_eq!(
            sources,
            [
                Source::Site(String::from("https://ownwork.example")),
                Source::Site(String::from("https://plain.example")),
                Source::Picture(String::from("https://cdn.example/ownwork.png")),
            ]
        );
        std::fs::create_dir_all(folder).expect("a folder");
        for source in sources {
            if let Some(path) = site_icons::path(folder, source) {
                std::fs::write(path, [1]).expect("written");
            }
        }
        true
    }
    view.update(cx, |view, _| view.read_site_icons = icons);
    click(cx, "section-connectors");

    let marks = view.read_with(cx, |view, _| {
        view.connectors
            .iter()
            .map(|server| view.connector_mark(server))
            .collect::<Vec<_>>()
    });
    let folder = root.join("cache/connectors");
    assert_eq!(
        marks,
        [
            Mark::Picture(
                site_icons::path(
                    &folder,
                    &Source::Picture(String::from("https://cdn.example/ownwork.png"))
                )
                .expect("a file")
            ),
            Mark::Picture(folder.join("plain.example.png")),
            Mark::Letter(String::from("L")),
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_sign_in_address_is_copied_with_an_icon_that_turns_into_a_check_for_a_while(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("connector-copy", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-connectors");
    fill_connector(&view, cx, "ownwork", "");
    view.update(cx, |view, cx| {
        if let Some(signing) = view
            .connector_form
            .get_mut()
            .and_then(|form| form.signing.as_mut())
        {
            signing.url = Some(
                dotori_http::WebAddress::parse("https://auth.example/authorize?x=1")
                    .expect("a web address"),
            );
        }
        cx.notify();
    });
    cx.run_until_parked();

    click(cx, "connector-url-copy");
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("https://auth.example/authorize?x=1")
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.copied.of("connector-url-copy")),
        (true, true),
        "the button shows its check"
    );
    cx.executor()
        .advance_clock(crate::window::parts::COPIED_FOR);
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.copied.of("connector-url-copy")),
        (false, true),
        "the check turns back into the copy mark"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_kept_connector_opens_in_its_form_and_saves_its_changes_in_place(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-edit", json!({}));
    let vault = Vault::without_keychain(&root);
    vault
        .set("connector:notes#00", "notes-secret", 1)
        .expect("kept");
    let kept = RelaySettings {
        name: String::from("notes"),
        url: Some(String::from("https://notes.example/mcp")),
        token_name: Some(String::from("connector:notes#00")),
        ..RelaySettings::default()
    };
    connector_add::rewrite(&home.settings(), |connectors| {
        *connectors = vec![kept.clone()];
        Ok::<_, String>(())
    })
    .expect("saved");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-connectors");
    click(cx, "connector-notes");
    settle(cx);
    let shown = view.read_with(cx, |view, cx| {
        let form = view.connector_form.get().expect("the form");
        (
            form.editing.clone(),
            form.name.read(cx).text().to_owned(),
            form.address.read(cx).text().to_owned(),
            form.token.read(cx).text().to_owned(),
        )
    });
    assert_eq!(
        shown,
        (
            Some(kept.clone()),
            String::from("notes"),
            String::from("https://notes.example/mcp"),
            String::new()
        ),
        "the kept token never comes back into the field"
    );
    assert!(cx.debug_bounds("connector-save").is_some());

    view.update(cx, |view, cx| {
        let form = view.connector_form.get_mut().expect("the form");
        form.name.update(cx, |input, cx| input.set_text("memo", cx));
    });
    click(cx, "connector-ask");
    click(cx, "connector-ask-changes");
    click(cx, "connector-save");

    let saved = Settings::load(&home.settings()).expect("loaded").mcp;
    assert_eq!(saved.len(), 1, "the connector is changed, not added");
    assert_eq!(saved[0].name, "memo");
    assert_eq!(saved[0].ask, Ask::Changes);
    assert_eq!(
        saved[0].token_name, kept.token_name,
        "an empty token field keeps the token"
    );
    assert!(view.read_with(cx, |view, _| view.connector_form.get().is_none()));

    click(cx, "connector-memo");
    settle(cx);
    view.update(cx, |view, cx| {
        let form = view.connector_form.get_mut().expect("the form");
        form.token
            .update(cx, |input, cx| input.set_text("memo-secret", cx));
    });
    click(cx, "connector-save");

    let saved = Settings::load(&home.settings()).expect("loaded").mcp;
    let token = saved[0].token_name.clone().expect("a token");
    assert_eq!(
        Vault::without_keychain(&root)
            .get(&token)
            .expect("read")
            .shown(),
        Some("memo-secret")
    );
    assert_eq!(
        Vault::without_keychain(&root)
            .get("connector:notes#00")
            .expect("read"),
        None,
        "the replaced token leaves the vault"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_kept_connector_cannot_take_the_name_of_another(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("connector-edit-taken", json!({}));
    let kept = ["notes", "memo"].map(|name| RelaySettings {
        name: String::from(name),
        url: Some(format!("https://{name}.example/mcp")),
        ..RelaySettings::default()
    });
    connector_add::rewrite(&home.settings(), |connectors| {
        *connectors = kept.to_vec();
        Ok::<_, String>(())
    })
    .expect("saved");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-connectors");
    click(cx, "connector-notes");
    settle(cx);
    view.update(cx, |view, cx| {
        let form = view.connector_form.get_mut().expect("the form");
        form.name.update(cx, |input, cx| input.set_text("memo", cx));
    });
    click(cx, "connector-save");

    assert_eq!(Settings::load(&home.settings()).expect("loaded").mcp, kept);
    assert!(view.read_with(cx, |view, _| view.connector_bad == Some(ConnectorBad::Name)));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_vault_is_searched_by_every_word_typed(cx: &mut TestAppContext) {
    use dotori_mcp::card::Account;
    use dotori_mcp::card::Accounts;

    let (home, root) = onboarding_home("vault-search", json!({}));
    let vault = Arc::new(Vault::without_keychain(&root));
    secrets::keep(
        &vault,
        "todoist",
        "tok-1",
        &[String::from("api.todoist.com")],
    )
    .expect("kept");
    let kept = accounts::VaultAccounts {
        vault: Arc::clone(&vault),
    };
    let coupang = Account {
        site: String::from("쿠팡"),
        origin: String::from("https://www.coupang.com"),
        id_label: Some(String::from("아이디")),
        id: Some(String::from("minji.example@mail.com")),
        password_label: String::from("비밀번호"),
        password: Secret::from("hunter22!"),
        trusted: false,
        page: Some(String::from("/login")),
        kept_ms: 0,
    };
    kept.keep(&coupang).expect("kept");
    kept.keep(&Account {
        id: Some(String::from("family@mail.com")),
        ..coupang.clone()
    })
    .expect("kept");
    kept.keep(&Account {
        site: String::from("네이버"),
        origin: String::from("https://nid.naver.com"),
        ..coupang
    })
    .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| view.read_site_icons = |_, _| false);
    click(cx, "section-vault");
    assert!(
        cx.debug_bounds("page-search").is_some(),
        "the vault's head has a search"
    );

    let shown = |query: &str, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            view.vault_search
                .update(cx, |input, cx| input.set_text(query, cx));
        });
        cx.run_until_parked();
        view.read_with(cx, |view, cx| {
            let (named, sites) = view.shown_vault(cx);
            let mut shown: Vec<String> = named.iter().map(|named| named.name.clone()).collect();
            shown.extend(
                sites
                    .iter()
                    .map(|site| format!("{} {}", site.site, site.id.as_deref().unwrap_or(""))),
            );
            shown
        })
    };
    assert_eq!(shown("", cx).len(), 4, "an empty search shows everything");
    assert_eq!(shown("TODOIST", cx), ["todoist"], "a secret by its name");
    assert_eq!(
        shown("api.todoist", cx),
        ["todoist"],
        "a secret by its host"
    );
    assert_eq!(
        shown("쿠팡 family", cx),
        ["쿠팡 family@mail.com"],
        "an account by its site and id together"
    );
    assert_eq!(
        shown("naver", cx),
        ["네이버 minji.example@mail.com"],
        "a site by its host"
    );
    assert!(shown("없는것", cx).is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_named_secret_and_a_linked_account_are_changed_without_showing_what_they_keep(
    cx: &mut TestAppContext,
) {
    use dotori_mcp::card::Account;
    use dotori_mcp::card::Accounts;

    let (home, root) = onboarding_home("vault-edit", json!({}));
    let vault = Arc::new(Vault::without_keychain(&root));
    secrets::keep(
        &vault,
        "todoist",
        "tok-1",
        &[String::from("api.todoist.com")],
    )
    .expect("kept");
    let kept = accounts::VaultAccounts {
        vault: Arc::clone(&vault),
    };
    kept.keep(&Account {
        site: String::from("쿠팡"),
        origin: String::from("https://www.coupang.com"),
        id_label: Some(String::from("아이디")),
        id: Some(String::from("minji.example@mail.com")),
        password_label: String::from("비밀번호"),
        password: Secret::from("hunter22!"),
        trusted: false,
        page: Some(String::from("/login")),
        kept_ms: 0,
    })
    .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-vault");
    click(cx, "secret-todoist");
    settle(cx);
    let fields = view.read_with(cx, |view, cx| {
        match &view.vault_form.get().expect("a form").edit {
            VaultEdit::Secret { hosts, value, .. } => (
                hosts.read(cx).text().to_owned(),
                value.read(cx).text().to_owned(),
            ),
            VaultEdit::Site { .. } => panic!("the secret's form"),
        }
    });
    assert_eq!(fields, (String::from("api.todoist.com"), String::new()));
    view.update(cx, |view, cx| {
        if let Some(VaultForm {
            edit: VaultEdit::Secret { hosts, .. },
            ..
        }) = view.vault_form.get()
        {
            hosts.update(cx, |input, cx| {
                input.set_text("api.todoist.com, todoist.com", cx);
            });
        }
    });
    click(cx, "vault-save");
    assert_eq!(
        view.read_with(cx, |view, _| view
            .vault_form
            .get()
            .and_then(|form| form.bad)),
        Some(VaultBad::Value),
        "the kept value never goes on to a host it was not given for"
    );
    assert_eq!(
        secrets::open(&vault, "todoist", None)
            .expect("opened")
            .hosts,
        ["api.todoist.com"]
    );
    view.update(cx, |view, cx| {
        if let Some(VaultForm {
            edit: VaultEdit::Secret { hosts, .. },
            ..
        }) = view.vault_form.get()
        {
            hosts.update(cx, |input, cx| input.set_text("api.todoist.com", cx));
        }
    });
    click(cx, "vault-save");
    let opened = secrets::open(&vault, "todoist", None).expect("opened");
    assert_eq!(
        opened.value.expose(),
        "tok-1",
        "an empty value field keeps the value"
    );
    assert!(view.read_with(cx, |view, _| view.vault_form.get().is_none()));
    click(cx, "secret-todoist");
    view.update(cx, |view, cx| {
        if let Some(VaultForm {
            edit: VaultEdit::Secret { hosts, value, .. },
            ..
        }) = view.vault_form.get()
        {
            hosts.update(cx, |input, cx| {
                input.set_text("api.todoist.com, todoist.com", cx);
            });
            value.update(cx, |input, cx| input.set_text("tok-2", cx));
        }
    });
    click(cx, "vault-save");
    let opened = secrets::open(&vault, "todoist", None).expect("opened");
    assert_eq!(opened.value.expose(), "tok-2");
    assert_eq!(opened.hosts, ["api.todoist.com", "todoist.com"]);
    assert!(view.read_with(cx, |view, _| view.vault_form.get().is_none()));

    let site = view.read_with(cx, |view, _| view.sites[0].name.clone());
    view.update(cx, |view, cx| view.edit_site(&site, cx));
    settle(cx);
    let (label, id) = view.read_with(cx, |view, cx| {
        match &view.vault_form.get().expect("a form").edit {
            VaultEdit::Site {
                label,
                id,
                password,
                ..
            } => {
                assert_eq!(password.read(cx).text(), "", "the password never shows");
                (
                    label.read(cx).text().to_owned(),
                    id.read(cx).text().to_owned(),
                )
            }
            VaultEdit::Secret { .. } => panic!("the account's form"),
        }
    });
    assert_eq!(label, "쿠팡");
    assert_eq!(id, "minji.example@mail.com");
    let label_to = |view: &mut SettingsView, text: &str, cx: &mut Context<SettingsView>| {
        if let Some(VaultForm {
            edit: VaultEdit::Site { label, .. },
            ..
        }) = view.vault_form.get_mut()
        {
            label.update(cx, |input, cx| input.set_text(text, cx));
        }
    };
    view.update(cx, |view, cx| label_to(view, "  ", cx));
    click(cx, "vault-save");
    assert!(view.read_with(cx, |view, _| {
        view.vault_form
            .get()
            .is_some_and(|form| form.bad == Some(VaultBad::Label))
    }));
    assert_eq!(
        kept.find("https://www.coupang.com").expect("read")[0].site,
        "쿠팡"
    );
    view.update(cx, |view, cx| {
        label_to(view, "장보기 쿠팡", cx);
        if let Some(VaultForm {
            edit:
                VaultEdit::Site {
                    id,
                    password,
                    trusted,
                    ..
                },
            ..
        }) = view.vault_form.get_mut()
        {
            id.update(cx, |input, cx| input.set_text("minji@mail.com", cx));
            password.update(cx, |input, cx| input.set_text("new-pass", cx));
            *trusted = true;
        }
    });
    click(cx, "vault-save");

    let found = kept.find("https://www.coupang.com").expect("read");
    assert_eq!(found.len(), 1, "the account is changed, not added");
    assert_eq!(found[0].id.as_deref(), Some("minji@mail.com"));
    assert_eq!(found[0].password.expose(), "new-pass");
    assert_eq!(found[0].site, "장보기 쿠팡");
    assert!(found[0].trusted);
    let shown = view.read_with(cx, |view, _| view.sites.clone());
    assert_eq!(shown[0].id.as_deref(), Some("minji@mail.com"));
    assert_eq!(shown[0].site, "장보기 쿠팡");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn hosts_that_are_not_bare_names_hold_the_secret_as_it_was(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("vault-edit-hosts", json!({}));
    let vault = Vault::without_keychain(&root);
    secrets::keep(
        &vault,
        "todoist",
        "tok-1",
        &[String::from("api.todoist.com")],
    )
    .expect("kept");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-vault");
    click(cx, "secret-todoist");
    settle(cx);
    view.update(cx, |view, cx| {
        if let Some(VaultForm {
            edit: VaultEdit::Secret { hosts, .. },
            ..
        }) = view.vault_form.get()
        {
            hosts.update(cx, |input, cx| input.set_text("https://*.todoist.com", cx));
        }
    });
    click(cx, "vault-save");

    let form = view.read_with(cx, |view, _| {
        view.vault_form
            .get()
            .map(|form| (form.bad, form.note.is_some()))
    });
    assert_eq!(form, Some((Some(VaultBad::Hosts), true)));
    assert_eq!(
        secrets::open(&vault, "todoist", None)
            .expect("opened")
            .hosts,
        ["api.todoist.com"]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_kept_connector_and_a_vault_entry_fold_out_and_back_in(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("fold-rows", json!({}));
    let vault = Vault::without_keychain(&root);
    secrets::keep(
        &vault,
        "todoist",
        "tok-1",
        &[String::from("api.todoist.com")],
    )
    .expect("kept");
    let kept = RelaySettings {
        name: String::from("notes"),
        url: Some(String::from("https://notes.example/mcp")),
        ..RelaySettings::default()
    };
    connector_add::rewrite(&home.settings(), |connectors| {
        *connectors = vec![kept.clone()];
        Ok::<_, String>(())
    })
    .expect("saved");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    for (section, row) in [
        ("section-connectors", "connector-notes"),
        ("section-vault", "secret-todoist"),
    ] {
        click(cx, section);
        assert_eq!(
            moved_while(cx, |cx| click(cx, row)),
            ["expand"],
            "{row} folds out"
        );
        settle(cx);
        assert_eq!(
            moved_while(cx, |cx| click(cx, row)),
            ["expand"],
            "{row} folds back in"
        );
        let open = view.read_with(cx, |view, cx| {
            let form = |key| {
                view.connector_form
                    .find(key, cx)
                    .map(|form| form.opens())
                    .or_else(|| view.vault_form.find(key, cx).map(|form| form.opens()))
            };
            form(row)
        });
        assert_eq!(open, Some(false), "{row} stays drawn while it folds");
        settle(cx);
        let gone = view.read_with(cx, |view, cx| {
            view.connector_form.find(row, cx).is_none() && view.vault_form.find(row, cx).is_none()
        });
        assert!(gone, "{row} is dropped once shut");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_removed_runner_folding_shut_never_shows_under_the_row_that_takes_its_place(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("providers-fold-remove", claude_account_settings());
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-sub-sessions");
    click(cx, "provider-0");
    settle(cx);
    click(cx, "provider-1");
    click(cx, "remove-provider-0");
    let under = view.read_with(cx, |view, cx| {
        let left = view.providers.first().expect("the other runner");
        view.provider_form
            .find(&provider_key(Some(left)), cx)
            .map(|form| (form.opens(), form.item.at))
    });
    assert_eq!(
        under,
        Some((true, Some(0))),
        "the runner left keeps its own open form, not the removed one's"
    );
    settle(cx);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_login_switch_keeps_the_choice_for_this_pc(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("login", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");
    assert!(view.read_with(cx, |view, _| view.starts_at_login));

    click(cx, LOGIN_SWITCH);
    assert!(!view.read_with(cx, |view, _| view.starts_at_login));
    assert_eq!(PcStore::new(&home).starts_at_login(), Ok(false));

    click(cx, LOGIN_SWITCH);
    assert!(view.read_with(cx, |view, _| view.starts_at_login));
    assert_eq!(PcStore::new(&home).starts_at_login(), Ok(true));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn safe_commands_run_at_once_until_the_owner_turns_the_switch_off(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("commands", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-general");
    let asks = |home: &Home| {
        Settings::load(&home.settings())
            .expect("loaded")
            .commands_ask
    };
    assert!(!view.read_with(cx, |view, _| view.commands_ask));

    click(cx, COMMANDS_SWITCH);
    assert!(view.read_with(cx, |view, _| view.commands_ask));
    assert!(asks(&home));

    click(cx, COMMANDS_SWITCH);
    assert!(!view.read_with(cx, |view, _| view.commands_ask));
    assert!(!asks(&home));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_login_switch_shows_a_choice_made_while_the_window_was_open(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("login-elsewhere", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    PcStore::new(&home)
        .set_starts_at_login(false)
        .expect("kept");
    click(cx, "section-general");

    assert!(!view.read_with(cx, |view, _| view.starts_at_login));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_about_page_names_the_version_and_the_source(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("about", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-about");

    assert_eq!(view.read_with(cx, |view, _| view.section), Section::About);
    assert!(cx.debug_bounds("about-version").is_some());
    assert!(cx.debug_bounds("about-source").is_some());
    assert!(cx.debug_bounds("about-issues").is_some());
    assert!(cx.debug_bounds("about-home").is_some());
    assert!(cx.debug_bounds("about-home-open").is_some());
    let _ = std::fs::remove_dir_all(&root);
}

fn newer_release(installer: bool) -> Release {
    Release {
        version: String::from("9.0.0"),
        page: String::from("https://github.com/acme/dotori/releases/tag/v9.0.0"),
        installer: installer.then(|| Installer {
            kind: crate::releases::Kind::MacDisk,
            name: String::from("dotori-v9.0.0-macos-arm64.dmg"),
            url: String::from("https://example.com/dotori.dmg"),
            sums: String::from("https://example.com/SHA256SUMS"),
            signature: String::from("https://example.com/SHA256SUMS.sig"),
            size: 100,
        }),
    }
}

#[gpui::test]
fn the_about_page_offers_a_newer_version_it_finds(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("about-newer", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        view.ask_releases = |_| Ok(Some(newer_release(true)));
        view.install = |_, _, installer, got| {
            got(installer.size / 2);
            Ok(Updated::Restarting)
        };
        view.open_file = |_, _| panic!("nothing is left for the owner to open");
    });

    click(cx, "section-about");
    cx.run_until_parked();

    assert_eq!(
        view.read_with(cx, |view, _| view.newer.clone()),
        Newer::Out(newer_release(true), Fetch::Ready)
    );
    assert!(cx.debug_bounds("about-changes").is_some());
    click(cx, "about-update");
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |view, _| view.newer.clone()),
        Newer::Out(newer_release(true), Fetch::Updating)
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.got.load(Ordering::Relaxed)),
        50
    );
    assert!(cx.debug_bounds("about-update-filled").is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_update_button_fills_as_far_as_the_download_got() {
    assert_eq!(filled(0, 200), 0.);
    assert_eq!(filled(50, 200), 0.25);
    assert_eq!(filled(300, 200), 1.);
    assert_eq!(filled(50, 0), 0.);
}

#[gpui::test]
fn an_installer_dotori_cannot_put_in_place_itself_is_opened_for_the_owner(cx: &mut TestAppContext) {
    static OPENED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let (home, root) = onboarding_home("about-by-hand", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        view.ask_releases = |_| Ok(Some(newer_release(true)));
        view.install = |_, _, _, _| Ok(Updated::ByHand(PathBuf::from("/tmp/dotori.dmg")));
        view.open_file = |path, _| *OPENED.lock().expect("unpoisoned") = Some(path.to_owned());
    });

    click(cx, "section-about");
    cx.run_until_parked();
    click(cx, "about-update");
    cx.run_until_parked();

    assert_eq!(
        OPENED.lock().expect("unpoisoned").as_deref(),
        Some(Path::new("/tmp/dotori.dmg"))
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.newer.clone()),
        Newer::Out(newer_release(true), Fetch::Ready)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_about_page_asks_for_a_newer_version_once(cx: &mut TestAppContext) {
    static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let (home, root) = onboarding_home("about-once", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        view.ask_releases = |_| {
            ASKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(None)
        };
    });

    click(cx, "section-about");
    cx.run_until_parked();
    click(cx, "section-profile");
    click(cx, "section-about");
    cx.run_until_parked();

    assert_eq!(ASKED.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(
        view.read_with(cx, |view, _| view.newer.clone()),
        Newer::Latest
    );
    assert!(cx.debug_bounds("about-update").is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_failed_download_offers_the_update_again(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("about-failed", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        view.ask_releases = |_| Ok(Some(newer_release(true)));
        view.install = |_, _, _, _| Err(Unfetched::Failed(String::from("offline")));
    });

    click(cx, "section-about");
    cx.run_until_parked();
    click(cx, "about-update");
    cx.run_until_parked();

    assert_eq!(
        view.read_with(cx, |view, _| view.newer.clone()),
        Newer::Out(newer_release(true), Fetch::Failed)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_installer_the_checksums_do_not_vouch_for_opens_the_page_instead(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("about-unverified", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        view.ask_releases = |_| Ok(Some(newer_release(true)));
        view.install = |_, _, _, _| Err(Unfetched::Unverified);
        view.open_file = |_, _| panic!("an unverified installer is never opened");
    });

    click(cx, "section-about");
    cx.run_until_parked();
    click(cx, "about-update");
    cx.run_until_parked();

    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/acme/dotori/releases/tag/v9.0.0")
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.newer.clone()),
        Newer::Out(newer_release(true), Fetch::Failed)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_release_without_this_pc_s_installer_opens_its_page(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("about-page", json!({}));
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();
    view.update(cx, |view, _| {
        view.ask_releases = |_| Ok(Some(newer_release(false)));
        view.install = |_, _, _, _| panic!("nothing is installed");
    });

    click(cx, "section-about");
    cx.run_until_parked();
    click(cx, "about-update");
    cx.run_until_parked();

    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/acme/dotori/releases/tag/v9.0.0")
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.newer.clone()),
        Newer::Out(newer_release(false), Fetch::Ready)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_usage_section_sums_what_this_pc_counted_over_the_chosen_span(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("usage-section", json!({}));
    let usage = crate::usage::Usage::of(&home);
    let now = dotori_core::clock::now_ms();
    let tokens = dotori_core::llm::Tokens {
        input: 10,
        cache_read: 200,
        cache_write: 30,
        output: 4,
    };
    usage
        .add(
            now,
            "claude-sonnet-5-6",
            dotori_core::llm::Work::Reply,
            tokens,
        )
        .expect("counted");
    usage
        .add(
            now - 60 * 24 * 60 * 60 * 1000,
            "claude-haiku-5-5",
            dotori_core::llm::Work::Task,
            tokens,
        )
        .expect("counted");
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) = cx.add_window_view(|window, cx| SettingsView::new(home, settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-usage");
    let today = view.read_with(cx, |view, _| view.usage.clone());
    view.update(cx, |view, cx| {
        view.show_span(Span::All);
        cx.notify();
    });
    cx.run_until_parked();
    let all = view.read_with(cx, |view, _| view.usage.clone());

    let models = |shown: &usage::Shown| match shown {
        usage::Shown::Read(report) => report
            .models
            .iter()
            .map(|(model, sum)| (model.clone(), sum.tokens()))
            .collect::<Vec<_>>(),
        other => panic!("not read: {other:?}"),
    };
    assert_eq!(models(&today), [(String::from("claude-sonnet-5-6"), 244)]);
    assert_eq!(models(&all).len(), 2);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_phone_reads_the_usage_worded_as_the_section_shows_it() {
    use dotori_link::window::UsageSpan;
    let (home, root) = onboarding_home("usage-phone", json!({}));
    let usage = crate::usage::Usage::of(&home);
    let zone = jiff::tz::TimeZone::UTC;
    let empty = usage_worded(&usage, &zone, UsageSpan::Today);
    assert_eq!(empty.empty.as_deref(), Some(words().usage.empty));
    assert_eq!(empty.spans.len(), 4);
    assert!(empty.totals.is_empty());

    let tokens = dotori_core::llm::Tokens {
        input: 1200,
        cache_read: 0,
        cache_write: 0,
        output: 34,
    };
    usage
        .add(
            dotori_core::clock::now_ms(),
            "claude-sonnet-5-6",
            dotori_core::llm::Work::Reply,
            tokens,
        )
        .expect("counted");
    let week = usage_worded(&usage, &zone, UsageSpan::Week);
    assert_eq!(week.span, UsageSpan::Week);
    assert_eq!(week.empty, None);
    assert_eq!(week.totals.len(), 4);
    assert_eq!(week.totals[0].value, (words().usage.tokens)(1200));
    assert_eq!(week.bars.len(), 7);
    assert_eq!(week.bars.iter().map(|bar| bar.height).max(), Some(1000));
    assert_eq!(week.models.rows.len(), 1);
    assert_eq!(week.models.rows[0].name, "claude-sonnet-5-6");
    assert_eq!(week.works.rows[0].name, words().usage.reply);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_registered_coding_agent_is_picked_to_carry_the_conversation(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home(
        "chat-agent",
        json!({
            "sub_sessions": {
                "providers": [
                    { "id": "p1", "label": "Claude Code", "kind": "claude-code" },
                    { "id": "p2", "label": "Antigravity", "kind": "antigravity" },
                ],
            },
        }),
    );
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();
    click(cx, "section-model");

    click(cx, "chat-picker");
    let offered: Vec<String> = view.read_with(cx, |view, cx| {
        let (_, picks) = view.shown_picks(cx).expect("open");
        picks.into_iter().map(|pick| pick.value).collect()
    });
    assert_eq!(offered, ["", "claude-code"], "Antigravity is not offered");
    click(cx, "chat-picker-claude-code");
    let saved = Settings::load(&home.settings()).expect("saved");
    assert_eq!(saved.chat_agent, Some(RunnerKind::ClaudeCode));
    assert_eq!(saved.sub_sessions.expect("providers").providers.len(), 2);

    click(cx, "chat-picker");
    click(cx, "chat-picker-default");
    let saved = Settings::load(&home.settings()).expect("saved");
    assert_eq!(saved.chat_agent, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_key_step_never_puts_a_saved_key_back_in_its_field_and_goes_on_with_it(
    cx: &mut TestAppContext,
) {
    let (home, root) = onboarding_home("onboarding-kept-key", key_absent());
    keep(&root, &[ANTHROPIC_KEY]);
    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::onboarding(home, settings, window, cx));
    cx.run_until_parked();
    walk_to(&view, cx, Step::Key);
    let shown = |view: &Entity<SettingsView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| view.api_key.read(cx).text().to_owned())
    };
    assert_eq!(shown(&view, cx), "");
    click(cx, "openai");
    click(cx, "anthropic");
    assert_eq!(shown(&view, cx), "");
    checked_as(&view, cx, |_, _, _| answered(Ok(())));

    click(cx, "next");

    assert_eq!(walked(&view, cx), Some(Step::Look));
    assert_eq!(shown(&view, cx), "");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_script_connector_shows_in_settings_changes_ask_and_removes_its_grant(cx: &mut TestAppContext) {
    let (home, root) = onboarding_home("script-connector-ui", json!({}));
    let connectors = crate::script_connectors::ScriptConnectors::of(&home);
    let meta = crate::script_connectors::ConnectorMeta {
        name: String::from("imap"),
        description: String::from("Read mail"),
        hosts: vec![String::from("imap.gmail.com")],
        vault_names: Vec::new(),
        tools: vec![crate::script_connectors::file::ToolDef {
            name: String::from("inbox"),
            description: String::from("List inbox"),
            read_only: true,
            input: json!({ "type": "object", "properties": {} }),
        }],
    };
    let source =
        crate::script_connectors::file::format(&meta, "async function call() { return {}; }");
    let draft = crate::script_connectors::Draft {
        name: String::from("imap"),
        meta,
        source,
        base_hash: None,
    };
    connectors.save(&draft, 1000).expect("saved");
    std::fs::write(
        connectors.folder().join("broken_one.js"),
        "not valid javascript at all {{{",
    )
    .expect("broken written");
    let vault = Vault::without_keychain(&root);
    crate::grants::allow_connector(&vault, &draft.grant_name()).expect("granted");

    let settings = Settings::load(&home.settings()).expect("loaded");
    let (view, cx) =
        cx.add_window_view(|window, cx| SettingsView::new(home.clone(), settings, window, cx));
    cx.run_until_parked();

    click(cx, "section-connectors");
    assert!(
        !view.read_with(cx, |view, _| view.picks_connector()),
        "having a script connector should show the list instead of the empty picker"
    );
    assert!(
        view.read_with(cx, |view, _| view.script_listing.broken.len() == 1),
        "broken script connector should be listed"
    );

    let moved = moved_while(cx, |cx| click(cx, "script-connector-imap"));
    assert_eq!(moved, vec!["expand"]);

    let moved = moved_while(cx, |cx| click(cx, "script-ask-imap-every"));
    assert_eq!(moved, vec!["switch"]);
    assert_eq!(
        connectors.get("imap").expect("get").expect("present").ask,
        Ask::Every
    );

    click(cx, "forget-script-connector-imap");
    assert!(connectors.get("imap").expect("get").is_none());
    assert!(
        !crate::grants::connector_granted(&vault, &draft.grant_name()).expect("checked"),
        "removing script connector from settings should clear its vault grant"
    );
    let _ = std::fs::remove_dir_all(&root);
}
