use dotori_core::carried::Room;

use super::*;

fn parse(text: &str) -> Result<Settings, toml::de::Error> {
    toml::from_str(text)
}

#[test]
fn an_empty_file_means_anthropic_with_every_default() {
    assert_eq!(parse("").expect("parsed"), Settings::default());
}

#[test]
fn a_missing_file_means_every_default() {
    let path = std::env::temp_dir().join("dotori-settings-that-does-not-exist.toml");

    assert_eq!(Settings::load(&path).expect("loaded"), Settings::default());
}

#[test]
fn an_openai_compatible_server_needs_an_address_and_a_model() {
    let settings = parse(
        r#"
[model]
provider = "openai-compatible"
base_url = "http://localhost:11434/v1"
model = "qwen3"
"#,
    )
    .expect("parsed");

    assert_eq!(
        settings.model,
        ModelSettings::OpenaiCompatible {
            base_url: String::from("http://localhost:11434/v1"),
            model: String::from("qwen3"),
            max_tokens: None,
            context_window: None,
        }
    );
    assert!(parse("[model]\nprovider = \"openai-compatible\"\nmodel = \"x\"").is_err());
}

#[test]
fn a_key_written_into_the_file_is_refused() {
    assert!(parse("[model]\nprovider = \"anthropic\"\napi_key = \"sk-ant\"").is_err());
}

#[test]
fn the_anthropic_key_is_the_one_kept_under_its_name() {
    let settings = Settings::default();

    let error = settings.model(|_| None).err().expect("needs a key");
    assert!(matches!(&error, ModelError::MissingKey { name, .. } if name == ANTHROPIC_KEY));
    assert_eq!(
        error.to_string(),
        "give your Anthropic API key in the settings window"
    );
    assert!(
        settings
            .model(|name| (name == ANTHROPIC_KEY).then(|| String::from("k")))
            .is_ok()
    );
}

#[test]
fn the_settings_cannot_name_where_a_key_is_read_from() {
    assert!(parse("[model]\nprovider = \"anthropic\"\napi_key_env = \"MY_KEY\"").is_err());
    assert!(parse("[slack]\nowner = \"U1\"\nbot_token_env = \"MY_BOT\"").is_err());
    assert!(parse("[telegram]\nowner = 42\ntoken_env = \"MY_TG\"").is_err());
    assert!(parse("[[mcp]]\nname = \"n\"\nurl = \"https://a\"\ntoken_env = \"T\"").is_err());
}

#[test]
fn an_openai_compatible_server_is_sent_the_key_kept_under_dotoris_name_or_none() {
    let settings =
        parse("[model]\nprovider = \"openai-compatible\"\nbase_url = \"http://a\"\nmodel = \"m\"")
            .expect("parsed");
    let asked = std::cell::RefCell::new(Vec::new());

    settings
        .model(|name| {
            asked.borrow_mut().push(name.to_owned());
            None
        })
        .expect("a server needs no key");

    assert_eq!(asked.into_inner(), [MODEL_KEY]);
}

#[test]
fn settings_written_back_read_the_same() {
    let settings = parse("[model]\nprovider = \"anthropic\"\neffort = \"low\"").expect("parsed");

    let text = toml::to_string(&settings).expect("written");

    assert_eq!(parse(&text).expect("parsed"), settings);
}

#[test]
fn a_language_written_back_reads_the_same() {
    let settings = parse("language = \"ko\"").expect("parsed");

    let text = toml::to_string(&settings).expect("written");

    assert!(text.contains("language = \"ko\""), "{text}");
    assert_eq!(parse(&text).expect("parsed"), settings);
}

