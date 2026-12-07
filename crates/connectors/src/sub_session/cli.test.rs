use super::*;

fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
    }
}

#[test]
fn claude_runs_in_auto_mode_with_the_server_and_no_token_on_the_command_line() {
    let arguments = arguments(
        CodingAgent::ClaudeCode,
        Some(&address()),
        Path::new("last"),
        None,
    );
    let at = |flag: &str| arguments.iter().position(|argument| argument == flag);
    let mode = at("--permission-mode").expect("a mode");
    assert_eq!(arguments[mode + 1], "auto");
    let config = at("--mcp-config").expect("the server");
    let config: Value = serde_json::from_str(&arguments[config + 1]).expect("json");
    assert_eq!(
        config["mcpServers"]["dotori"]["url"],
        "http://127.0.0.1:4000/mcp"
    );
    assert_eq!(
        config["mcpServers"]["dotori"]["headers"]["Authorization"],
        "Bearer ${DOTORI_MCP_TOKEN}"
    );
    assert!(!arguments.iter().any(|argument| argument.contains("secret")));
}

#[test]
fn codex_writes_its_last_message_and_reads_the_brief_from_input() {
    let arguments = arguments(
        CodingAgent::Codex,
        Some(&address()),
        Path::new("last"),
        None,
    );
    assert_eq!(arguments[..2], ["exec", "--approve-for-me"]);
    assert!(arguments.contains(&String::from(
        "mcp_servers.dotori.url=\"http://127.0.0.1:4000/mcp\""
    )));
    assert!(arguments.contains(&String::from(
        "mcp_servers.dotori.bearer_token_env_var=\"DOTORI_MCP_TOKEN\""
    )));
    assert_eq!(arguments.last().map(String::as_str), Some("-"));
    assert!(!arguments.iter().any(|argument| argument.contains("secret")));
}

#[test]
fn no_server_means_no_server_arguments() {
    let claude = arguments(CodingAgent::ClaudeCode, None, Path::new("last"), None);
    assert!(!claude.contains(&String::from("--mcp-config")));
    let codex = arguments(CodingAgent::Codex, None, Path::new("last"), None);
    assert!(!codex.contains(&String::from("-c")));
}

#[test]
fn opencode_runs_privately_with_auto_approval() {
    let arguments = arguments(CodingAgent::OpenCode, None, Path::new("last"), None);
    assert_eq!(
        arguments[..4],
        ["run", "--standalone", "--auto", "--archived"]
    );
}

#[test]
fn pi_prints_one_shot_with_dotoris_instructions() {
    let arguments = arguments(CodingAgent::Pi, None, Path::new("last"), None);
    assert!(arguments.contains(&String::from("--print")));
    assert!(arguments.contains(&String::from("--no-session")));
    assert!(arguments.contains(&String::from("--no-approve")));
    let at = arguments
        .iter()
        .position(|argument| argument == "--append-system-prompt")
        .expect("the instructions");
    assert_eq!(arguments[at + 1], SUB_SESSION_SYSTEM);
}

#[test]
fn opencode_gets_dotori_as_a_remote_server_in_its_own_config() {
    let config = open_code_config(&address(), None).expect("config");
    let config: Value = serde_json::from_str(&config).expect("json");
    let server = &config["mcp"]["servers"]["dotori"];
    assert_eq!(server["type"], "remote");
    assert_eq!(server["url"], "http://127.0.0.1:4000/mcp");
    assert_eq!(server["oauth"], false);
    assert_eq!(
        server["headers"]["Authorization"],
        "Bearer {env:DOTORI_MCP_TOKEN}"
    );
    assert!(!config.to_string().contains("secret"));
}

#[test]
fn opencode_keeps_a_config_it_already_had() {
    let existing = r#"{"permission":{"*":{"*":"allow"}}}"#;
    let config = open_code_config(&address(), Some(existing)).expect("config");
    let config: Value = serde_json::from_str(&config).expect("json");
    assert_eq!(config["permission"]["*"]["*"], "allow");
    assert_eq!(
        config["mcp"]["servers"]["dotori"]["url"],
        "http://127.0.0.1:4000/mcp"
    );
    let broken = open_code_config(&address(), Some("{not json")).expect_err("refused");
    assert!(broken.contains("does not read as JSON"), "{broken}");
}

