use super::store::put;
use super::store::without_old_sub_sessions;
use super::store::write;
use dotori_connectors::llm::DEFAULT_SYSTEM;
use dotori_connectors::llm::anthropic::DEFAULT_MAX_TOKENS;
use dotori_core::carried::Room;
use dotori_core::clock::now_ms;
use dotori_mcp::oauth::Store;
use dotori_mcp::relay::Auth;
use dotori_mcp::relay::GivenToken;
use dotori_mcp::relay::Login;
use dotori_mcp::relay::Reach;
use dotori_secret::Secret;
use rusqlite::Connection;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;

use super::*;

fn parse(parts: Value) -> Result<Settings, serde_json::Error> {
    serde_json::from_value(parts)
}

static NEXT_STORE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn store(name: &str) -> PathBuf {
    let n = NEXT_STORE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let folder =
        std::env::temp_dir().join(format!("dotori-settings-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder.join("settings.sqlite3")
}

struct NoLogins;

impl Store for NoLogins {
    fn read(&self, _: &str) -> Option<Secret<String>> {
        None
    }

    fn write(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}

fn no_logins() -> Arc<dyn Store> {
    Arc::new(NoLogins)
}

fn kept(name: &str, settings: &Settings) -> Settings {
    let path = store(name);
    settings.save(&path).expect("saved");
    let loaded = Settings::load(&path).expect("loaded");
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
    loaded
}

#[test]
fn no_parts_mean_anthropic_with_every_default() {
    assert_eq!(parse(json!({})).expect("parsed"), Settings::default());
}

#[test]
fn a_missing_file_means_every_default_and_no_changes_yet() {
    let path = store("missing");

    assert_eq!(Settings::load(&path).expect("loaded"), Settings::default());
    assert_eq!(changes(&path), Some(0));
    assert!(!path.exists(), "looking does not make the file");
}

#[test]
fn every_saved_change_is_counted_once_and_a_save_that_changes_nothing_is_not() {
    let path = store("changes");
    let mut settings = Settings::default();

    settings.save(&path).expect("saved");
    let first = changes(&path).expect("counted");
    settings.save_parts(&path, &["model"]).expect("saved");
    assert_eq!(changes(&path), Some(first), "nothing changed");

    settings.pc = Some(PcSettings {
        name: Some(String::from("서재")),
    });
    settings.save_parts(&path, &["pc"]).expect("saved");
    assert_eq!(changes(&path), Some(first + 1));
    settings.pc = None;
    settings.save_parts(&path, &["pc"]).expect("saved");
    assert_eq!(changes(&path), Some(first + 2));
    assert_eq!(Settings::load(&path).expect("loaded"), settings);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn saving_some_parts_leaves_the_others_as_they_are() {
    let path = store("parts");
    Settings {
        peers: Some(PeerSettings { off: true }),
        memory: Some(MemorySettings::default()),
        ..Settings::default()
    }
    .save(&path)
    .expect("saved");
    let changed = Settings {
        model: ModelSettings::OpenaiCompatible {
            base_url: String::from("http://x"),
            model: String::from("m"),
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        },
        ..Settings::default()
    };

    changed
        .save_parts(&path, &["model", "memory"])
        .expect("saved");

    let now = Settings::load(&path).expect("loaded");
    assert_eq!(now.model, changed.model);
    assert_eq!(now.memory, None);
    assert_eq!(now.peers, Some(PeerSettings { off: true }));
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn writers_saving_different_parts_at_once_lose_neither() {
    let path = store("together");
    Settings::default().save(&path).expect("saved");
    let writers: Vec<_> = (0..4)
        .map(|writer| {
            let path = path.clone();
            std::thread::spawn(move || {
                for round in 0..20 {
                    let settings = Settings {
                        pc: Some(PcSettings {
                            name: Some(format!("pc {round}")),
                        }),
                        assistant: Some(AssistantSettings {
                            name: Some(format!("assistant {round}")),
                            character: None,
                        }),
                        ..Settings::default()
                    };
                    let part = if writer % 2 == 0 { "pc" } else { "assistant" };
                    settings.save_parts(&path, &[part]).expect("saved");
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().expect("finished");
    }

    let now = Settings::load(&path).expect("loaded");
    assert_eq!(now.pc.and_then(|pc| pc.name).as_deref(), Some("pc 19"));
    assert_eq!(
        now.assistant
            .and_then(|assistant| assistant.name)
            .as_deref(),
        Some("assistant 19")
    );
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn an_openai_compatible_server_needs_an_address_and_a_model() {
    let settings = parse(json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://localhost:11434/v1",
            "model": "qwen3"
        }
    }))
    .expect("parsed");

    assert_eq!(
        settings.model,
        ModelSettings::OpenaiCompatible {
            base_url: String::from("http://localhost:11434/v1"),
            model: String::from("qwen3"),
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        }
    );
    assert!(parse(json!({"model": {"provider": "openai-compatible", "model": "x"}})).is_err());
}

#[test]
fn openai_needs_a_model_and_reads_its_key_under_openais_name() {
    let settings =
        parse(json!({"model": {"provider": "openai", "model": "gpt-a"}})).expect("parsed");
    let asked = std::cell::RefCell::new(Vec::new());

    let missing = settings
        .model(&home(), |name| {
            asked.borrow_mut().push(name.to_owned());
            None
        })
        .err()
        .expect("needs a key");

    assert_eq!(
        settings.model,
        ModelSettings::Openai {
            model: String::from("gpt-a"),
            base_url: None,
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        }
    );
    assert_eq!(asked.into_inner(), [OPENAI_KEY]);
    assert_eq!(
        missing.to_string(),
        "give your OpenAI API key in the settings window"
    );
    assert!(
        settings
            .model(&home(), |name| (name == OPENAI_KEY)
                .then(|| Secret::from("k")))
            .is_ok()
    );
    assert!(settings.used_secrets().contains(&String::from(OPENAI_KEY)));
    assert!(parse(json!({"model": {"provider": "openai"}})).is_err());
    assert_eq!(kept("openai", &settings), settings);
}

#[test]
fn an_openai_form_without_a_model_is_refused() {
    let form = Form {
        provider: Provider::Openai,
        ..Form::default()
    };

    assert_eq!(
        form.settings(),
        Err(String::from(words().settings.openai_needs_model))
    );
}

#[test]
fn a_key_goes_only_to_an_https_address_or_one_on_this_pc() {
    for provider in [Provider::Anthropic, Provider::Openai] {
        let form = |address: &str| Form {
            provider,
            model: Some(String::from("m")),
            base_url: Some(address.to_owned()),
            ..Form::default()
        };
        for refused in [
            "http://proxy.example.com",
            "http://192.168.0.5:8080",
            "file:///tmp/x",
        ] {
            assert_eq!(
                form(refused).settings(),
                Err(String::from(words().settings.key_address_not_https)),
                "{refused}"
            );
        }
        for kept in ["https://proxy.example.com", "http://127.0.0.1:8080"] {
            assert!(form(kept).settings().is_ok(), "{kept}");
        }
    }
    let local = Form {
        provider: Provider::OpenaiCompatible,
        model: Some(String::from("m")),
        base_url: Some(String::from("http://192.168.0.5:11434/v1")),
        ..Form::default()
    };
    assert!(local.settings().is_ok());
}

#[test]
fn a_key_in_the_settings_is_refused() {
    assert!(parse(json!({"model": {"provider": "anthropic", "api_key": "sk-ant"}})).is_err());
}

#[test]
fn the_anthropic_key_is_the_one_kept_under_its_name() {
    let settings = Settings::default();

    let error = settings
        .model(&home(), |_| None)
        .err()
        .expect("needs a key");
    assert!(matches!(&error, ModelError::MissingKey { name, .. } if name == ANTHROPIC_KEY));
    assert_eq!(
        error.to_string(),
        "give your Anthropic API key in the settings window"
    );
    assert!(
        settings
            .model(&home(), |name| (name == ANTHROPIC_KEY)
                .then(|| Secret::from("k")))
            .is_ok()
    );
}

#[test]
fn the_settings_cannot_name_where_a_key_is_read_from() {
    assert!(parse(json!({"model": {"provider": "anthropic", "api_key_env": "MY_KEY"}})).is_err());
    assert!(parse(json!({"slack": {"owner": "U1", "bot_token_env": "MY_BOT"}})).is_err());
    assert!(parse(json!({"telegram": {"owner": 42, "token_env": "MY_TG"}})).is_err());
    assert!(parse(json!({"mcp": [{"name": "n", "url": "https://a", "token_env": "T"}]})).is_err());
}

#[test]
fn an_openai_compatible_server_is_sent_the_key_kept_under_dotoris_name_or_none() {
    let settings = parse(json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://a",
            "model": "m"
        }
    }))
    .expect("parsed");
    let asked = std::cell::RefCell::new(Vec::new());

    settings
        .model(&home(), |name| {
            asked.borrow_mut().push(name.to_owned());
            None
        })
        .expect("a server needs no key");

    assert_eq!(asked.into_inner(), [MODEL_KEY]);
}

#[test]
fn settings_written_back_read_the_same() {
    let settings =
        parse(json!({"model": {"provider": "anthropic", "effort": "low"}})).expect("parsed");

    assert_eq!(kept("written-back", &settings), settings);

    let openai = parse(json!({
        "model": {"provider": "openai", "model": "gpt-6", "effort": "low"}
    }))
    .expect("parsed");
    assert_eq!(kept("written-back-openai", &openai), openai);

    let compatible = parse(json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://localhost:11434/v1",
            "model": "qwen3",
            "effort": "none"
        }
    }))
    .expect("parsed");
    assert_eq!(kept("written-back-compatible", &compatible), compatible);
}

#[test]
fn a_language_written_back_reads_the_same() {
    let settings = parse(json!({"language": "ko"})).expect("parsed");

    assert_eq!(settings.language, Some(Language::Korean));
    assert_eq!(kept("language", &settings), settings);
}

#[test]
fn a_form_round_trips_through_the_settings_it_shows() {
    let earlier = ModelSettings::Anthropic {
        model: None,
        base_url: None,
        max_tokens: Some(8000),
        context_window: Some(400_000),
        summary_context_window: Some(150_000),
        effort: Some(String::from("low")),
        summary_model: None,
    };

    let form = Form::of(&earlier);

    assert_eq!(form.clone().settings().expect("valid"), earlier);
    let switched = Form {
        provider: Provider::OpenaiCompatible,
        model: Some(String::from("qwen3")),
        base_url: Some(String::from("http://localhost:11434/v1")),
        ..form.clone()
    };
    let compatible = ModelSettings::OpenaiCompatible {
        base_url: String::from("http://localhost:11434/v1"),
        model: String::from("qwen3"),
        max_tokens: Some(8000),
        context_window: Some(400_000),
        summary_context_window: Some(150_000),
        effort: Some(String::from("low")),
        summary_model: None,
    };
    assert_eq!(switched.settings().expect("valid"), compatible);
    assert_eq!(Form::of(&compatible).settings().expect("valid"), compatible);

    let openai = ModelSettings::Openai {
        model: String::from("gpt-6"),
        base_url: None,
        max_tokens: Some(8000),
        context_window: Some(400_000),
        summary_context_window: Some(150_000),
        effort: Some(String::from("none")),
        summary_model: None,
    };
    assert_eq!(Form::of(&openai).settings().expect("valid"), openai);
}

#[test]
fn a_form_shows_only_the_capacity_the_settings_name() {
    let form = Form::of(&ModelSettings::default());

    assert_eq!(form.context_window, None);
    assert_eq!(form.max_tokens, None);
}

#[test]
fn a_form_that_names_no_capacity_writes_none_for_either_provider() {
    let anthropic = Form::default();
    let openai = Form {
        provider: Provider::OpenaiCompatible,
        base_url: Some(String::from("http://localhost:11434/v1")),
        model: Some(String::from("qwen3")),
        ..Form::default()
    };

    assert_eq!(
        anthropic.settings().expect("valid"),
        ModelSettings::default()
    );
    let ModelSettings::OpenaiCompatible {
        max_tokens,
        context_window,
        ..
    } = openai.settings().expect("valid")
    else {
        panic!("the form is OpenAI compatible");
    };
    assert_eq!((max_tokens, context_window), (None, None));
}

#[test]
fn an_anthropic_reply_limit_equal_to_the_default_is_not_pinned_in_the_file() {
    let form = Form {
        max_tokens: Some(DEFAULT_MAX_TOKENS),
        ..Form::default()
    };

    assert_eq!(form.settings().expect("valid"), ModelSettings::default());
    let openai = Form {
        provider: Provider::OpenaiCompatible,
        base_url: Some(String::from("http://localhost:11434/v1")),
        model: Some(String::from("qwen3")),
        max_tokens: Some(DEFAULT_MAX_TOKENS),
        ..Form::default()
    };
    let ModelSettings::OpenaiCompatible { max_tokens, .. } = openai.settings().expect("valid")
    else {
        panic!("the form is OpenAI compatible");
    };
    assert_eq!(
        max_tokens,
        Some(DEFAULT_MAX_TOKENS),
        "a server has no default to match"
    );
}

#[test]
fn a_reply_limit_larger_than_the_context_window_is_seen() {
    let form = |provider, max_tokens, context_window| Form {
        provider,
        max_tokens,
        context_window,
        ..Form::default()
    };

    let claude = Provider::Anthropic;
    assert!(form(claude, Some(9000), Some(8000)).reply_exceeds_window());
    assert!(form(claude, None, Some(8000)).reply_exceeds_window());
    assert!(!form(Provider::Openai, None, Some(8000)).reply_exceeds_window());
    assert!(!form(Provider::OpenaiCompatible, None, Some(8000)).reply_exceeds_window());
    assert!(!form(claude, Some(8000), Some(8000)).reply_exceeds_window());
    assert!(!form(claude, Some(9000), None).reply_exceeds_window());
}

#[test]
fn an_openai_compatible_model_without_capacity_sends_no_reply_limit() {
    let settings = parse(json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://localhost:11434/v1",
            "model": "qwen3"
        }
    }))
    .expect("parsed");

    let model = settings.model(&home(), |_: &str| None).expect("built");

    assert_eq!(model.room(), Room::DEFAULT);
    let ModelSettings::OpenaiCompatible {
        max_tokens,
        context_window,
        ..
    } = Form::of(&settings.model).settings().expect("valid")
    else {
        panic!("the form is OpenAI compatible");
    };
    assert_eq!((max_tokens, context_window), (None, None));
}

