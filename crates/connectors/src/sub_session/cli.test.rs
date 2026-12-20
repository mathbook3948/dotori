use dotori_reach::Private;
use serde_json::Value;

use super::super::AllowAll;
use super::*;
use crate::sandbox::Sandbox;

fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
    }
}

#[test]
fn claude_runs_in_auto_mode_over_stream_json_with_the_server_and_no_token_on_the_command_line() {
    let arguments = arguments(CodingAgent::ClaudeCode, Some(&address()), None);
    let at = |flag: &str| arguments.iter().position(|argument| argument == flag);
    let mode = at("--permission-mode").expect("a mode");
    assert_eq!(arguments[mode + 1], "auto");
    let prompts = at("--permission-prompt-tool").expect("permission prompts");
    assert_eq!(arguments[prompts + 1], "stdio");
    let input = at("--input-format").expect("an input format");
    assert_eq!(arguments[input + 1], "stream-json");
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
fn codex_serves_its_app_server_protocol() {
    let arguments = arguments(CodingAgent::Codex, Some(&address()), Some("chosen-model"));
    assert_eq!(arguments, ["app-server"]);
}

#[test]
fn no_server_means_no_server_arguments() {
    let claude = arguments(CodingAgent::ClaudeCode, None, None);
    assert!(!claude.contains(&String::from("--mcp-config")));
}

#[test]
fn opencode_speaks_the_agent_client_protocol() {
    let arguments = arguments(
        CodingAgent::OpenCode,
        Some(&address()),
        Some("chosen-model"),
    );
    assert_eq!(arguments, ["acp"]);
}

#[test]
fn gemini_speaks_the_agent_client_protocol_with_its_model_on_the_command_line() {
    let chosen = arguments(CodingAgent::Gemini, Some(&address()), Some("chosen-model"));
    assert_eq!(chosen, ["--acp", "--model", "chosen-model"]);
    let default = arguments(CodingAgent::Gemini, None, None);
    assert_eq!(default, ["--acp"]);
}

#[test]
fn antigravity_speaks_the_agent_client_protocol() {
    let arguments = arguments(
        CodingAgent::Antigravity,
        Some(&address()),
        Some("chosen-model"),
    );
    assert_eq!(arguments, ["acp"]);
}

#[test]
fn agents_speaking_the_agent_client_protocol_get_the_server_in_the_session() {
    for agent in [
        CodingAgent::OpenCode,
        CodingAgent::Gemini,
        CodingAgent::Antigravity,
    ] {
        let mut command = Command::new("agent");
        let made = configure_mcp(&mut command, agent, &address()).expect("set up");
        assert!(made.is_none());
        assert_eq!(command.as_std().get_envs().count(), 0, "{agent:?}");
    }
}

#[test]
fn antigravity_has_no_folder_of_its_own_to_point_at() {
    let mut command = Command::new("agent");
    set_account(
        &mut command,
        CodingAgent::Antigravity,
        Some(Path::new("account")),
    );
    assert_eq!(command.as_std().get_envs().count(), 0);
}

#[test]
fn pi_prints_one_shot_with_dotoris_instructions() {
    let arguments = arguments(CodingAgent::Pi, None, None);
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
fn pi_reaches_dotoris_tools_through_a_throwaway_extension() {
    assert!(PI_MCP_EXTENSION.contains("registerMcpServer"));
    assert!(PI_MCP_EXTENSION.contains("DOTORI_MCP_URL"));
    assert!(PI_MCP_EXTENSION.contains("DOTORI_MCP_TOKEN"));
    assert!(!PI_MCP_EXTENSION.contains("127.0.0.1"));
}

#[test]
fn a_model_is_asked_for_when_the_provider_names_one() {
    for agent in [CodingAgent::ClaudeCode, CodingAgent::Pi] {
        let with = arguments(agent, None, Some("chosen-model"));
        let at = with
            .iter()
            .position(|argument| argument == "--model")
            .expect("a model");
        assert_eq!(with[at + 1], "chosen-model");
        let without = arguments(agent, None, None);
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
        (CodingAgent::Gemini, "GEMINI_CLI_HOME"),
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
fn a_long_error_keeps_its_end() {
    let long = format!("{}끝", "가".repeat(3000));
    let shown = tail(&long);
    assert!(shown.ends_with('끝') && shown.len() <= SHOWN_ERROR);
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_returns_the_agent_answer_and_its_failures() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-claude");
    dotori_testing::program(
        &script,
        "#!/bin/sh\nread first\ncase \"$first\" in\n\
         *'# fail'*) echo broken >&2; exit 3;;\n\
         *) printf '{\"type\":\"result\",\"is_error\":false,\"result\":\"hi from %s\"}\\n' \"$DOTORI_MCP_TOKEN\";;\nesac\ncat >/dev/null\n",
    );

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
        private: Private {
            folder: folder.join("dotori"),
            open: folder.join("dotori").join("work"),
        },
        sandbox: None,
        mcp: Some(Arc::new(Fixed)),
        limit: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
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
        matches!(&done, SubSessionOutcome::Finished(text) if text == "hi from secret"),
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
    let folder = std::env::temp_dir().join(format!("dotori-cli-folder-{}", std::process::id()));
    let project = folder.join("project");
    let work = folder.join("dotori").join("work");
    std::fs::create_dir_all(&project).expect("made");
    std::fs::create_dir_all(&work).expect("made");
    let script = folder.join("fake-claude");
    dotori_testing::program(
        &script,
        "#!/bin/sh\nread first\nprintf '{\"type\":\"result\",\"is_error\":false,\"result\":\"%s\"}\\n' \"$(pwd)\"\ncat >/dev/null\n",
    );
    let runner = CliRunner {
        agent: CodingAgent::ClaudeCode,
        program: script,
        model: None,
        account: None,
        private: Private {
            folder: folder.join("dotori"),
            open: work.clone(),
        },
        sandbox: None,
        mcp: None,
        limit: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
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
        matches!(&here, SubSessionOutcome::Finished(text)
            if !text.starts_with(&canonical(&folder)) && text.contains("dotori-sub-session")),
        "a job naming no folder works outside dotori's folder: {here:?}"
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
    let folder = std::env::temp_dir().join(format!("dotori-cli-limit-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("slow");
    let marker = folder.join("child.pid");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\nsleep 30 &\necho $! > {}\nwait\n",
            marker.display()
        ),
    );
    let runner = CliRunner {
        agent: CodingAgent::Pi,
        program: script,
        model: None,
        account: None,
        private: Private {
            folder: folder.join("dotori"),
            open: folder.join("dotori").join("work"),
        },
        sandbox: None,
        mcp: None,
        limit: Duration::from_secs(1),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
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
async fn pi_gives_its_last_text() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-text-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-agent");
    dotori_testing::program(&script, "#!/bin/sh\ncat >/dev/null\nprintf '  done  \\n'\n");
    {
        let runner = CliRunner {
            agent: CodingAgent::Pi,
            program: script.clone(),
            model: None,
            account: None,
            private: Private {
                folder: folder.join("dotori"),
                open: folder.join("dotori").join("work"),
            },
            sandbox: None,
            mcp: None,
            limit: Duration::from_secs(10),
            hidden_env: Vec::new(),
            approver: Arc::new(AllowAll),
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
            "{outcome:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[tokio::test]
async fn opencode_runs_one_session_over_the_agent_client_protocol() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-acp-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-opencode");
    let said = folder.join("said");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\n\
             [ \"$1\" = acp ] || exit 9\n\
             read line; echo \"$line\" >> {said}\n\
             echo '{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"protocolVersion\":1,\"agentCapabilities\":{{\"mcpCapabilities\":{{\"http\":true}}}}}}}}'\n\
             read line; echo \"$line\" >> {said}\n\
             echo '{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"sessionId\":\"s\"}}}}'\n\
             read line; echo \"$line\" >> {said}\n\
             echo '{{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{{\"sessionId\":\"s\",\"update\":{{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{{\"type\":\"text\",\"text\":\"done\"}}}}}}}}'\n\
             echo '{{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{{\"stopReason\":\"end_turn\"}}}}'\n\
             cat > /dev/null\n",
            said = said.display()
        ),
    );
    struct Fixed;
    impl McpServer for Fixed {
        fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>> {
            Box::pin(async { Ok(address()) })
        }
    }
    let runner = CliRunner {
        agent: CodingAgent::OpenCode,
        program: script,
        model: None,
        account: None,
        private: Private {
            folder: folder.join("dotori"),
            open: folder.join("dotori").join("work"),
        },
        sandbox: None,
        mcp: Some(Arc::new(Fixed)),
        limit: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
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
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("done")));
    let said = std::fs::read_to_string(&said).expect("the agent heard dotori");
    let methods: Vec<String> = said
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("json")["method"].to_string())
        .collect();
    assert_eq!(
        methods,
        ["\"initialize\"", "\"session/new\"", "\"session/prompt\""]
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[tokio::test]
async fn codex_runs_one_thread_over_its_app_server() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-codex-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-codex");
    let said = folder.join("said");
    let token = folder.join("token");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\n\
             [ \"$1\" = app-server ] || exit 9\n\
             printf %s \"$DOTORI_MCP_TOKEN\" > {token}\n\
             read line; echo \"$line\" >> {said}\n\
             echo '{{\"id\":1,\"result\":{{}}}}'\n\
             read line; echo \"$line\" >> {said}\n\
             read line; echo \"$line\" >> {said}\n\
             echo '{{\"id\":2,\"result\":{{\"thread\":{{\"id\":\"t\"}}}}}}'\n\
             read line; echo \"$line\" >> {said}\n\
             echo '{{\"id\":3,\"result\":{{\"turn\":{{\"id\":\"u\",\"status\":\"inProgress\"}}}}}}'\n\
             echo '{{\"id\":50,\"method\":\"item/commandExecution/requestApproval\",\"params\":{{\"threadId\":\"t\",\"turnId\":\"u\",\"itemId\":\"c\",\"command\":\"sudo ls\"}}}}'\n\
             read line; echo \"$line\" >> {said}\n\
             echo '{{\"method\":\"item/completed\",\"params\":{{\"threadId\":\"t\",\"turnId\":\"u\",\"item\":{{\"type\":\"agentMessage\",\"id\":\"m\",\"text\":\"done\",\"phase\":\"final_answer\"}}}}}}'\n\
             echo '{{\"method\":\"turn/completed\",\"params\":{{\"threadId\":\"t\",\"turn\":{{\"id\":\"u\",\"status\":\"completed\"}}}}}}'\n\
             cat > /dev/null\n",
            said = said.display(),
            token = token.display(),
        ),
    );
    struct Fixed;
    impl McpServer for Fixed {
        fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>> {
            Box::pin(async { Ok(address()) })
        }
    }
    let runner = CliRunner {
        agent: CodingAgent::Codex,
        program: script,
        model: None,
        account: None,
        private: Private {
            folder: folder.join("dotori"),
            open: folder.join("dotori").join("work"),
        },
        sandbox: None,
        mcp: Some(Arc::new(Fixed)),
        limit: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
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
    assert_eq!(outcome, SubSessionOutcome::Finished(String::from("done")));
    let said = std::fs::read_to_string(&said).expect("the agent heard dotori");
    let methods: Vec<String> = said
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("json")["method"].to_string())
        .collect();
    assert_eq!(
        methods,
        [
            "\"initialize\"",
            "\"initialized\"",
            "\"thread/start\"",
            "\"turn/start\"",
            "null"
        ]
    );
    let answered: Value =
        serde_json::from_str(said.lines().last().expect("answered")).expect("json");
    assert_eq!(answered["result"]["decision"], "accept");
    assert_eq!(std::fs::read_to_string(&token).expect("written"), "secret");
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
        private: Private {
            folder: std::env::temp_dir().join("dotori-cli-down"),
            open: std::env::temp_dir().join("dotori-cli-down").join("work"),
        },
        sandbox: None,
        mcp: Some(Arc::new(Down)),
        limit: Duration::from_secs(1),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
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

#[cfg(unix)]
#[tokio::test]
async fn an_agent_in_the_sandbox_reads_neither_dotori_s_folder_nor_runs_outside_it() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-sandbox-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let private = Private {
        folder: folder.join("dotori"),
        open: folder.join("dotori").join("agents").join("work"),
    };
    let vault = private.folder.join("data").join("vault.key");
    std::fs::create_dir_all(vault.parent().expect("a folder")).expect("made");
    std::fs::create_dir_all(&private.open).expect("made");
    std::fs::write(&vault, "the vault's key").expect("written");
    let script = folder.join("fake-claude");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\nif cat {} >/dev/null 2>&1; then said=read; else said=hidden; fi\n{}\n",
            vault.display(),
            r#"printf '{"is_error":false,"result":"%s"}' "$said""#
        ),
    );
    let sandbox = Arc::new(Sandbox::new(&private));
    match sandbox.ready().await {
        Ok(Some(_)) => {}
        Ok(None) if cfg!(target_os = "macos") || std::env::var_os("CI").is_some() => {
            panic!("no sandbox runs here, so the agent's confinement cannot be checked")
        }
        Ok(None) => {
            eprintln!("skipped: no sandbox runs for this user here");
            let _ = std::fs::remove_dir_all(&folder);
            return;
        }
        Err(blocked) => panic!("{blocked}"),
    }
    let runner = CliRunner {
        agent: CodingAgent::ClaudeCode,
        program: script,
        model: None,
        account: None,
        private,
        sandbox: Some(sandbox),
        mcp: None,
        limit: Duration::from_secs(20),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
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
        matches!(&outcome, SubSessionOutcome::Finished(text) if text == "hidden"),
        "{outcome:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}