#[test]
fn pi_reaches_dotoris_tools_through_a_throwaway_extension() {
    assert!(PI_MCP_EXTENSION.contains("registerMcpServer"));
    assert!(PI_MCP_EXTENSION.contains("DOTORI_MCP_URL"));
    assert!(PI_MCP_EXTENSION.contains("DOTORI_MCP_TOKEN"));
    assert!(!PI_MCP_EXTENSION.contains("127.0.0.1"));
}

#[test]
fn a_model_is_asked_for_when_the_provider_names_one() {
    for agent in [
        CodingAgent::ClaudeCode,
        CodingAgent::Codex,
        CodingAgent::OpenCode,
        CodingAgent::Pi,
    ] {
        let with = arguments(agent, None, Path::new("last"), Some("chosen-model"));
        let at = with
            .iter()
            .position(|argument| argument == "--model")
            .expect("a model");
        assert_eq!(with[at + 1], "chosen-model");
        let without = arguments(agent, None, Path::new("last"), None);
        assert!(!without.contains(&String::from("--model")));
    }
}

#[test]
fn an_account_points_the_agent_at_its_own_folder() {
    let folder = Path::new("accounts").join("claude-1");
    for (agent, variable) in [
        (CodingAgent::ClaudeCode, "CLAUDE_CONFIG_DIR"),
        (CodingAgent::Codex, "CODEX_HOME"),
        (CodingAgent::OpenCode, "XDG_DATA_HOME"),
        (CodingAgent::Pi, "PI_CODING_AGENT_DIR"),
    ] {
        let mut command = Command::new("agent");
        set_account(&mut command, agent, Some(&folder));
        let set = command
            .as_std()
            .get_envs()
            .find(|(name, _)| *name == variable)
            .and_then(|(_, value)| value);
        assert_eq!(set, Some(folder.as_os_str()));
        let mut without = Command::new("agent");
        set_account(&mut without, agent, None);
        assert_eq!(
            without.as_std().get_envs().count(),
            0,
            "the default account"
        );
    }
}