#[test]
fn an_openai_compatible_form_without_an_address_is_refused() {
    let form = Form {
        provider: Provider::OpenaiCompatible,
        model: Some(String::from("qwen3")),
        ..Form::default()
    };

    assert!(form.settings().is_err());
}

fn channels(
    settings: &Settings,
    key: impl Fn(&str) -> Option<Secret<String>>,
) -> Result<Vec<Arc<dyn dotori_core::channel::Channel>>, String> {
    let (built, off) = settings.channels(key);
    if off.is_empty() {
        Ok(built
            .into_iter()
            .map(|built| built as Arc<dyn dotori_core::channel::Channel>)
            .collect())
    } else {
        Err(off.join("; "))
    }
}

#[test]
fn without_a_slack_section_there_is_no_other_channel() {
    assert!(
        channels(&Settings::default(), |_| None)
            .expect("built")
            .is_empty()
    );
}

#[test]
fn slack_takes_both_tokens_kept_under_their_names_and_names_the_owner() {
    let settings = parse(json!({"slack": {"owner": "U012AB3CD"}})).expect("parsed");
    let missing = channels(&settings, |_| None).err().expect("needs tokens");
    assert!(missing.contains("app token"), "{missing}");
    let only_app = channels(&settings, |name| {
        (name == SLACK_APP_KEY).then(|| Secret::from("xapp"))
    })
    .err()
    .expect("needs the bot token");
    assert!(only_app.contains("bot token"), "{only_app}");

    let built = channels(&settings, |_| Some(Secret::from("token"))).expect("built");
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].id().as_str(), "slack");
}

#[test]
fn slack_stays_off_until_it_knows_whose_messages_to_hear() {
    let key = |_: &str| Some(Secret::from("token"));
    for text in [json!({"slack": {}}), json!({"slack": {"owner": "  "}})] {
        let settings = parse(text).expect("parsed");
        let error = channels(&settings, key).err().expect("needs the owner");
        assert!(error.contains("user id"), "{error}");
    }
}

#[test]
fn a_slack_token_in_the_settings_is_refused() {
    assert!(parse(json!({"slack": {"bot_token": "xoxb-1"}})).is_err());
}

#[test]
fn slack_settings_survive_a_save() {
    let settings = parse(json!({"model": {"provider": "anthropic"}, "slack": {"owner": "U1"}}))
        .expect("parsed");
    assert_eq!(kept("slack", &settings), settings);
}

#[test]
fn the_browser_part_names_only_its_path() {
    let settings = parse(json!({"browser": {"path": "/opt/chrome"}})).expect("parsed");
    assert_eq!(
        settings.browser,
        Some(BrowserSettings {
            path: Some(PathBuf::from("/opt/chrome")),
        })
    );
    assert!(parse(json!({"browser": {"headless": true}})).is_err());
}