#[test]
fn a_form_round_trips_through_the_settings_it_shows() {
    let earlier = ModelSettings::Anthropic {
        model: None,
        base_url: None,
        max_tokens: Some(8000),
        context_window: Some(400_000),
        effort: Some(String::from("low")),
    };

    let form = Form::of(&earlier);

    assert_eq!(form.clone().settings().expect("valid"), earlier);
    let switched = Form {
        openai_compatible: true,
        model: Some(String::from("qwen3")),
        base_url: Some(String::from("http://localhost:11434/v1")),
        ..form
    };
    assert_eq!(
        switched.settings().expect("valid"),
        ModelSettings::OpenaiCompatible {
            base_url: String::from("http://localhost:11434/v1"),
            model: String::from("qwen3"),
            max_tokens: Some(8000),
            context_window: Some(400_000),
        }
    );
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
        openai_compatible: true,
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
        openai_compatible: true,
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
    let form = |openai_compatible, max_tokens, context_window| Form {
        openai_compatible,
        max_tokens,
        context_window,
        ..Form::default()
    };

    assert!(form(false, Some(9000), Some(8000)).reply_exceeds_window());
    assert!(form(false, None, Some(8000)).reply_exceeds_window());
    assert!(!form(true, None, Some(8000)).reply_exceeds_window());
    assert!(!form(false, Some(8000), Some(8000)).reply_exceeds_window());
    assert!(!form(false, Some(9000), None).reply_exceeds_window());
}

#[test]
fn an_openai_compatible_model_without_capacity_sends_no_reply_limit() {
    let settings = parse(
        r#"
[model]
provider = "openai-compatible"
base_url = "http://localhost:11434/v1"
model = "qwen3"
"#,
    )
    .expect("parsed");

    let model = settings.model(|_: &str| None).expect("built");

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
        openai_compatible: true,
        model: Some(String::from("qwen3")),
        ..Form::default()
    };

    assert!(form.settings().is_err());
}

#[test]
fn saved_settings_load_back() {
    let path = std::env::temp_dir()
        .join(format!("dotori-settings-{}", std::process::id()))
        .join("settings.toml");
    let settings = parse("[model]\nprovider = \"anthropic\"\neffort = \"high\"").expect("parsed");

    settings.save(&path).expect("saved");

    assert_eq!(Settings::load(&path).expect("loaded"), settings);
}

fn channels(
    settings: &Settings,
    key: impl Fn(&str) -> Option<String>,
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
    let settings = parse("[slack]\nowner = \"U012AB3CD\"").expect("parsed");
    let missing = channels(&settings, |_| None).err().expect("needs tokens");
    assert!(missing.contains("app token"), "{missing}");
    let only_app = channels(&settings, |name| {
        (name == SLACK_APP_KEY).then(|| String::from("xapp"))
    })
    .err()
    .expect("needs the bot token");
    assert!(only_app.contains("bot token"), "{only_app}");

    let built = channels(&settings, |_| Some(String::from("token"))).expect("built");
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].id().as_str(), "slack");
}

#[test]
fn slack_stays_off_until_it_knows_whose_messages_to_hear() {
    let key = |_: &str| Some(String::from("token"));
    for text in ["[slack]", "[slack]\nowner = \"  \""] {
        let settings = parse(text).expect("parsed");
        let error = channels(&settings, key).err().expect("needs the owner");
        assert!(error.contains("owner"), "{error}");
    }
}

#[test]
fn a_slack_token_written_into_the_file_is_refused() {
    assert!(parse("[slack]\nbot_token = \"xoxb-1\"").is_err());
}

#[test]
fn slack_settings_survive_a_save() {
    let settings =
        parse("[model]\nprovider = \"anthropic\"\n\n[slack]\nowner = \"U1\"").expect("parsed");
    let text = toml::to_string(&settings).expect("written");
    assert_eq!(parse(&text).expect("read back"), settings);
}

#[test]
fn a_browser_section_from_before_still_loads_and_forgets_headless() {
    let settings = parse("[browser]\npath = \"/opt/chrome\"\nheadless = true").expect("parsed");
    assert!(
        !toml::to_string(&settings)
            .expect("written")
            .contains("headless")
    );
    assert_eq!(
        settings.browser,
        Some(BrowserSettings {
            path: Some(PathBuf::from("/opt/chrome")),
            old_headless: Some(true),
        })
    );
    assert!(parse("[browser]\nprofile = \"x\"").is_err());
}

