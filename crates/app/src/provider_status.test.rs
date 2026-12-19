use super::*;

fn scratch(name: &str) -> Home {
    let home = Home {
        root: std::env::temp_dir().join(format!("dotori-{name}-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    home
}

#[test]
fn a_signed_in_account_is_kept_and_named_by_its_email() {
    let home = scratch("accounts");
    let ready = Status::Ready {
        version: String::from("2.1.332"),
        account: Some(String::from("owner@example.com")),
        plan: Some(String::from("max")),
    };
    remember(&home, RunnerKind::ClaudeCode, "claude-1", &ready);
    remember(
        &home,
        RunnerKind::Codex,
        "codex-1",
        &Status::SignedOut {
            version: String::from("0.147.0"),
        },
    );

    let found = accounts(&home, RunnerKind::ClaudeCode);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].id, "claude-1");
    assert_eq!(found[0].named().as_deref(), Some("owner@example.com"));
    assert_eq!(found[0].plan.as_deref(), Some("max"));
    assert!(
        accounts(&home, RunnerKind::Codex).is_empty(),
        "a signed out account"
    );
    assert!(accounts(&home, RunnerKind::Pi).is_empty());
    let _ = std::fs::remove_dir_all(&home.root);
}

#[test]
fn the_url_and_the_one_time_code_are_read_from_what_the_agent_says() {
    let mut seen = Seen::default();
    seen.follow(
        "\u{1b}[90mOpenAI's command-line coding agent\u{1b}[0m",
        RunnerKind::Codex,
    );
    seen.follow(
        "   \u{1b}[94mhttps://auth.openai.com/codex/device\u{1b}[0m",
        RunnerKind::Codex,
    );
    seen.follow(
        "2. Enter this one-time code \u{1b}[90m(expires in 15 minutes)\u{1b}[0m",
        RunnerKind::Codex,
    );
    seen.follow("   \u{1b}[94m9M59-G2P11\u{1b}[0m", RunnerKind::Codex);

    assert_eq!(
        seen.url.as_deref(),
        Some("https://auth.openai.com/codex/device")
    );
    assert_eq!(seen.code.as_deref(), Some("9M59-G2P11"));
    assert!(seen.said.contains("Enter this one-time code"));
    assert!(!seen.said.contains('\u{1b}'), "the colors are gone");
}

#[test]
fn claude_says_where_to_go_and_never_a_code_of_its_own() {
    let mut seen = Seen::default();
    seen.follow("Opening browser to sign in…", RunnerKind::ClaudeCode);
    seen.follow("If the browser didn't open, visit:", RunnerKind::ClaudeCode);
    seen.follow(
        "https://claude.ai/oauth/authorize?z-vkDbaiQJXLMpT6LD4WpcbqTxn3GFTVcbqT81G_DKccc",
        RunnerKind::ClaudeCode,
    );
    seen.follow("Paste code here if prompted > ", RunnerKind::ClaudeCode);

    assert_eq!(
        seen.url.as_deref(),
        Some("https://claude.ai/oauth/authorize?z-vkDbaiQJXLMpT6LD4WpcbqTxn3GFTVcbqT81G_DKccc")
    );
    assert_eq!(seen.code, None);
}

#[test]
fn only_a_signed_in_agent_is_kept() {
    let home = scratch("accounts-none");
    remember(&home, RunnerKind::ClaudeCode, "claude-1", &Status::Checking);
    assert!(
        accounts(&home, RunnerKind::ClaudeCode).is_empty(),
        "nothing was signed in"
    );
    let _ = std::fs::remove_dir_all(&home.root);
}

#[test]
fn a_card_without_an_email_is_named_by_its_plan() {
    let account = Account {
        id: String::from("codex-1"),
        kind: RunnerKind::Codex,
        email: None,
        plan: Some(String::from("ChatGPT")),
    };
    assert_eq!(account.named().as_deref(), Some("ChatGPT"));
    let unnamed = Account {
        id: String::from("codex-2"),
        kind: RunnerKind::Codex,
        email: None,
        plan: None,
    };
    assert_eq!(unnamed.named(), None);
}

#[test]
fn what_the_agent_says_may_be_cut_in_the_middle_of_a_character() {
    let mut seen = Seen::default();
    for _ in 0..400 {
        seen.follow("Opening the browser to sign in…", RunnerKind::ClaudeCode);
    }
    assert!(seen.said.len() <= SAID);
    assert!(seen.said.ends_with("sign in…\n"));
}

#[test]
fn the_sign_in_address_wins_over_other_addresses_the_agent_prints() {
    let mut seen = Seen::default();
    seen.follow(
        "Docs at https://docs.example.com/help",
        RunnerKind::ClaudeCode,
    );
    seen.follow("https://other.example.com/status", RunnerKind::ClaudeCode);
    assert_eq!(
        seen.url.as_deref(),
        Some("https://other.example.com/status")
    );
    seen.follow(
        "visit https://claude.ai/oauth/authorize?code=1",
        RunnerKind::ClaudeCode,
    );
    seen.follow("See https://docs.example.com/more", RunnerKind::ClaudeCode);
    assert_eq!(
        seen.url.as_deref(),
        Some("https://claude.ai/oauth/authorize?code=1")
    );
}

#[test]
fn a_sign_in_folder_without_an_account_is_abandoned() {
    let home = scratch("abandon");
    let empty = home.account("claude-1");
    let kept = home.account("claude-2");
    std::fs::create_dir_all(&empty).expect("a folder");
    std::fs::create_dir_all(&kept).expect("a folder");
    remember(
        &home,
        RunnerKind::ClaudeCode,
        "claude-2",
        &Status::Ready {
            version: String::from("2.1.332"),
            account: None,
            plan: None,
        },
    );
    assert!(abandon(&home, "claude-1"));
    assert!(!empty.exists());
    assert!(!abandon(&home, "claude-2"));
    assert!(kept.exists());
    let _ = std::fs::remove_dir_all(&home.root);
}

#[test]
fn opencode_counting_no_credentials_is_signed_out() {
    let listed = "┌  Credentials ~/.local/share/opencode/auth.json\n│\n└  0 credentials\n";
    assert!(open_code_signed_out(listed));
}

#[test]
fn opencode_with_a_credential_or_a_key_in_the_environment_is_signed_in() {
    let stored = "┌  Credentials ~/.local/share/opencode/auth.json\n│\n●  Anthropic oauth\n│\n└  1 credentials\n";
    assert!(!open_code_signed_out(stored));
    let from_environment = concat!(
        "┌  Credentials ~/.local/share/opencode/auth.json\n│\n└  0 credentials\n",
        "┌  Environment\n│\n●  Anthropic ANTHROPIC_API_KEY\n│\n└  1 environment variable\n",
    );
    assert!(!open_code_signed_out(from_environment));
}

#[cfg(unix)]
mod unix {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn a_command_that_never_answers_is_stopped_at_the_limit() {
        let started = Instant::now();
        let error = run(shell("sleep 30"), Duration::from_millis(200)).expect_err("timed out");
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_command_that_answers_gives_its_output() {
        let output = run(shell("echo said; echo err >&2"), Duration::from_secs(5)).expect("ran");
        assert_eq!(output.stdout, b"said\n");
        assert_eq!(output.stderr, b"err\n");
    }

    #[test]
    fn the_hidden_variables_never_reach_the_agent() {
        let mut command = account_command(
            RunnerKind::Codex,
            Path::new("sh"),
            None,
            &[String::from("HOME")],
        );
        command.args(["-c", "echo \"${HOME-unset}\""]);
        let output = run(command, Duration::from_secs(5)).expect("ran");
        assert_eq!(output.stdout, b"unset\n");
    }

    #[test]
    fn opencode_without_a_login_is_signed_out() {
        let root =
            std::env::temp_dir().join(format!("dotori-opencode-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("made");
        let agent = root.join("opencode");
        dotori_testing::program(&agent, "#!/bin/sh\necho 'No authenticated integrations'\n");
        assert_eq!(
            open_code(&agent, None, &[], String::from("2.0")),
            Status::SignedOut {
                version: String::from("2.0"),
            }
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn login(script: &str) -> Login {
        let mut command = shell(script);
        command.stdin(Stdio::piped());
        detach(&mut command);
        let child = command.spawn().expect("spawned");
        Login {
            id: child.id(),
            child,
            seen: Arc::default(),
            input: None,
        }
    }

    fn alive(id: u32) -> bool {
        Command::new("kill")
            .args(["-0", &id.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    #[test]
    fn dropping_a_sign_in_ends_an_agent_that_ignores_the_first_request() {
        let login = login("trap '' TERM; sleep 30 & wait");
        let id = login.id;
        let started = Instant::now();
        drop(login);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert!(!alive(id), "the agent is gone");
    }

    #[test]
    fn dropping_a_sign_in_that_already_ended_signals_nothing() {
        let mut login = login("exit 0");
        let started = Instant::now();
        while login.finished().is_none() {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        let started = Instant::now();
        drop(login);
        assert!(started.elapsed() < Duration::from_millis(500));
    }
}