#[test]
fn the_sub_session_section_registers_providers() {
    let settings = parse(json!({
        "sub_sessions": {
            "providers": [
                {
                    "id": "0192f0c8-0000-7000-8000-000000000001",
                    "label": "Claude",
                    "kind": "claude-code",
                    "command": "/opt/claude",
                    "model": "claude-opus-5-5",
                    "account": "claude-1"
                },
                {
                    "id": "0192f0c8-0000-7000-8000-000000000002",
                    "label": "Pi",
                    "kind": "pi"
                },
                {
                    "id": "0192f0c8-0000-7000-8000-000000000003",
                    "label": "OpenCode",
                    "kind": "opencode",
                    "model": "opencode-go/deepseek-v4.1-flash"
                }
            ]
        }
    }))
    .expect("parsed");
    let chosen = settings.sub_sessions.expect("a section");
    let providers = chosen.effective();
    assert_eq!(providers.len(), 3);
    assert_eq!(providers[0].id, "0192f0c8-0000-7000-8000-000000000001");
    assert_eq!(providers[0].label, "Claude");
    assert_eq!(providers[0].kind, RunnerKind::ClaudeCode);
    assert_eq!(
        providers[0].command,
        Some(std::path::PathBuf::from("/opt/claude"))
    );
    assert_eq!(providers[0].model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(providers[0].account.as_deref(), Some("claude-1"));
    assert_eq!(providers[1].kind, RunnerKind::Pi);
    assert_eq!(providers[2].kind, RunnerKind::OpenCode);
    assert!(parse(json!({"sub_sessions": {"providers": {"kind": "llm"}}})).is_err());
    assert!(
        parse(json!({
            "sub_sessions": {
                "providers": [
                    {
                        "id": "0192f0c8-0000-7000-8000-000000000004",
                        "label": "x",
                        "kind": "cursor"
                    }
                ]
            }
        }))
        .is_err()
    );
}

#[test]
fn no_registered_provider_means_none() {
    let settings = parse(json!({})).expect("parsed");
    let sessions = settings.sub_sessions.clone().unwrap_or_default();
    assert!(sessions.effective().is_empty());
}

#[test]
fn the_old_table_name_is_not_read() {
    assert!(parse(json!({"sub_tasks": {"default": "x"}})).is_err());
}

#[test]
fn an_old_builtin_loop_provider_is_dropped_when_the_settings_are_read() {
    let parts = json!({
        "sub_sessions": {
            "default": "내장 루프",
            "providers": [
                {"label": "내장 루프", "kind": "llm"},
                {"id": "0192f0c8-0000-7000-8000-000000000001", "label": "Claude", "kind": "claude-code"}
            ]
        }
    });
    let parts = without_old_sub_sessions(parts.as_object().cloned().expect("an object"));
    let settings: Settings = serde_json::from_value(Value::Object(parts)).expect("parsed");
    let sessions = settings.sub_sessions.expect("a section");
    assert_eq!(sessions.effective().len(), 1);
    assert_eq!(sessions.effective()[0].label, "Claude");
}

#[test]
fn embeddings_are_off_unless_named_and_take_the_key_kept_under_dotoris_name() {
    let none = Settings::default();
    assert_eq!(none.embedding(|_| None), Ok(None));

    let settings = parse(json!({
        "memory": {
            "embeddings": {
                "base_url": "https://api.openai.com/v1",
                "model": "text-embedding-3-small",
                "dimensions": 512
            }
        }
    }))
    .expect("parsed");
    let config = settings
        .embedding(|name| (name == EMBEDDING_KEY).then(|| Secret::from("sk-test")))
        .expect("built")
        .expect("on");
    assert_eq!(config.model, "text-embedding-3-small");
    assert_eq!(config.api_key, Some(Secret::from("sk-test")));
    assert_eq!(config.dimensions, Some(512));

    let local = parse(json!({
        "memory": {
            "embeddings": {
                "base_url": "http://localhost:11434/v1",
                "model": "bge-m3"
            }
        }
    }))
    .expect("parsed");
    assert_eq!(
        local
            .embedding(|_| None)
            .expect("built")
            .expect("on")
            .api_key,
        None
    );
    assert!(
        parse(json!({"memory": {"embeddings": {"model": "x", "base_url": "y", "api_key": "sk"}}}))
            .is_err()
    );
}

#[test]
fn a_leftover_dictation_part_in_settings_is_ignored() {
    let path = store("leftover-dictation");
    Settings::default().save(&path).expect("saved");
    let connection = Connection::open(&path).expect("opened");
    connection
        .execute(
            "INSERT INTO parts (name, value) VALUES ('dictation', ?1)",
            [r#"{"api":{"base_url":"https://api.example.com/v1","model":"whisper-1"}}"#],
        )
        .expect("inserted");
    drop(connection);
    assert_eq!(Settings::load(&path).expect("loaded"), Settings::default());
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn relayed_servers_come_by_address_or_command_and_take_the_tokens_kept_for_them() {
    let settings = parse(json!({
        "mcp": [
            {
                "name": "notes",
                "url": "https://notes.example/mcp",
                "token_name": "connector:notes#ab"
            },
            {
                "name": "files",
                "command": "files-mcp",
                "args": [
                    "--root",
                    "/x"
                ]
            },
            {
                "name": "both",
                "url": "https://a",
                "command": "b"
            }
        ]
    }))
    .expect("parsed");
    let (chosen, wrong) = settings.relays(|_| None, false, &[], &no_logins());
    assert_eq!(chosen.len(), 2);
    assert_eq!(chosen[1].name, "files");
    assert_eq!(
        chosen[0].reach,
        Reach::Http {
            url: String::from("https://notes.example/mcp"),
            auth: Auth::None,
        }
    );
    assert_eq!(wrong.len(), 1);
    let (chosen, _) = settings.relays(
        |name| (name == "connector:notes#ab").then(|| Secret::from("t")),
        false,
        &[],
        &no_logins(),
    );
    assert_eq!(
        chosen[0].reach,
        Reach::Http {
            url: String::from("https://notes.example/mcp"),
            auth: Auth::Token(Secret::from("t")),
        }
    );
    let (chosen, _) = settings.relays(
        |_| Some(Secret::from("another's")),
        false,
        &[],
        &no_logins(),
    );
    assert!(
        matches!(&chosen[1].reach, Reach::Command { token: None, .. }),
        "a server given no token is sent none, whatever the vault holds"
    );
    assert_eq!(kept("relays", &settings), settings);
}

#[test]
fn a_server_signed_in_to_reaches_out_with_its_login_over_a_token() {
    let settings = parse(json!({
        "mcp": [{
            "name": "notes",
            "url": "https://notes.example/mcp",
            "token_name": "connector:notes#ab",
            "login": "connector:notes#cd"
        }]
    }))
    .expect("parsed");
    let (chosen, _) = settings.relays(|_| Some(Secret::from("t")), false, &[], &no_logins());
    assert_eq!(
        chosen[0].reach,
        Reach::Http {
            url: String::from("https://notes.example/mcp"),
            auth: Auth::Login(Login {
                name: String::from("connector:notes#cd"),
                logins: no_logins(),
            }),
        }
    );
}

#[test]
fn a_relayed_token_in_the_settings_is_refused() {
    assert!(parse(json!({"mcp": [{"name": "n", "url": "https://a", "token": "t"}]})).is_err());
}

#[test]
fn the_peers_part_says_only_whether_other_pcs_may_reach_this_one() {
    let settings = parse(json!({"peers": {"off": true}})).expect("parsed");
    assert!(settings.reachable().is_none());
    assert!(
        parse(json!({"peers": {}}))
            .expect("parsed")
            .reachable()
            .is_some()
    );
    assert!(parse(json!({"peers": {"listen": "0.0.0.0:47820"}})).is_err());
    assert!(parse(json!({"peers": {"address": "desk.ts.net:47820"}})).is_err());
}

#[test]
fn the_slack_form_turns_into_a_section_or_none() {
    let off = SlackForm::default();
    assert_eq!(off.settings(), Ok(None));

    let on = SlackForm {
        on: true,
        owner: Some(String::from("U012AB3CD")),
    };
    let section = on.settings().expect("valid").expect("on");
    assert_eq!(section.owner.as_deref(), Some("U012AB3CD"));
    assert_eq!(SlackForm::of(Some(&section)), on);
    assert_eq!(SlackForm::of(None), off);
}

#[test]
fn the_slack_form_refuses_a_missing_owner() {
    let mut form = SlackForm {
        on: true,
        ..SlackForm::default()
    };
    assert!(form.settings().is_err());
    form.owner = Some(String::from("someone"));
    assert!(form.settings().is_err());
    form.owner = Some(String::from("u012ab3cd"));
    assert_eq!(
        form.settings()
            .expect("valid")
            .expect("on")
            .owner
            .as_deref(),
        Some("U012AB3CD")
    );
}

#[test]
fn every_tool_of_a_server_that_asks_waits_for_the_owner_and_only_the_daemon_relays_it() {
    let settings = parse(json!({
        "mcp": [
            {
                "name": "mail",
                "command": "mail-mcp",
                "ask": "changes"
            },
            {
                "name": "notes",
                "command": "notes-mcp"
            },
            {
                "name": "mail",
                "command": "other-mail"
            }
        ]
    }))
    .expect("parsed");

    let asked = settings.asked();

    let names = |guarded| -> Vec<String> {
        settings
            .relays(|_| None, guarded, &[], &no_logins())
            .0
            .into_iter()
            .map(|config| config.name)
            .collect()
    };
    assert_eq!(names(false), ["notes"]);
    assert_eq!(names(true), ["mail"]);
    assert!(asked.needs("mail__send", false));
    assert!(asked.needs("mail__read", false));
    assert!(!asked.needs("notes__write", false));
    assert!(!asked.needs("send", false));
    assert_eq!(settings.guarded_secrets(), ["MAIL_TOKEN"]);
    let (_, wrong) = settings.relays(|_| None, false, &[], &no_logins());
    assert!(wrong[0].contains("already has this name"), "{wrong:?}");
    assert!(
        parse(json!({"mcp": [{"name": "m", "url": "https://a", "confirm": ["send"]}]})).is_err()
    );
    assert!(parse(json!({"mcp": [{"name": "m", "url": "https://a", "tools": ["read"]}]})).is_err());
}

#[test]
fn a_connector_of_parts_is_one_server_per_part_under_one_login_and_one_ask() {
    let settings = parse(json!({"mcp": [{
        "name": "google",
        "parts": [
            {"name": "gmail", "url": "https://gmailmcp.example/mcp/v1"},
            {"name": "calendar", "url": "https://calendarmcp.example/mcp/v1"}
        ],
        "login": "connector:google#1",
        "client_id": "mine.apps",
        "client_secret_name": "connector:google#2",
        "scope": "mail calendar",
        "ask": "changes"
    }]}))
    .expect("parsed");

    let (chosen, wrong) = settings.relays(|_| None, true, &[], &no_logins());

    assert!(wrong.is_empty(), "{wrong:?}");
    let names: Vec<&str> = chosen.iter().map(|config| config.name.as_str()).collect();
    assert_eq!(names, ["google_gmail", "google_calendar"]);
    let login = Auth::Login(Login {
        name: String::from("connector:google#1"),
        logins: no_logins(),
    });
    assert_eq!(
        chosen[1].reach,
        Reach::Http {
            url: String::from("https://calendarmcp.example/mcp/v1"),
            auth: login,
        }
    );
    assert!(
        settings
            .relays(|_| None, false, &[], &no_logins())
            .0
            .is_empty()
    );
    let asked = settings.asked();
    assert!(asked.needs("google_gmail__send_message", false));
    assert!(asked.needs("google_calendar__create_event", false));
    assert!(!asked.needs("google__x", false));
    assert_eq!(kept("parts", &settings), settings);
    let secrets = settings.secret_names();
    assert!(secrets.contains(&String::from("connector:google#2")));
    assert!(secrets.contains(&String::from("connector:google#1")));
}

#[test]
fn a_part_whose_expanded_name_another_connector_has_is_left_out_and_named() {
    let settings = parse(json!({"mcp": [
        {"name": "google", "parts": [{"name": "gmail", "url": "https://a.example/mcp"}]},
        {"name": "google_gmail", "url": "https://b.example/mcp"},
        {"name": "both", "url": "https://c.example/mcp", "parts": [{"name": "x", "url": "https://d.example/mcp"}]}
    ]}))
    .expect("parsed");

    let (chosen, wrong) = settings.relays(|_| None, false, &[], &no_logins());

    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].name, "google_gmail");
    assert_eq!(
        chosen[0].reach,
        Reach::Http {
            url: String::from("https://a.example/mcp"),
            auth: Auth::None
        }
    );
    assert!(
        wrong
            .iter()
            .any(|why| why.starts_with("google_gmail") && why.contains("already has this name")),
        "{wrong:?}"
    );
    assert!(
        wrong.iter().any(|why| why.starts_with("both: give either")),
        "{wrong:?}"
    );
}

#[test]
fn telegram_needs_its_token_and_owner_and_stays_apart_from_slack() {
    let settings =
        parse(json!({"slack": {"owner": "U1"}, "telegram": {"owner": 42}})).expect("parsed");

    let (built, off) = settings.channels(|name| (name != TELEGRAM_KEY).then(|| Secret::from("t")));
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].id().as_str(), "slack");
    assert!(
        off[0].contains("Telegram is off") && off[0].contains("bot token"),
        "{off:?}"
    );

    let (built, off) = settings.channels(|_| Some(Secret::from("123:t")));
    assert!(off.is_empty(), "{off:?}");
    let names: Vec<&str> = built.iter().map(|channel| channel.id().as_str()).collect();
    assert_eq!(names, ["slack", "telegram"]);

    let (_, off) = parse(json!({"telegram": {}}))
        .expect("parsed")
        .channels(|_| Some(Secret::from("t")));
    assert!(off[0].contains("user id"), "{off:?}");
    assert!(parse(json!({"telegram": {"token": "123:t"}})).is_err());
}