#[test]
fn the_sub_session_section_registers_providers_and_a_default() {
    let settings = parse(
        "[sub_sessions]\ndefault = \"Claude\"\n\n\
         [[sub_sessions.providers]]\nlabel = \"내장 루프\"\nkind = \"llm\"\n\n\
         [[sub_sessions.providers]]\nlabel = \"Claude\"\nkind = \"claude-code\"\ncommand = \"/opt/claude\"\nmodel = \"claude-opus-5-5\"\naccount = \"claude-1\"\n",
    )
    .expect("parsed");
    let chosen = settings.sub_sessions.expect("a section");
    assert_eq!(chosen.default_label(), "Claude");
    let providers = chosen.effective();
    assert_eq!(providers.len(), 2);
    assert_eq!(providers[1].label, "Claude");
    assert_eq!(providers[1].kind, RunnerKind::ClaudeCode);
    assert_eq!(
        providers[1].command,
        Some(std::path::PathBuf::from("/opt/claude"))
    );
    assert_eq!(providers[1].model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(providers[1].account.as_deref(), Some("claude-1"));
    assert!(parse("[sub_sessions.providers]\nkind = \"llm\"").is_err());
    assert!(
        parse(
            "[sub_sessions]\ndefault = \"x\"\n\n\
             [[sub_sessions.providers]]\nlabel = \"x\"\nkind = \"cursor\""
        )
        .is_err()
    );
}

#[test]
fn the_old_table_name_is_not_read() {
    assert!(parse("[sub_tasks]\ndefault = \"x\"").is_err());
}

#[test]
fn the_main_prompt_names_the_registered_providers() {
    let quiet = parse("").expect("parsed");
    assert!(
        !quiet
            .main_system()
            .contains("name one of the owner's providers")
    );

    let named = parse(
        "[sub_sessions]\ndefault = \"Claude\"\n\n\
         [[sub_sessions.providers]]\nlabel = \"내장 루프\"\nkind = \"llm\"\n\n\
         [[sub_sessions.providers]]\nlabel = \"Claude\"\nkind = \"claude-code\"",
    )
    .expect("parsed");
    let prompt = named.main_system();
    assert!(prompt.contains("`내장 루프`"));
    assert!(prompt.contains("`Claude`"));
    assert!(prompt.contains("`Claude` runs it"));
}

#[test]
fn embeddings_are_off_unless_named_and_take_the_key_kept_under_dotoris_name() {
    let none = Settings::default();
    assert_eq!(none.embedding(|_| None), Ok(None));

    let settings = parse(
        "[memory.embeddings]\nbase_url = \"https://api.openai.com/v1\"\nmodel = \"text-embedding-3-small\"\ndimensions = 512",
    )
    .expect("parsed");
    let config = settings
        .embedding(|name| (name == EMBEDDING_KEY).then(|| String::from("sk-test")))
        .expect("built")
        .expect("on");
    assert_eq!(config.model, "text-embedding-3-small");
    assert_eq!(config.api_key.as_deref(), Some("sk-test"));
    assert_eq!(config.dimensions, Some(512));

    let local =
        parse("[memory.embeddings]\nbase_url = \"http://localhost:11434/v1\"\nmodel = \"bge-m3\"")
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
        parse("[memory.embeddings]\nmodel = \"x\"\nbase_url = \"y\"\napi_key = \"sk\"").is_err()
    );
}

#[test]
fn relayed_servers_come_by_address_or_command_and_take_the_tokens_kept_for_them() {
    let settings = parse(
        "[[mcp]]\nname = \"notes\"\nurl = \"https://notes.example/mcp\"\n\n\
         [[mcp]]\nname = \"files\"\ncommand = \"files-mcp\"\nargs = [\"--root\", \"/x\"]\ntools = [\"read\"]\n\n\
         [[mcp]]\nname = \"both\"\nurl = \"https://a\"\ncommand = \"b\"",
    )
    .expect("parsed");
    let (chosen, wrong) = settings.relays(|_| None, false, &[]);
    assert_eq!(chosen.len(), 2);
    assert_eq!(chosen[1].name, "files");
    assert_eq!(chosen[1].tools, Some(vec![String::from("read")]));
    assert_eq!(
        chosen[0].reach,
        Reach::Http {
            url: String::from("https://notes.example/mcp"),
            token: None,
        }
    );
    assert_eq!(wrong.len(), 1);
    let (chosen, _) = settings.relays(
        |name| (name == "NOTES_TOKEN").then(|| String::from("t")),
        false,
        &[],
    );
    assert_eq!(
        chosen[0].reach,
        Reach::Http {
            url: String::from("https://notes.example/mcp"),
            token: Some(String::from("t")),
        }
    );
    let text = toml::to_string(&settings).expect("written");
    assert_eq!(parse(&text).expect("read back"), settings);
}