#[test]
fn claude_output_becomes_an_outcome() {
    let finished = claude_result(r#"{"type":"result","is_error":false,"result":" done "}"#);
    assert!(matches!(finished, SubSessionOutcome::Finished(text) if text == "done"));
    let failed = claude_result(r#"{"type":"result","is_error":true,"result":"out of credit"}"#);
    assert!(matches!(failed, SubSessionOutcome::Failed(text) if text.contains("out of credit")));
    let garbled = claude_result("not json");
    assert!(matches!(garbled, SubSessionOutcome::Failed(text) if text.contains("not json")));
}

#[test]
fn a_long_error_keeps_its_end() {
    let long = format!("{}끝", "가".repeat(3000));
    let shown = tail(&long);
    assert!(shown.ends_with('끝') && shown.len() <= SHOWN_ERROR);
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_returns_the_agent_answer_and_its_failures() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("dotori-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-claude");
    std::fs::write(
        &script,
        "#!/bin/sh\nread first\ncase \"$first\" in\n\
         '# fail') echo broken >&2; exit 3;;\n\
         *) printf '{\"is_error\":false,\"result\":\"%s from %s\"}' \"$first\" \"$DOTORI_MCP_TOKEN\";;\nesac\n",
    )
    .expect("written");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("runnable");

    struct Fixed;
    impl McpServer for Fixed {
        fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>> {
            Box::pin(async { Ok(address()) })
        }
    }
    let runner = CliRunner {
        agent: CodingAgent::ClaudeCode,
        program: script,
        model: None,
        account: None,
        folder: folder.join("work"),
        mcp: Some(Arc::new(Fixed)),
        limit: Duration::from_secs(10),
        hidden_env: Vec::new(),
    };
    let spec = |title: &str| SubSessionSpec {
        title: String::from(title),
        brief: String::from("Do it."),
        folder: None,
        provider: None,
        pc: None,
    };
    let done = runner.run(spec("hi")).await;
    assert!(
        matches!(&done, SubSessionOutcome::Finished(text) if text == "# hi from secret"),
        "{done:?}"
    );
    let failed = runner.run(spec("fail")).await;
    assert!(
        matches!(&failed, SubSessionOutcome::Failed(text) if text.contains("broken")),
        "{failed:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[tokio::test]
async fn a_job_about_a_folder_starts_the_agent_there_and_a_refused_one_starts_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("dotori-cli-folder-{}", std::process::id()));
    let project = folder.join("project");
    let work = folder.join("dotori").join("work");
    std::fs::create_dir_all(&project).expect("made");
    let script = folder.join("fake-claude");
    std::fs::write(
        &script,
        "#!/bin/sh\nprintf '{\"is_error\":false,\"result\":\"%s\"}' \"$(pwd)\"\n",
    )
    .expect("written");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("runnable");
    let runner = CliRunner {
        agent: CodingAgent::ClaudeCode,
        program: script,
        model: None,
        account: None,
        folder: work.clone(),
        mcp: None,
        limit: Duration::from_secs(10),
        hidden_env: Vec::new(),
    };
    let spec = |at: Option<&Path>| SubSessionSpec {
        title: String::from("t"),
        brief: String::from("b"),
        folder: at.map(|at| at.display().to_string()),
        provider: None,
        pc: None,
    };

    let there = runner.run(spec(Some(&project))).await;
    let here = runner.run(spec(None)).await;
    let dotori = runner.run(spec(Some(&folder.join("dotori")))).await;

    let canonical = |path: &Path| path.canonicalize().expect("exists").display().to_string();
    assert!(
        matches!(&there, SubSessionOutcome::Finished(text) if *text == canonical(&project)),
        "{there:?}"
    );
    assert!(
        matches!(&here, SubSessionOutcome::Finished(text) if *text == canonical(&work)),
        "{here:?}"
    );
    assert!(
        matches!(&dotori, SubSessionOutcome::Failed(text) if text.contains("not a folder a sub-session may work in")),
        "{dotori:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_run_past_its_limit_ends_with_everything_it_started() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("dotori-cli-limit-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("slow");
    let marker = folder.join("child.pid");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nsleep 30 &\necho $! > {}\nwait\n",
            marker.display()
        ),
    )
    .expect("written");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("runnable");
    let runner = CliRunner {
        agent: CodingAgent::ClaudeCode,
        program: script,
        model: None,
        account: None,
        folder: folder.join("work"),
        mcp: None,
        limit: Duration::from_secs(1),
        hidden_env: Vec::new(),
    };
    let outcome = runner
        .run(SubSessionSpec {
            title: String::from("slow"),
            brief: String::from("Wait."),
            folder: None,
            provider: None,
            pc: None,
        })
        .await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(text) if text.contains("did not finish")),
        "{outcome:?}"
    );
    let child = std::fs::read_to_string(&marker).expect("the child started");
    std::thread::sleep(Duration::from_millis(200));
    let state = std::fs::read_to_string(format!("/proc/{}/stat", child.trim())).unwrap_or_default();
    let running = state
        .rsplit_once(')')
        .is_some_and(|(_, rest)| !rest.trim_start().starts_with(['Z', 'X']));
    assert!(!running, "the child of the agent was left running: {state}");
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[tokio::test]
async fn opencode_and_pi_give_their_last_text() {
    use std::os::unix::fs::PermissionsExt;
    let folder = std::env::temp_dir().join(format!("dotori-cli-text-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-agent");
    std::fs::write(&script, "#!/bin/sh\ncat >/dev/null\nprintf '  done  \\n'\n").expect("written");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("runnable");
    for agent in [CodingAgent::OpenCode, CodingAgent::Pi] {
        let runner = CliRunner {
            agent,
            program: script.clone(),
            model: None,
            account: None,
            folder: folder.clone(),
            mcp: None,
            limit: Duration::from_secs(10),
            hidden_env: Vec::new(),
        };
        let outcome = runner
            .run(SubSessionSpec {
                title: String::from("t"),
                brief: String::from("b"),
                folder: None,
                provider: None,
                pc: None,
            })
            .await;
        assert!(
            matches!(&outcome, SubSessionOutcome::Finished(text) if text == "done"),
            "{agent:?}: {outcome:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn a_server_that_is_down_fails_the_run_before_it_starts() {
    struct Down;
    impl McpServer for Down {
        fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>> {
            Box::pin(async { Err(String::from("it crashed")) })
        }
    }
    let runner = CliRunner {
        agent: CodingAgent::Codex,
        program: PathBuf::from("no-such-program"),
        model: None,
        account: None,
        folder: std::env::temp_dir().join("dotori-cli-down"),
        mcp: Some(Arc::new(Down)),
        limit: Duration::from_secs(1),
        hidden_env: Vec::new(),
    };
    let outcome = runner
        .run(SubSessionSpec {
            title: String::from("t"),
            brief: String::from("b"),
            folder: None,
            provider: None,
            pc: None,
        })
        .await;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(text) if text.contains("it crashed")),
        "{outcome:?}"
    );
}