#[test]
fn the_telegram_form_needs_a_numeric_owner() {
    let mut form = TelegramForm {
        on: true,
        ..TelegramForm::default()
    };
    assert!(form.settings().is_err());
    form.owner = Some(String::from("@me"));
    assert!(form.settings().is_err());
    form.owner = Some(String::from("123456789"));

    let section = form.settings().expect("valid").expect("on");

    assert_eq!(section.owner, Some(123_456_789));
    assert_eq!(TelegramForm::of(Some(&section)), form);
    assert_eq!(TelegramForm::default().settings(), Ok(None));
}

#[test]
fn discord_needs_its_token_and_owner_and_stays_apart_from_the_others() {
    let settings =
        parse(json!({"telegram": {"owner": 42}, "discord": {"owner": "123456789012345678"}}))
            .expect("parsed");

    let (built, off) = settings.channels(|name| (name != DISCORD_KEY).then(|| Secret::from("t")));
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].id().as_str(), "telegram");
    assert!(
        off[0].contains("Discord is off") && off[0].contains("bot token"),
        "{off:?}"
    );

    let (built, off) = settings.channels(|_| Some(Secret::from("t")));
    assert!(off.is_empty(), "{off:?}");
    let names: Vec<&str> = built.iter().map(|channel| channel.id().as_str()).collect();
    assert_eq!(names, ["telegram", "discord"]);

    let (_, off) = parse(json!({"discord": {"owner": "me"}}))
        .expect("parsed")
        .channels(|_| Some(Secret::from("t")));
    assert!(off[0].contains("user id"), "{off:?}");
    assert!(parse(json!({"discord": {"token": "t"}})).is_err());
}

#[test]
fn the_discord_form_needs_a_snowflake_owner() {
    let mut form = DiscordForm {
        on: true,
        ..DiscordForm::default()
    };
    assert!(form.settings().is_err());
    form.owner = Some(String::from("yuno#1234"));
    assert!(form.settings().is_err());
    form.owner = Some(String::from("42"));
    assert!(form.settings().is_err());
    form.owner = Some(String::from("123456789012345678"));

    let section = form.settings().expect("valid").expect("on");

    assert_eq!(section.owner.as_deref(), Some("123456789012345678"));
    assert_eq!(DiscordForm::of(Some(&section)), form);
    assert_eq!(DiscordForm::default().settings(), Ok(None));
}

#[test]
fn the_assistant_is_told_the_name_the_owner_gave_it() {
    let settings = Settings {
        assistant: Some(AssistantSettings {
            name: Some(String::from("별")),
            character: None,
        }),
        ..Settings::default()
    };

    let told = settings.named(DEFAULT_SYSTEM);

    assert!(
        told.starts_with("You are 별, the owner's personal assistant"),
        "{told}"
    );
    assert!(
        told.contains("say dotori, they mean the app you run in"),
        "{told}"
    );
    assert!(
        told.contains(&format!(
            "When nothing shows it, write in {}.",
            crate::language::current().english_name()
        )),
        "{told}"
    );
}