#[test]
fn a_relayed_token_written_into_the_file_is_refused() {
    assert!(parse("[[mcp]]\nname = \"n\"\nurl = \"https://a\"\ntoken = \"t\"").is_err());
}

#[test]
fn the_peers_section_says_how_other_pcs_reach_this_one_and_survives_a_save() {
    let settings = parse(
        "[peers]\nlisten = \"0.0.0.0:47820\"\naddress = \"desk.ts.net:47820\"\nname = \"데스크톱\"",
    )
    .expect("parsed");
    let peers = settings.peers.clone().expect("peers");
    assert_eq!(peers.address.as_deref(), Some("desk.ts.net:47820"));
    assert_eq!(crate::peers::name(&settings), "데스크톱");
    let text = toml::to_string(&settings).expect("written");
    assert_eq!(parse(&text).expect("read back"), settings);
    assert!(parse("[peers]\nsecret = \"x\"").is_err());
}

#[test]
fn saving_some_sections_keeps_the_owners_comments_and_the_rest_of_the_file() {
    let folder = std::env::temp_dir().join(format!("dotori-parts-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let path = folder.join("settings.toml");
    std::fs::write(
        &path,
        "# 내 설정\n[model]\nprovider = \"anthropic\"\n\n# 노트북만\n[peers]\nname = \"노트북\" # 이름\n\n[memory]\n",
    )
    .expect("written");
    let mut settings = Settings::load(&path).expect("loaded");
    settings.model = ModelSettings::OpenaiCompatible {
        base_url: String::from("http://x"),
        model: String::from("m"),
        max_tokens: None,
        context_window: None,
    };
    settings.memory = None;

    settings
        .save_parts(&path, &["model", "memory"])
        .expect("saved");

    let text = std::fs::read_to_string(&path).expect("read");
    assert!(text.contains("# 내 설정"), "{text}");
    assert!(text.contains("# 노트북만"), "{text}");
    assert!(text.contains("name = \"노트북\" # 이름"), "{text}");
    assert!(!text.contains("[memory]"), "{text}");
    assert_eq!(Settings::load(&path).expect("read back"), settings);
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
fn relayed_tools_the_owner_listed_wait_for_their_ok() {
    let settings = parse(
        "[[mcp]]\nname = \"mail\"\ncommand = \"mail-mcp\"\nconfirm = [\"send\"]\n\n\
         [[mcp]]\nname = \"chat\"\nurl = \"https://chat.example/mcp\"\nconfirm = [\"*\"]\n\n\
         [[mcp]]\nname = \"notes\"\ncommand = \"notes-mcp\"",
    )
    .expect("parsed");

    let asked = settings.asked();

    let shared: Vec<String> = settings
        .relays(|_| None, false, &[])
        .0
        .into_iter()
        .map(|config| config.name)
        .collect();
    let guarded: Vec<String> = settings
        .relays(|_| None, true, &[])
        .0
        .into_iter()
        .map(|config| config.name)
        .collect();
    assert_eq!(shared, ["notes"]);
    assert_eq!(guarded, ["mail", "chat"]);
    assert!(asked.needs("mail__send"));
    assert!(!asked.needs("mail__read"));
    assert!(asked.needs("chat__post"));
    assert!(!asked.needs("notes__write"));
    assert!(!asked.needs("send"));
    assert_eq!(
        asked.unmatched(["mail__send", "chat__post"].into_iter()),
        Vec::<String>::new()
    );
    assert_eq!(
        asked.unmatched(["mail__Send"].into_iter()),
        ["mail__send", "chat__"]
    );
}

#[test]
fn a_mistyped_confirm_name_makes_its_whole_server_wait_and_its_token_stays_hidden() {
    let settings = parse(
        "[[mcp]]\nname = \"mail\"\nurl = \"https://mail.example/mcp\"\n\
         confirm = [\"send_mesage\"]\n\n\
         [[mcp]]\nname = \"notes\"\ncommand = \"notes-mcp\"\n\n\
         [[mcp]]\nname = \"mail\"\ncommand = \"other-mail\"",
    )
    .expect("parsed");
    let mut asked = settings.asked();

    for name in asked.unmatched(["mail__send_message"].into_iter()) {
        asked.close_server_of(&name);
    }

    assert!(asked.needs("mail__send_message"));
    assert!(asked.needs("mail__read"));
    assert!(!asked.needs("notes__write"));
    assert_eq!(settings.guarded_secrets(), ["MAIL_TOKEN"]);
    let (shared, wrong) = settings.relays(|_| Some(String::from("t")), false, &[]);
    let names: Vec<&str> = shared.iter().map(|config| config.name.as_str()).collect();
    assert_eq!(names, ["notes"]);
    assert!(wrong[0].contains("already has this name"), "{wrong:?}");
}

#[test]
fn telegram_needs_its_token_and_owner_and_stays_apart_from_slack() {
    let settings = parse("[slack]\nowner = \"U1\"\n\n[telegram]\nowner = 42").expect("parsed");

    let (built, off) = settings.channels(|name| (name != TELEGRAM_KEY).then(|| String::from("t")));
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].id().as_str(), "slack");
    assert!(
        off[0].contains("Telegram is off") && off[0].contains("bot token"),
        "{off:?}"
    );

    let (built, off) = settings.channels(|_| Some(String::from("123:t")));
    assert!(off.is_empty(), "{off:?}");
    let names: Vec<&str> = built.iter().map(|channel| channel.id().as_str()).collect();
    assert_eq!(names, ["slack", "telegram"]);

    let (_, off) = parse("[telegram]")
        .expect("parsed")
        .channels(|_| Some(String::from("t")));
    assert!(off[0].contains("owner"), "{off:?}");
    assert!(parse("[telegram]\ntoken = \"123:t\"").is_err());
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
    let settings = parse("[telegram]\nowner = 42\n\n[discord]\nowner = \"123456789012345678\"")
        .expect("parsed");

    let (built, off) = settings.channels(|name| (name != DISCORD_KEY).then(|| String::from("t")));
    assert_eq!(built.len(), 1);
    assert_eq!(built[0].id().as_str(), "telegram");
    assert!(
        off[0].contains("Discord is off") && off[0].contains("bot token"),
        "{off:?}"
    );

    let (built, off) = settings.channels(|_| Some(String::from("t")));
    assert!(off.is_empty(), "{off:?}");
    let names: Vec<&str> = built.iter().map(|channel| channel.id().as_str()).collect();
    assert_eq!(names, ["telegram", "discord"]);

    let (_, off) = parse("[discord]\nowner = \"me\"")
        .expect("parsed")
        .channels(|_| Some(String::from("t")));
    assert!(off[0].contains("owner"), "{off:?}");
    assert!(parse("[discord]\ntoken = \"t\"").is_err());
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
            icon: None,
        }),
        ..Settings::default()
    };

    let told = settings.named(DEFAULT_SYSTEM);

    assert!(
        told.starts_with("You are 별, the owner's personal assistant"),
        "{told}"
    );
    assert!(
        told.contains(&format!(
            "When nothing shows it, write in {}.",
            crate::language::current().english_name()
        )),
        "{told}"
    );
    assert!(
        settings
            .named(SUB_SESSION_SYSTEM)
            .contains("sub-session of 별,")
    );
}

