#[cfg(unix)]
use std::path::Path;

use dotori_reach::Private;
#[cfg(unix)]
use dotori_secret::Secret;
#[cfg(unix)]
use serde_json::Value;

use super::super::AllowAll;
use super::*;
use crate::agent::McpAddress;

#[cfg(unix)]
fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
    }
}

#[cfg(unix)]
fn pi_says(text: &str) -> String {
    format!(
        "echo '{{\"type\":\"message_end\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}'\n\
         echo '{{\"type\":\"agent_settled\"}}'\n"
    )
}

#[cfg(unix)]
#[tokio::test]
async fn a_run_returns_the_agent_answer_and_its_failures() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-pi");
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
        silence: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };
    let spec = |title: &str| SubSessionSpec {
        title: String::from(title),
        brief: String::from("Do it."),
        folder: None,
        provider: None,
        pc: None,
        ..SubSessionSpec::default()
    };
    let done = runner.run(spec("hi")).await.outcome;
    assert!(
        matches!(&done, SubSessionOutcome::Finished(text) if text == "hi from secret"),
        "{done:?}"
    );
    let failed = runner.run(spec("fail")).await.outcome;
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
    let script = folder.join("fake-pi");
    dotori_testing::program(
        &script,
        "#!/bin/sh\nread first\nprintf '{\"type\":\"result\",\"session_id\":\"sess-1\",\"is_error\":false,\"result\":\"%s\"}\\n' \"$(pwd)\"\ncat >/dev/null\n",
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
        silence: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };
    let spec = |at: Option<&Path>| SubSessionSpec {
        title: String::from("t"),
        brief: String::from("b"),
        folder: at.map(|at| at.display().to_string()),
        provider: None,
        pc: None,
        ..SubSessionSpec::default()
    };

    let there = runner.run(spec(Some(&project))).await;
    let here = runner.run(spec(None)).await;
    let dotori = runner.run(spec(Some(&folder.join("dotori")))).await;

    let canonical = |path: &Path| path.canonicalize().expect("exists").display().to_string();
    assert!(
        matches!(&there.outcome, SubSessionOutcome::Finished(text) if *text == canonical(&project)),
        "{there:?}"
    );
    assert_eq!(
        there.session.as_deref(),
        Some("sess-1"),
        "a job with a real folder keeps its resumable session id"
    );
    assert!(
        matches!(&here.outcome, SubSessionOutcome::Finished(text)
            if !text.starts_with(&canonical(&folder)) && text.contains("dotori-sub-session")),
        "a job naming no folder works outside dotori's folder: {here:?}"
    );
    assert_eq!(
        here.session, None,
        "a job in a temporary folder drops its session id because the folder is removed"
    );
    assert!(
        matches!(&dotori.outcome, SubSessionOutcome::Failed(text) if text.contains("not a folder a sub-session may work in")),
        "{dotori:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_stuck_agent_ends_with_everything_it_started() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-stuck-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("slow");
    let marker = folder.join("child.pid");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\nsleep 30 >/dev/null 2>&1 &\necho $! > {}\nread prompt\nread abort\n",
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
        silence: Duration::from_secs(1),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };
    let outcome = runner
        .run(SubSessionSpec {
            title: String::from("slow"),
            brief: String::from("Wait."),
            folder: None,
            provider: None,
            pc: None,
            ..SubSessionSpec::default()
        })
        .await
        .outcome;
    assert!(
        matches!(&outcome, SubSessionOutcome::Failed(text) if text.contains("got stuck")),
        "{outcome:?}"
    );
    let child = std::fs::read_to_string(&marker).expect("the child started");
    let left = dotori_testing::left_running(child.trim());
    assert_eq!(left, None, "the child of the agent was left running");
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[tokio::test]
async fn pi_gives_its_last_text() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-text-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-agent");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\nread prompt\n{}cat >/dev/null\n",
            pi_says("  done  ")
        ),
    );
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
            silence: Duration::from_secs(10),
            hidden_env: Vec::new(),
            approver: Arc::new(AllowAll),
            steps: Arc::new(()),
            skip_permissions: false,
        };
        let outcome = runner
            .run(SubSessionSpec {
                title: String::from("t"),
                brief: String::from("b"),
                folder: None,
                provider: None,
                pc: None,
                ..SubSessionSpec::default()
            })
            .await
            .outcome;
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
        silence: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };
    let outcome = runner
        .run(SubSessionSpec {
            title: String::from("t"),
            brief: String::from("b"),
            folder: None,
            provider: None,
            pc: None,
            ..SubSessionSpec::default()
        })
        .await
        .outcome;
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
        silence: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };
    let outcome = runner
        .run(SubSessionSpec {
            title: String::from("t"),
            brief: String::from("b"),
            folder: None,
            provider: None,
            pc: None,
            ..SubSessionSpec::default()
        })
        .await
        .outcome;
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
        silence: Duration::from_secs(1),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };
    let outcome = runner
        .run(SubSessionSpec {
            title: String::from("t"),
            brief: String::from("b"),
            folder: None,
            provider: None,
            pc: None,
            ..SubSessionSpec::default()
        })
        .await
        .outcome;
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
    let script = folder.join("fake-pi");
    dotori_testing::program(
        &script,
        &format!(
            "#!/bin/sh\nif cat {} >/dev/null 2>&1; then said=read; else said=hidden; fi\n{}\n",
            vault.display(),
            pi_says("'$said'")
        ),
    );
    let sandbox = Arc::new(crate::sandbox::Sandbox::new(&private));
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
        agent: CodingAgent::Pi,
        program: script,
        model: None,
        account: None,
        private,
        sandbox: Some(sandbox),
        mcp: None,
        silence: Duration::from_secs(20),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };

    let outcome = runner
        .run(SubSessionSpec {
            title: String::from("t"),
            brief: String::from("b"),
            folder: None,
            provider: None,
            pc: None,
            ..SubSessionSpec::default()
        })
        .await
        .outcome;

    assert!(
        matches!(&outcome, SubSessionOutcome::Finished(text) if text == "hidden"),
        "{outcome:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[tokio::test]
async fn files_put_in_the_folder_the_brief_names_come_back_from_a_job_without_a_folder() {
    let folder = std::env::temp_dir().join(format!("dotori-cli-files-{}", std::process::id()));
    let work = folder.join("dotori").join("work");
    std::fs::create_dir_all(&work).expect("made");
    let script = folder.join("fake");
    dotori_testing::program(
        &script,
        "#!/bin/sh\nread first\nat=$(printf '%s' \"$first\" | grep -o '/[^ \\\\\"]*dotori-results-[0-9-]*')\nprintf shot > \"$at/shot.png\"\nprintf left > left.txt\nprintf '{\"type\":\"result\",\"is_error\":false,\"result\":\"done\"}\\n'\ncat >/dev/null\n",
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
        silence: Duration::from_secs(10),
        hidden_env: Vec::new(),
        approver: Arc::new(AllowAll),
        steps: Arc::new(()),
        skip_permissions: false,
    };

    let reply = runner
        .run(SubSessionSpec {
            id: String::from("job-1"),
            title: String::from("t"),
            brief: String::from("b"),
            ..SubSessionSpec::default()
        })
        .await;

    let names: Vec<&str> = reply
        .files
        .kept
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(names, ["shot.png"], "{reply:?}");
    let kept = dotori_document::received::path(&work, "job-1", "shot.png").expect("a place");
    assert_eq!(std::fs::read(kept).expect("read"), b"shot");
    let _ = std::fs::remove_dir_all(&folder);
}