#[test]
fn every_name_a_secret_is_read_under_is_a_secret_name() {
    for model in [
        json!({"model": {"provider": "anthropic"}}),
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://a",
                "model": "m"
            }
        }),
    ] {
        let mut parts = json!({
            "slack": {"owner": "U1"},
            "telegram": {"owner": 42},
            "discord": {"owner": "123456789012345678"},
            "memory": {"embeddings": {"base_url": "http://e", "model": "e"}},
            "mcp": [
                {
                    "name": "mail",
                    "url": "https://mail.example/mcp",
                    "ask": "changes",
                    "token_name": "connector:mail#1"
                },
                {"name": "notes", "command": "notes-mcp", "token_name": "connector:notes#1"}
            ]
        });
        parts["model"] = model["model"].clone();
        let settings = parse(parts).expect("parsed");
        let asked = std::cell::RefCell::new(Vec::new());
        let key = |name: &str| {
            asked.borrow_mut().push(name.to_owned());
            Some(Secret::from("value"))
        };

        settings.model(&home(), key).expect("model");
        settings.embedding(key).expect("embedding");
        let (_, off) = settings.channels(key);
        assert!(off.is_empty(), "{off:?}");
        settings.relays(key, true, &[], &no_logins());
        settings.relays(key, false, &[], &no_logins());

        let names = settings.secret_names();
        let used = settings.used_secrets();
        let asked = asked.into_inner();
        assert!(asked.len() >= 8, "{asked:?}");
        for name in asked {
            assert!(names.contains(&name), "{name} is read but not hidden");
            assert!(used.contains(&name), "{name} is read but not in use");
        }
    }
}

#[test]
fn the_names_in_use_follow_what_is_set_up() {
    let everything = parse(json!({
        "model": {
            "provider": "anthropic"
        },
        "slack": {
            "owner": "U1"
        },
        "telegram": {
            "owner": 42
        },
        "discord": {
            "owner": "123456789012345678"
        },
        "memory": {
            "embeddings": {
                "base_url": "http://e",
                "model": "e"
            }
        },
        "mcp": [
            {
                "name": "notes",
                "command": "notes-mcp",
                "token_name": "connector:notes#1"
            },
            {
                "name": "files",
                "command": "files-mcp"
            }
        ]
    }))
    .expect("parsed");
    assert_eq!(
        everything.used_secrets(),
        [
            "ANTHROPIC_API_KEY",
            "DISCORD_BOT_TOKEN",
            "DOTORI_EMBEDDING_API_KEY",
            "SLACK_APP_TOKEN",
            "SLACK_BOT_TOKEN",
            "TELEGRAM_BOT_TOKEN",
            "connector:notes#1",
        ]
    );

    let server = parse(json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://a",
            "model": "m"
        }
    }))
    .expect("parsed");
    assert_eq!(server.used_secrets(), [MODEL_KEY]);
}

#[test]
fn a_command_server_gets_its_token_under_its_name_and_the_hidden_names() {
    let settings = parse(json!({"mcp": [{
        "name": "my-notes",
        "command": "notes-mcp",
        "token_name": "connector:my-notes#1"
    }]}))
    .expect("parsed");
    let hidden = vec![
        String::from("MY_NOTES_TOKEN"),
        String::from("ANTHROPIC_API_KEY"),
    ];

    let (chosen, _) = settings.relays(
        |name| (name == "connector:my-notes#1").then(|| Secret::from("t")),
        false,
        &hidden,
        &no_logins(),
    );

    assert_eq!(
        chosen[0].reach,
        Reach::Command {
            program: String::from("notes-mcp"),
            args: Vec::new(),
            token: Some(GivenToken {
                variable: String::from("MY_NOTES_TOKEN"),
                value: Secret::from("t"),
            }),
            hidden_env: hidden,
        }
    );
    let names = settings.secret_names();
    assert!(names.contains(&String::from("MY_NOTES_TOKEN")));
    assert!(names.contains(&String::from("connector:my-notes#1")));
}

#[test]
fn a_context_window_in_the_settings_reaches_the_model() {
    let anthropic = parse(json!({"model": {"provider": "anthropic", "context_window": 400000}}))
        .expect("parsed");
    let local = parse(json!({
        "model": {
            "provider": "openai-compatible",
            "base_url": "http://localhost:11434/v1",
            "model": "qwen3",
            "max_tokens": 8000,
            "context_window": 400000
        }
    }))
    .expect("parsed");

    let key = |_: &str| Some(Secret::from("k"));
    assert_eq!(
        anthropic.model(&home(), key).expect("built").room(),
        Room::for_window(400_000, 16_000)
    );
    assert_eq!(
        local.model(&home(), key).expect("built").room(),
        Room::for_window(400_000, 8_000)
    );
    assert_eq!(
        Settings::default()
            .model(&home(), key)
            .expect("built")
            .room(),
        Room::DEFAULT
    );
}

#[tokio::test]
async fn a_separate_summary_model_does_not_inherit_the_chat_context_window() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("has address");
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        use tokio::io::AsyncWriteExt;

        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut read = Vec::new();
        let mut buffer = [0u8; 4096];
        let length = loop {
            let n = stream.read(&mut buffer).await.expect("readable");
            assert!(n > 0, "closed before headers ended");
            read.extend_from_slice(&buffer[..n]);
            if let Some(end) = read.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&read[..end]).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                read.drain(..end + 4);
                break length;
            }
        };
        while read.len() < length {
            let n = stream.read(&mut buffer).await.expect("readable");
            assert!(n > 0, "closed before body ended");
            read.extend_from_slice(&buffer[..n]);
        }
        let _ = tx.send(String::from_utf8_lossy(&read).into_owned());
        let reply = r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"summary"}],"stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":2}}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
            reply.len()
        );
        stream
            .write_all(response.as_bytes())
            .await
            .expect("writable");
        let _ = stream.shutdown().await;
    });

    let settings = parse(json!({
        "model": {
            "provider": "anthropic",
            "base_url": format!("http://{address}"),
            "context_window": 400000
        }
    }))
    .expect("parsed");
    let model = settings
        .model(&home(), |_: &str| Some(Secret::from("k")))
        .expect("built");

    assert_eq!(model.room(), Room::for_window(400_000, DEFAULT_MAX_TOKENS));

    let conversation: Vec<dotori_core::conversation::Entry> = (0..6)
        .map(|n| dotori_core::conversation::Entry::Heard {
            thread: dotori_core::conversation::ThreadRef::new(0),
            message: dotori_core::message::Message {
                id: dotori_core::id::ExternalMessageId::new(format!("m{n:02}")),
                address: dotori_core::message::Address {
                    channel: dotori_core::id::ChannelId::parse("app").expect("valid"),
                    place: dotori_core::message::Place::new("main"),
                },
                sender: dotori_core::message::Sender {
                    id: dotori_core::id::ExternalUserId::new("me"),
                    name: String::from("Me"),
                    role: dotori_core::message::Role::Owner,
                },
                content: dotori_core::message::Content::parse(format!(
                    "m{n:02}{}",
                    "가".repeat(20_000)
                ))
                .expect("non-empty"),
                audience: None,
                at: None,
                host: None,
                pc: None,
            },
        })
        .collect();

    let summary = model
        .summarize(dotori_core::llm::SummaryRequest {
            previous: None,
            conversation,
            time_zone: Some(String::from("UTC")),
            branch: None,
        })
        .await
        .expect("summary");

    assert_eq!(summary, "summary");
    let captured: Value = serde_json::from_str(&rx.await.expect("captured")).expect("json");
    assert_eq!(captured["model"], "claude-haiku-5-5");
    let prompt = captured["messages"][0]["content"]
        .as_str()
        .expect("user message");
    assert!(!prompt.contains("m00"));
    assert!(prompt.contains("m05"));
    let inner = prompt
        .strip_prefix("<conversation>\n")
        .and_then(|text| text.strip_suffix("\n</conversation>"))
        .expect("conversation tags");
    assert!(inner.chars().count() <= Room::for_window(100_000, DEFAULT_MAX_TOKENS).kept());
}