#[test]
fn every_name_a_secret_is_read_under_is_a_secret_name() {
    for model in [
        "[model]\nprovider = \"anthropic\"",
        "[model]\nprovider = \"openai-compatible\"\nbase_url = \"http://a\"\nmodel = \"m\"",
    ] {
        let settings = parse(&format!(
            "{model}\n\n[slack]\nowner = \"U1\"\n\n\
             [telegram]\nowner = 42\n\n\
             [discord]\nowner = \"123456789012345678\"\n\n\
             [memory.embeddings]\nbase_url = \"http://e\"\nmodel = \"e\"\n\n\
             [[mcp]]\nname = \"mail\"\nurl = \"https://mail.example/mcp\"\nconfirm = [\"*\"]\n\n\
             [[mcp]]\nname = \"notes\"\ncommand = \"notes-mcp\""
        ))
        .expect("parsed");
        let asked = std::cell::RefCell::new(Vec::new());
        let key = |name: &str| {
            asked.borrow_mut().push(name.to_owned());
            Some(String::from("value"))
        };

        settings.model(key).expect("model");
        settings.sub_session_model(key).expect("sub-session model");
        settings.embedding(key).expect("embedding");
        let (_, off) = settings.channels(key);
        assert!(off.is_empty(), "{off:?}");
        settings.relays(key, true, &[]);
        settings.relays(key, false, &[]);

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
    let everything = parse(
        "[model]
provider = \"anthropic\"

         [slack]
owner = \"U1\"

         [telegram]
owner = 42

         [discord]
owner = \"123456789012345678\"

         [memory.embeddings]
base_url = \"http://e\"
model = \"e\"

         [[mcp]]
name = \"notes\"
command = \"notes-mcp\"",
    )
    .expect("parsed");
    assert_eq!(
        everything.used_secrets(),
        [
            "ANTHROPIC_API_KEY",
            "DISCORD_BOT_TOKEN",
            "DOTORI_EMBEDDING_API_KEY",
            "NOTES_TOKEN",
            "SLACK_APP_TOKEN",
            "SLACK_BOT_TOKEN",
            "TELEGRAM_BOT_TOKEN",
        ]
    );

    let server = parse(
        "[model]
provider = \"openai-compatible\"
base_url = \"http://a\"
model = \"m\"",
    )
    .expect("parsed");
    assert_eq!(server.used_secrets(), [MODEL_KEY]);
}

#[test]
fn a_command_server_gets_its_token_under_its_name_and_the_hidden_names() {
    let settings = parse("[[mcp]]\nname = \"my-notes\"\ncommand = \"notes-mcp\"").expect("parsed");
    let hidden = vec![
        String::from("MY_NOTES_TOKEN"),
        String::from("ANTHROPIC_API_KEY"),
    ];

    let (chosen, _) = settings.relays(|_| Some(String::from("t")), false, &hidden);

    assert_eq!(
        chosen[0].reach,
        Reach::Command {
            program: String::from("notes-mcp"),
            args: Vec::new(),
            token: Some((String::from("MY_NOTES_TOKEN"), String::from("t"))),
            hidden_env: hidden,
        }
    );
    assert!(
        settings
            .secret_names()
            .contains(&String::from("MY_NOTES_TOKEN"))
    );
}

#[test]
fn a_context_window_is_read_from_the_file_and_reaches_the_model() {
    let anthropic = parse(
        "[model]
provider = \"anthropic\"
context_window = 400000",
    )
    .expect("parsed");
    let local = parse(
        r#"
[model]
provider = "openai-compatible"
base_url = "http://localhost:11434/v1"
model = "qwen3"
max_tokens = 8000
context_window = 400000
"#,
    )
    .expect("parsed");

    let key = |_: &str| Some(String::from("k"));
    assert_eq!(
        anthropic.model(key).expect("built").room(),
        Room::for_window(400_000, 16_000)
    );
    assert_eq!(
        local.model(key).expect("built").room(),
        Room::for_window(400_000, 8_000)
    );
    assert_eq!(
        Settings::default().model(key).expect("built").room(),
        Room::DEFAULT
    );
}