async fn capture_summary(
    model_json: impl FnOnce(std::net::SocketAddr) -> Value,
    messages: usize,
) -> (Value, Room) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("has address");
    let (tx, rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        use tokio::io::AsyncWriteExt;

        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut read = Vec::new();
        let mut buffer = [0u8; 4096];
        let length = loop {
            let n = stream.read(&mut buffer).await.expect("readable");
            assert!(n > 0, "closed before headers ended");
            read.extend_from_slice(&buffer[..n]);
            if let Some(end) = read.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&read[..end]).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                read.drain(..end + 4);
                break length;
            }
        };
        while read.len() < length {
            let n = stream.read(&mut buffer).await.expect("readable");
            assert!(n > 0, "closed before body ended");
            read.extend_from_slice(&buffer[..n]);
        }
        let _ = tx.send(String::from_utf8_lossy(&read).into_owned());
        let reply = r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-haiku-5-5","content":[{"type":"text","text":"summary"}],"stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":2}}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
            reply.len()
        );
        stream
            .write_all(response.as_bytes())
            .await
            .expect("writable");
        let _ = stream.shutdown().await;
    });

    let settings = parse(json!({ "model": model_json(address) })).expect("parsed");
    let model = settings
        .model(&home(), |_: &str| Some(Secret::from("k")))
        .expect("built");
    let room = model.room();
    let conversation: Vec<dotori_core::conversation::Entry> = (0..messages)
        .map(|n| dotori_core::conversation::Entry::Heard {
            thread: dotori_core::conversation::ThreadRef::new(0),
            message: dotori_core::message::Message {
                id: dotori_core::id::ExternalMessageId::new(format!("m{n:02}")),
                address: dotori_core::message::Address {
                    channel: dotori_core::id::ChannelId::parse("app").expect("valid"),
                    place: dotori_core::message::Place::new("main"),
                },
                sender: dotori_core::message::Sender {
                    id: dotori_core::id::ExternalUserId::new("me"),
                    name: String::from("Me"),
                    role: dotori_core::message::Role::Owner,
                },
                content: dotori_core::message::Content::parse(format!(
                    "m{n:02}{}",
                    "가".repeat(20_000)
                ))
                .expect("non-empty"),
                audience: None,
                at: None,
                host: None,
                pc: None,
            },
        })
        .collect();
    let summary = model
        .summarize(dotori_core::llm::SummaryRequest {
            previous: None,
            conversation,
            time_zone: Some(String::from("UTC")),
            branch: None,
        })
        .await
        .expect("summary");
    assert_eq!(summary, "summary");
    let captured: Value = serde_json::from_str(&rx.await.expect("captured")).expect("json");
    (captured, room)
}

#[test]
fn summary_context_window_round_trips_in_json_and_omits_none() {
    let bare = serde_json::to_value(Settings::default()).expect("json");
    assert!(bare["model"].get("summary_context_window").is_none());

    for value in [
        json!({"model": {"provider": "anthropic", "summary_context_window": 180000}}),
        json!({"model": {"provider": "openai", "model": "gpt-5", "summary_context_window": 120000}}),
        json!({
            "model": {
                "provider": "openai-compatible",
                "base_url": "http://localhost:11434/v1",
                "model": "qwen3",
                "summary_context_window": 64000
            }
        }),
    ] {
        let parsed = parse(value).expect("parsed");
        let serialized = serde_json::to_value(&parsed).expect("json");
        assert_eq!(
            serialized["model"]["summary_context_window"].as_u64(),
            parsed.model.summary_context_window().map(u64::from)
        );
        assert_eq!(kept("summary-window", &parsed), parsed);
    }
}

#[tokio::test]
async fn openai_and_compatible_effort_reaches_the_wire() {
    async fn capture_chat(
        model_json: impl FnOnce(std::net::SocketAddr) -> Value,
        reply: &'static str,
    ) -> Value {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bound");
        let address = listener.local_addr().expect("addr");
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            use tokio::io::AsyncWriteExt;

            let (mut stream, _) = listener.accept().await.expect("accepted");
            let mut buffer = [0u8; 4096];
            let mut read = Vec::new();
            let header_end = loop {
                let n = stream.read(&mut buffer).await.expect("readable");
                assert!(n > 0, "closed before headers ended");
                read.extend_from_slice(&buffer[..n]);
                if let Some(pos) = read.windows(4).position(|window| window == b"\r\n\r\n") {
                    break pos + 4;
                }
            };
            let length = String::from_utf8_lossy(&read[..header_end])
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .expect("content-length");
            while read.len() < header_end + length {
                let n = stream.read(&mut buffer).await.expect("readable");
                assert!(n > 0, "closed before body ended");
                read.extend_from_slice(&buffer[..n]);
            }
            let _ = tx.send(String::from_utf8_lossy(&read[header_end..]).into_owned());
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            stream
                .write_all(response.as_bytes())
                .await
                .expect("writable");
            let _ = stream.shutdown().await;
        });

        let settings = parse(json!({ "model": model_json(address) })).expect("parsed");
        let model = settings
            .model(&home(), |_: &str| Some(Secret::from("k")))
            .expect("built");
        let entry = dotori_core::conversation::Entry::Heard {
            thread: dotori_core::conversation::ThreadRef::new(0),
            message: dotori_core::message::Message {
                id: dotori_core::id::ExternalMessageId::new("m1"),
                address: dotori_core::message::Address {
                    channel: dotori_core::id::ChannelId::parse("app").expect("valid"),
                    place: dotori_core::message::Place::new("main"),
                },
                sender: dotori_core::message::Sender {
                    id: dotori_core::id::ExternalUserId::new("me"),
                    name: String::from("Me"),
                    role: dotori_core::message::Role::Owner,
                },
                content: dotori_core::message::Content::parse("hi").expect("non-empty"),
                audience: None,
                at: None,
                host: None,
                pc: None,
            },
        };
        let _ = model
            .complete(dotori_core::llm::ModelRequest {
                conversation: vec![entry],
                tools: Vec::new(),
                context: None,
                attached: Vec::new(),
                time_zone: Some(String::from("UTC")),
                topic: None,
            })
            .await
            .expect("reply");
        serde_json::from_str(&rx.await.expect("captured")).expect("json")
    }

    let openai = capture_chat(
        |address| {
            json!({
                "provider": "openai",
                "base_url": format!("http://{address}/v1"),
                "model": "gpt-6",
                "effort": "low"
            })
        },
        r#"{"id":"resp_1","object":"response","status":"completed","output":[{"type":"function_call","id":"fc_1","call_id":"call_1","name":"say","arguments":"{\"thread\":0,\"text\":\"ok\",\"done\":true}","status":"completed"}]}"#,
    )
    .await;
    assert_eq!(openai["reasoning"], json!({ "effort": "low" }));

    let compatible = capture_chat(
        |address| {
            json!({
                "provider": "openai-compatible",
                "base_url": format!("http://{address}/v1"),
                "model": "deepseek-v4.1-flash-santa",
                "effort": "none"
            })
        },
        r#"{"choices":[{"message":{"role":"assistant","content":null,"tool_calls":[{"id":"call_1","type":"function","function":{"name":"say","arguments":"{\"thread\":0,\"text\":\"ok\",\"done\":true}"}}]},"finish_reason":"tool_calls"}]}"#,
    )
    .await;
    assert_eq!(compatible["reasoning_effort"], "none");
}

#[tokio::test]
async fn a_summary_context_window_overrides_haiku_default_and_same_model_window() {
    let (overridden, _) = capture_summary(
        |address| {
            json!({
                "provider": "anthropic",
                "base_url": format!("http://{address}"),
                "summary_context_window": 200000
            })
        },
        6,
    )
    .await;
    assert_eq!(overridden["model"], DEFAULT_SUMMARY_MODEL);
    let prompt = overridden["messages"][0]["content"]
        .as_str()
        .expect("user message");
    assert!(prompt.contains("m00"));
    assert!(prompt.contains("m05"));

    let (same_model, room) = capture_summary(
        |address| {
            json!({
                "provider": "anthropic",
                "base_url": format!("http://{address}"),
                "model": DEFAULT_MODEL,
                "summary_model": DEFAULT_MODEL,
                "context_window": 400000,
                "summary_context_window": 80000
            })
        },
        6,
    )
    .await;
    assert_eq!(room, Room::for_window(400_000, DEFAULT_MAX_TOKENS));
    assert_eq!(same_model["model"], DEFAULT_MODEL);
    let prompt = same_model["messages"][0]["content"]
        .as_str()
        .expect("user message");
    assert!(!prompt.contains("m00"));
    assert!(prompt.contains("m05"));
    let inner = prompt
        .strip_prefix("<conversation>\n")
        .and_then(|text| text.strip_suffix("\n</conversation>"))
        .expect("conversation tags");
    assert!(inner.chars().count() <= Room::for_window(80_000, DEFAULT_MAX_TOKENS).kept());
}

#[test]
fn form_default_context_windows_match_provider_and_summary_model() {
    let anthropic_default = Form::default();
    assert_eq!(anthropic_default.default_context_window(), 256_000);
    assert_eq!(anthropic_default.default_summary_context_window(), 100_000);

    let haiku_chat = Form {
        model: Some(String::from(DEFAULT_SUMMARY_MODEL)),
        ..Form::default()
    };
    assert_eq!(haiku_chat.default_context_window(), 100_000);
    assert_eq!(haiku_chat.default_summary_context_window(), 100_000);

    let haiku_chat_custom = Form {
        context_window: Some(180_000),
        ..haiku_chat
    };
    assert_eq!(haiku_chat_custom.default_summary_context_window(), 180_000);

    let same_anthropic = Form {
        summary_model: Some(String::from(DEFAULT_MODEL)),
        context_window: Some(400_000),
        ..Form::default()
    };
    assert_eq!(same_anthropic.default_summary_context_window(), 400_000);

    let opus_summary = Form {
        summary_model: Some(String::from("claude-opus-5-5")),
        context_window: Some(400_000),
        ..Form::default()
    };
    assert_eq!(opus_summary.default_summary_context_window(), 256_000);

    let openai_same = Form {
        provider: Provider::Openai,
        model: Some(String::from("gpt-5")),
        context_window: Some(128_000),
        ..Form::default()
    };
    assert_eq!(openai_same.default_context_window(), 256_000);
    assert_eq!(openai_same.default_summary_context_window(), 128_000);

    let openai_split = Form {
        summary_model: Some(String::from("gpt-5-mini")),
        ..openai_same
    };
    assert_eq!(openai_split.default_summary_context_window(), 256_000);
}

#[test]
fn a_saved_part_is_kept_with_the_time_it_changed_and_a_save_that_changes_nothing_keeps_it() {
    let path = store("part-times");
    let before = now_ms();
    let mut settings = Settings {
        pc: Some(PcSettings {
            name: Some(String::from("서재")),
        }),
        ..Settings::default()
    };

    settings.save_parts(&path, &["pc"]).expect("saved");
    let (loaded, times) = Settings::load_timed(&path).expect("loaded");
    let first = times["pc"];
    assert_eq!(loaded.pc, settings.pc);
    assert!(first >= before);
    assert_eq!(times.len(), 1, "only the part saved has a time");

    settings.save_parts(&path, &["pc"]).expect("saved");
    assert_eq!(Settings::load_timed(&path).expect("loaded").1["pc"], first);

    settings.pc = Some(PcSettings {
        name: Some(String::from("거실")),
    });
    settings.save_parts(&path, &["pc"]).expect("saved");
    assert!(Settings::load_timed(&path).expect("loaded").1["pc"] > first);

    settings.pc = None;
    settings.save_parts(&path, &["pc"]).expect("saved");
    let (loaded, times) = Settings::load_timed(&path).expect("loaded");
    assert_eq!(loaded.pc, None);
    assert!(times["pc"] > first, "taking a part away is a change too");
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn a_part_taken_is_kept_with_exactly_the_time_it_came_with_and_counts_as_one_change() {
    let path = store("taken-times");
    Settings::default()
        .save_parts(&path, &["model"])
        .expect("saved");
    let before = changes(&path);
    let take_memory = |time: i64| {
        Settings::take_parts(&path, |settings, _| {
            settings.memory = Some(MemorySettings::default());
            vec![("memory", time)]
        })
        .expect("taken")
    };

    assert!(take_memory(42));

    let (loaded, times) = Settings::load_timed(&path).expect("loaded");
    assert_eq!(loaded.memory, Some(MemorySettings::default()));
    assert_eq!(times["memory"], 42);
    assert_eq!(changes(&path), before.map(|count| count + 1));
    assert!(
        !take_memory(50),
        "a value that is already here is not a change"
    );
    assert_eq!(Settings::load_timed(&path).expect("loaded").1["memory"], 42);
    assert_eq!(changes(&path), before.map(|count| count + 1));
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn a_change_saved_here_while_parts_are_taken_lands_after_them_and_is_kept() {
    let path = store("taken-meanwhile");
    Settings::default()
        .save_parts(&path, &["model"])
        .expect("saved");
    let mine = ModelSettings::OpenaiCompatible {
        base_url: String::from("http://mine"),
        model: String::from("mine"),
        max_tokens: None,
        context_window: None,
        summary_context_window: None,
        effort: None,
        summary_model: None,
    };
    let saving = std::thread::spawn({
        let path = path.clone();
        let mine = mine.clone();
        move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            Settings {
                model: mine,
                ..Settings::default()
            }
            .save_parts(&path, &["model"])
        }
    });

    Settings::take_parts(&path, |settings, _| {
        std::thread::sleep(std::time::Duration::from_millis(400));
        settings.model = ModelSettings::OpenaiCompatible {
            base_url: String::from("http://theirs"),
            model: String::from("theirs"),
            max_tokens: None,
            context_window: None,
            summary_context_window: None,
            effort: None,
            summary_model: None,
        };
        vec![("model", 150)]
    })
    .expect("taken");
    saving.join().expect("joined").expect("saved");

    let (loaded, times) = Settings::load_timed(&path).expect("loaded");
    assert_eq!(
        loaded.model, mine,
        "the change made here is not overwritten"
    );
    assert!(times["model"] > 150, "and it is newer than what was taken");
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn a_part_first_given_its_default_is_not_a_choice_but_going_back_to_it_is() {
    let path = store("default-times");
    let mut settings = Settings::default();

    settings.save_parts(&path, &["model"]).expect("saved");
    assert_eq!(
        Settings::load_timed(&path).expect("loaded").1["model"],
        UNCHOSEN_MS
    );

    settings.model = ModelSettings::OpenaiCompatible {
        base_url: String::from("http://a"),
        model: String::from("m"),
        max_tokens: None,
        context_window: None,
        summary_context_window: None,
        effort: None,
        summary_model: None,
    };
    settings.save_parts(&path, &["model"]).expect("saved");
    let chosen = Settings::load_timed(&path).expect("loaded").1["model"];
    assert!(chosen > UNCHOSEN_MS);

    settings.model = ModelSettings::default();
    settings.save_parts(&path, &["model"]).expect("saved");
    assert!(Settings::load_timed(&path).expect("loaded").1["model"] > chosen);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn a_write_that_fails_leaves_neither_the_value_nor_its_time() {
    let path = store("part-times-undone");
    Settings::default().save(&path).expect("saved");
    let times_before = Settings::load_timed(&path).expect("loaded").1;

    let failed = write(&path, |connection| {
        put(
            connection,
            "pc",
            Some(&json!({"name": "서재"})),
            Changed::Here,
        )?;
        Err(rusqlite::Error::QueryReturnedNoRows)
    });

    assert!(failed.is_err());
    let (loaded, times) = Settings::load_timed(&path).expect("loaded");
    assert_eq!(loaded.pc, None);
    assert_eq!(times, times_before);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn a_language_given_a_first_value_is_not_a_choice_and_taking_it_away_is_not_a_change() {
    let path = store("language-times");
    let mut settings = Settings {
        language: Some(Language::Korean),
        ..Settings::default()
    };

    settings.save_parts(&path, &["language"]).expect("saved");
    assert_eq!(
        Settings::load_timed(&path).expect("loaded").1["language"],
        UNCHOSEN_MS
    );

    settings.language = Some(Language::English);
    settings.save_parts(&path, &["language"]).expect("saved");
    let chosen = Settings::load_timed(&path).expect("loaded").1["language"];
    assert!(chosen > UNCHOSEN_MS);

    settings.language = None;
    settings.save_parts(&path, &["language"]).expect("saved");
    let (loaded, times) = Settings::load_timed(&path).expect("loaded");
    assert_eq!(loaded.language, None);
    assert_eq!(times["language"], chosen);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn saving_and_looking_keep_the_log_open_instead_of_folding_it_back_each_time() {
    let path = store("changes-kept-open");
    let log = path.with_extension("sqlite3-wal");

    Settings::default().save(&path).expect("saved");

    assert!(log.exists(), "the connection that saved stays open");
    let counted = changes(&path).expect("counted");
    Settings {
        pc: Some(PcSettings {
            name: Some(String::from("서재")),
        }),
        ..Settings::default()
    }
    .save_parts(&path, &["pc"])
    .expect("saved");
    assert_eq!(changes(&path), Some(counted + 1));
    assert!(log.exists());
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[test]
fn a_read_does_not_wait_behind_a_writer_waiting_for_another_process() {
    let path = store("read-beside-waiting-writer");
    Settings::default().save(&path).expect("saved");
    let other = Connection::open(&path).expect("another process's connection");
    other
        .execute_batch("BEGIN IMMEDIATE")
        .expect("another process writes");
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            Settings {
                pc: Some(PcSettings {
                    name: Some(String::from("서재")),
                }),
                ..Settings::default()
            }
            .save_parts(&path, &["pc"])
        });
        std::thread::sleep(std::time::Duration::from_millis(200));

        let loaded = Settings::load(&path);
        let writer_waited = !writer.is_finished();
        other.execute_batch("COMMIT").expect("the other write ends");

        assert_eq!(loaded.expect("loaded").pc, None);
        assert!(writer_waited, "the read came back only after the writer");
        writer.join().expect("joined").expect("saved");
    });
    assert!(Settings::load(&path).expect("loaded").pc.is_some());
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[cfg(unix)]
#[test]
fn a_read_after_the_file_was_taken_away_and_kept_again_reads_the_new_file() {
    let path = store("read-new-file");
    Settings {
        pc: Some(PcSettings {
            name: Some(String::from("서재")),
        }),
        ..Settings::default()
    }
    .save_parts(&path, &["pc"])
    .expect("saved");
    assert!(Settings::load(&path).expect("loaded").pc.is_some());

    std::fs::remove_dir_all(path.parent().expect("a folder")).expect("removed");
    Settings::default()
        .save_parts(&path, &["assistant"])
        .expect("saved");

    assert_eq!(Settings::load(&path).expect("loaded").pc, None);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

#[cfg(unix)]
#[test]
fn settings_kept_again_after_their_file_was_taken_away_land_in_a_new_file() {
    let path = store("taken-away");
    Settings {
        pc: Some(PcSettings {
            name: Some(String::from("서재")),
        }),
        ..Settings::default()
    }
    .save_parts(&path, &["pc"])
    .expect("saved");

    std::fs::remove_dir_all(path.parent().expect("a folder")).expect("removed");
    assert_eq!(changes(&path), Some(0));
    Settings::default()
        .save_parts(&path, &["assistant"])
        .expect("saved");

    assert!(path.exists());
    assert_eq!(Settings::load(&path).expect("loaded").pc, None);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

fn model_of(part: Value) -> ModelSettings {
    parse(json!({ "model": part })).expect("parsed").model
}

#[test]
fn the_summary_model_defaults_to_haiku_on_anthropic_and_to_the_chat_model_elsewhere() {
    let anthropic = model_of(json!({"provider": "anthropic"}));
    let sonnet = model_of(json!({"provider": "anthropic", "model": "claude-opus-5-5"}));
    let openai = model_of(json!({"provider": "openai", "model": "gpt-a"}));
    let local = model_of(
        json!({"provider": "openai-compatible", "base_url": "http://a", "model": "qwen3"}),
    );

    assert_eq!(anthropic.chat_model(), "claude-sonnet-5-6");
    assert_eq!(anthropic.summary_model(), "claude-haiku-5-5");
    assert_eq!(sonnet.chat_model(), "claude-opus-5-5");
    assert_eq!(sonnet.summary_model(), "claude-haiku-5-5");
    assert_eq!(openai.summary_model(), "gpt-a");
    assert_eq!(local.summary_model(), "qwen3");
}

#[test]
fn a_named_summary_model_is_the_one_used_on_every_provider() {
    let anthropic = model_of(json!({"provider": "anthropic", "summary_model": "claude-opus-5-5"}));
    let openai =
        model_of(json!({"provider": "openai", "model": "gpt-a", "summary_model": "gpt-b"}));
    let local = model_of(json!({
        "provider": "openai-compatible",
        "base_url": "http://a",
        "model": "qwen3",
        "summary_model": "qwen3-small"
    }));

    assert_eq!(anthropic.summary_model(), "claude-opus-5-5");
    assert_eq!(openai.summary_model(), "gpt-b");
    assert_eq!(openai.chat_model(), "gpt-a");
    assert_eq!(local.summary_model(), "qwen3-small");
}

#[test]
fn a_summary_model_written_back_reads_the_same_and_none_is_not_written() {
    let named =
        parse(json!({"model": {"provider": "anthropic", "summary_model": "claude-opus-5-5"}}))
            .expect("parsed");
    let unnamed = parse(json!({"model": {"provider": "anthropic"}})).expect("parsed");

    assert_eq!(kept("summary-named", &named), named);
    assert_eq!(
        serde_json::to_value(&unnamed.model).expect("json"),
        json!({"provider": "anthropic"})
    );
    assert_eq!(
        Form::of(&named.model).settings().expect("valid"),
        named.model
    );
    assert_eq!(
        Form::of(&unnamed.model).settings().expect("valid"),
        unnamed.model
    );
}

#[test]
fn a_model_is_built_with_or_without_a_summary_model_of_its_own() {
    let key = |_: &str| Some(Secret::from("k"));
    let apart = model_of(json!({"provider": "anthropic", "summary_model": "claude-opus-5-5"}));
    let same = model_of(json!({"provider": "anthropic", "summary_model": "claude-sonnet-5-6"}));
    let local =
        model_of(json!({"provider": "openai-compatible", "base_url": "http://a", "model": "m"}));

    for model in [apart, same, local] {
        let settings = Settings {
            model,
            ..Settings::default()
        };
        assert!(settings.model(&home(), key).is_ok());
    }
}

fn home() -> crate::home::Home {
    crate::home::Home {
        root: std::env::temp_dir().join(format!("dotori-settings-{}", std::process::id())),
    }
}

fn chatting(kind: RunnerKind, chosen: Option<RunnerKind>) -> Settings {
    Settings {
        sub_sessions: Some(SubSessionSettings {
            providers: vec![ProviderSettings {
                id: String::from("p1"),
                label: String::from("Mine"),
                kind,
                command: Some(std::env::current_exe().expect("this test")),
                model: None,
                account: None,
                skip_permissions: false,
            }],
        }),
        chat_agent: chosen,
        ..Settings::default()
    }
}

#[test]
fn a_coding_agent_chosen_for_the_conversation_needs_no_key() {
    let settings = chatting(RunnerKind::ClaudeCode, Some(RunnerKind::ClaudeCode));
    assert!(settings.model(&home(), |_: &str| None).is_ok());
    assert!(
        !settings
            .used_secrets()
            .contains(&String::from(ANTHROPIC_KEY))
    );
    let unchosen = chatting(RunnerKind::ClaudeCode, None);
    assert!(unchosen.model(&home(), |_: &str| None).is_err());
}

#[test]
fn only_an_agent_that_may_chat_carries_the_conversation() {
    let antigravity = chatting(RunnerKind::Antigravity, Some(RunnerKind::Antigravity));
    let error = antigravity
        .model(&home(), |_: &str| None)
        .err()
        .expect("refused");
    assert!(error.to_string().contains("cannot carry"), "{error}");
}

#[test]
fn the_agent_carrying_the_conversation_is_the_registered_one_or_else_the_one_found() {
    let registered = chatting(RunnerKind::Codex, Some(RunnerKind::Codex));
    let provider = registered
        .sub_sessions
        .as_ref()
        .map(|sessions| &sessions.providers[0]);
    let found = PathBuf::from("/found/codex");

    let mine = configs::chat_program(RunnerKind::Codex, provider, || None).expect("registered");
    let gone = ProviderSettings {
        command: Some(PathBuf::from("/nowhere/codex")),
        ..provider.expect("one").clone()
    };

    assert_eq!(Some(&mine), provider.and_then(|p| p.command.as_ref()));
    assert_eq!(
        configs::chat_program(RunnerKind::Codex, Some(&gone), || Some(found.clone())).ok(),
        Some(found)
    );
    assert!(matches!(
        configs::chat_program(RunnerKind::Codex, Some(&gone), || None),
        Err(ModelError::NoAgent(RunnerKind::Codex))
    ));
    assert!(matches!(
        configs::chat_program(RunnerKind::Codex, None, || None),
        Err(ModelError::NoAgent(RunnerKind::Codex))
    ));
}

#[test]
fn a_server_that_asks_every_time_holds_even_the_calls_it_says_only_read() {
    let settings = parse(json!({
        "mcp": [
            { "name": "mail", "command": "mail-mcp", "ask": "changes" },
            { "name": "shop", "url": "https://shop.example/mcp", "ask": "every" },
            { "name": "notes", "command": "notes-mcp" }
        ]
    }))
    .expect("parsed");

    let asked = settings.asked();

    assert!(!asked.needs("mail__read", true));
    assert!(asked.needs("mail__send", false));
    assert!(asked.needs("shop__read", true));
    assert!(asked.needs("shop__buy", false));
    assert!(!asked.needs("notes__read", true));
    assert_eq!(
        settings.relays(|_| None, true, &[], &no_logins()).0.len(),
        2,
        "both servers that ask stay with the daemon"
    );
}
