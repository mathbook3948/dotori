use dotori_secret::Secret;
use serde_json::Value;

use super::*;

const SYSTEM: &str = "Be a sub-session.";
const LINES: &str = "Say \"100%\" & %PATH%.\nThen ^stop.";
const GEMINI_SETTINGS: &str = ".gemini/settings.json";

fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
        tools: vec![String::from("read_page")],
    }
}

#[test]
fn claude_runs_in_auto_mode_over_stream_json_with_the_server_and_no_token_on_the_command_line() {
    let arguments = work_arguments(
        CodingAgent::ClaudeCode,
        Some(&address()),
        None,
        None,
        false,
        Path::new("/out"),
    );
    let at = |flag: &str| arguments.iter().position(|argument| argument == flag);
    let mode = at("--permission-mode").expect("a mode");
    assert_eq!(arguments[mode + 1], "auto");
    assert!(
        at("--include-partial-messages").is_some(),
        "Claude Code tells of an answer as it comes, so a long one is not taken for silence"
    );
    let prompts = at("--permission-prompt-tool").expect("permission prompts");
    assert_eq!(arguments[prompts + 1], "stdio");
    assert!(arguments.contains(&String::from("--add-dir=/out")));
    let input = at("--input-format").expect("an input format");
    assert_eq!(arguments[input + 1], "stream-json");
    let allowed = at("--allowedTools").expect("allowed tools");
    assert_eq!(arguments[allowed + 1], "mcp__dotori__*");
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
    assert!(
        config["mcpServers"]["dotori"]["timeout"]
            .as_u64()
            .expect("a timeout")
            > 60_000
    );
    assert!(!arguments.iter().any(|argument| argument.contains("secret")));
    assert!(
        !arguments
            .iter()
            .any(|argument| argument.starts_with("--resume"))
    );
}

#[test]
fn claude_passes_resume_when_continuing_a_session() {
    let arguments = work_arguments(
        CodingAgent::ClaudeCode,
        None,
        None,
        Some("sess-123"),
        false,
        Path::new("/out"),
    );
    assert!(
        arguments
            .iter()
            .any(|argument| argument == "--resume=sess-123")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn claude_waits_for_dotoris_tools_and_a_job_s_long_commands() {
    let folder = chat_folder("waits");
    std::fs::create_dir_all(&folder).expect("made");
    let script = folder.join("fake-claude");
    dotori_testing::program(
        &script,
        "#!/bin/sh\nprintf '%s %s' \"$CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS\" \"$BASH_MAX_TIMEOUT_MS\"\n",
    );
    let said = |agent: CodingAgent, env: Vec<(&'static str, OsString)>| {
        let launch = Launch {
            agent,
            program: &script,
            folder: &folder,
            account: None,
            sandbox: None,
            hidden_env: &[],
            mcp: None,
            instructions: None,
            arguments: Vec::new(),
            env,
        };
        async move {
            let mut running = launch.start().await.expect("started");
            let (mut reader, _writer) = running.talk().expect("an output");
            let mut said = String::new();
            reader.read_to_string(&mut said).await.expect("text");
            said
        }
    };
    let job = |agent: CodingAgent| {
        let place = Place {
            folder: &folder,
            made: false,
            mcp: None,
        };
        work_settings(agent, &place, None).expect("set up").env
    };
    assert_eq!(
        said(CodingAgent::ClaudeCode, job(CodingAgent::ClaudeCode)).await,
        "0 86400000"
    );
    assert_eq!(said(CodingAgent::ClaudeCode, Vec::new()).await, "0 ");
    assert_eq!(said(CodingAgent::Pi, job(CodingAgent::Pi)).await, " ");
}

#[test]
fn codex_serves_its_app_server_protocol() {
    let arguments = work_arguments(
        CodingAgent::Codex,
        Some(&address()),
        Some("chosen-model"),
        None,
        false,
        Path::new("/out"),
    );
    assert_eq!(arguments, ["app-server"]);
}

#[test]
fn no_server_means_no_server_arguments() {
    let claude = work_arguments(
        CodingAgent::ClaudeCode,
        None,
        None,
        None,
        false,
        Path::new("/out"),
    );
    assert!(!claude.contains(&String::from("--mcp-config")));
    assert!(!claude.contains(&String::from("--allowedTools")));
}

#[test]
fn opencode_speaks_the_agent_client_protocol() {
    let arguments = work_arguments(
        CodingAgent::OpenCode,
        Some(&address()),
        Some("chosen-model"),
        None,
        false,
        Path::new("/out"),
    );
    assert_eq!(arguments, ["acp"]);
}

#[test]
fn gemini_speaks_the_agent_client_protocol_with_its_model_on_the_command_line() {
    let chosen = work_arguments(
        CodingAgent::Gemini,
        Some(&address()),
        Some("chosen-model"),
        None,
        false,
        Path::new("/out"),
    );
    assert_eq!(
        chosen,
        [
            "--acp",
            "--approval-mode",
            "auto_edit",
            "--include-directories=/out",
            "--model",
            "chosen-model",
        ]
    );
    let default = work_arguments(
        CodingAgent::Gemini,
        None,
        None,
        None,
        false,
        Path::new("/out"),
    );
    assert_eq!(
        default,
        [
            "--acp",
            "--approval-mode",
            "auto_edit",
            "--include-directories=/out",
        ]
    );
}

#[test]
fn antigravity_speaks_the_agent_client_protocol() {
    let arguments = work_arguments(
        CodingAgent::Antigravity,
        Some(&address()),
        Some("chosen-model"),
        None,
        false,
        Path::new("/out"),
    );
    assert_eq!(arguments, ["acp", "--add-dir=/out"]);
}

#[test]
fn skip_permissions_switches_each_agent_to_its_non_interactive_approval_flag() {
    let claude = work_arguments(
        CodingAgent::ClaudeCode,
        None,
        None,
        None,
        true,
        Path::new("/out"),
    );
    assert!(claude.contains(&String::from("--dangerously-skip-permissions")));
    assert!(!claude.contains(&String::from("--permission-mode")));

    let antigravity = work_arguments(
        CodingAgent::Antigravity,
        None,
        None,
        None,
        true,
        Path::new("/out"),
    );
    assert_eq!(
        antigravity,
        ["acp", "--add-dir=/out", "--dangerously-skip-permissions"]
    );

    let gemini = work_arguments(
        CodingAgent::Gemini,
        None,
        None,
        None,
        true,
        Path::new("/out"),
    );
    assert_eq!(
        gemini,
        [
            "--acp",
            "--approval-mode",
            "yolo",
            "--include-directories=/out",
        ]
    );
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
fn pi_serves_its_rpc_mode() {
    let arguments = work_arguments(CodingAgent::Pi, None, None, None, false, Path::new("/out"));
    assert_eq!(arguments[..2], ["--mode", "rpc"]);
    assert!(arguments.contains(&String::from("--no-session")));
    assert!(arguments.contains(&String::from("--no-approve")));
}

#[cfg(unix)]
#[tokio::test]
async fn an_agent_reads_a_job_s_instructions_from_a_file_that_goes_with_it() {
    let folder = dotori_testing::folder("instructions");
    let script = folder.join("fake-agent");
    dotori_testing::program(
        &script,
        "#!/bin/sh\n[ $# = 0 ] && exit\necho \"$1\"; echo \"$2\"; cat \"$2\"\n",
    );
    for (agent, flag) in [
        (CodingAgent::ClaudeCode, Some("--append-system-prompt-file")),
        (CodingAgent::Pi, Some("--append-system-prompt")),
        (CodingAgent::Codex, None),
        (CodingAgent::OpenCode, None),
        (CodingAgent::Gemini, None),
        (CodingAgent::Antigravity, None),
    ] {
        let launch = Launch {
            agent,
            program: &script,
            folder: &folder,
            account: None,
            sandbox: None,
            hidden_env: &[],
            mcp: None,
            instructions: Some(LINES),
            arguments: Vec::new(),
            env: Vec::new(),
        };
        let mut running = launch.start().await.expect("started");
        let (mut reader, _writer) = running.talk().expect("an output");
        let mut said = String::new();
        reader.read_to_string(&mut said).await.expect("text");
        let Some(flag) = flag else {
            assert_eq!(said, "", "{agent:?} is told over its protocol");
            continue;
        };
        let mut parts = said.splitn(3, '\n');
        assert_eq!(parts.next(), Some(flag));
        let file = PathBuf::from(parts.next().expect("a file"));
        assert_eq!(parts.next(), Some(LINES));
        drop(running);
        assert!(!file.exists(), "{}", file.display());
    }
}

#[cfg(windows)]
#[tokio::test]
async fn every_agent_npm_installed_as_a_cmd_file_starts_with_all_it_is_given() {
    let folder = dotori_testing::folder("cmd shim");
    let shim = folder.join("agent.cmd");
    dotori_testing::npm_shim(
        &shim,
        r#"
const fs = require("node:fs");
const given = process.argv.slice(2);
const at = given.findIndex((one) => /^--(append-)?system-prompt(-file)?$/.test(one));
const file = at < 0 ? process.env.GEMINI_SYSTEM_MD : given[at + 1];
const read = file ? fs.readFileSync(file, "utf8") : null;
process.stdout.write(JSON.stringify({ given, read }));
"#,
    );
    let model = r#"a "b" %PATH% 100% & c | d > e ^f \"#;
    let outbox = folder.join("out %TEMP%");
    let mut starts = Vec::new();
    for agent in [
        CodingAgent::ClaudeCode,
        CodingAgent::Codex,
        CodingAgent::OpenCode,
        CodingAgent::Pi,
        CodingAgent::Gemini,
        CodingAgent::Antigravity,
    ] {
        let address = address();
        let arguments = work_arguments(agent, Some(&address), Some(model), None, false, &outbox);
        let read = instructions_flag(agent).map(|_| LINES);
        starts.push((agent, Some(LINES), arguments, Vec::new(), read, None));
        if agent.chats() {
            let chat = chat_start(
                agent,
                &folder.join("chat"),
                LINES,
                &["say"],
                Some(&address),
                Some(model),
            )
            .expect("chats");
            let read = (agent != CodingAgent::Codex).then_some(LINES);
            starts.push((agent, None, chat.arguments, chat.env, read, chat.files));
        }
    }
    for (agent, instructions, arguments, env, read, _files) in starts {
        let expected = arguments.clone();
        let launch = Launch {
            agent,
            program: &shim,
            folder: &folder,
            account: None,
            sandbox: None,
            hidden_env: &[],
            mcp: None,
            instructions,
            arguments,
            env,
        };
        let mut running = launch.start().await.expect("started");
        let (mut reader, _writer) = running.talk().expect("an output");
        let mut said = String::new();
        reader.read_to_string(&mut said).await.expect("text");
        let said: Value = match serde_json::from_str(&said) {
            Ok(said) => said,
            Err(error) => panic!("{agent:?}: {}", running.failed(error.to_string()).await),
        };
        let given: Vec<String> = serde_json::from_value(said["given"].clone()).expect("texts");
        assert_eq!(given[..expected.len()], expected, "{agent:?}");
        assert_eq!(said["read"].as_str(), read, "{agent:?}");
    }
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
        let with = work_arguments(
            agent,
            None,
            Some("chosen-model"),
            None,
            false,
            Path::new("/out"),
        );
        let at = with
            .iter()
            .position(|argument| argument == "--model")
            .expect("a model");
        assert_eq!(with[at + 1], "chosen-model");
        let without = work_arguments(agent, None, None, None, false, Path::new("/out"));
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

fn chat_folder(name: &str) -> PathBuf {
    dotori_testing::place(&format!("chat-{name}")).join("chat")
}

fn variable(start: &ChatStart, name: &str) -> OsString {
    start
        .env
        .iter()
        .find(|(variable, _)| *variable == name)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn claude_chats_with_dotoris_instructions_from_a_file_and_only_dotoris_tools() {
    let folder = chat_folder("claude");
    let start = chat_start(
        CodingAgent::ClaudeCode,
        &folder,
        SYSTEM,
        &["say"],
        None,
        Some("chosen-model"),
    )
    .expect("chats");
    let arguments = &start.arguments;
    let at = |flag: &str| {
        let at = arguments
            .iter()
            .position(|argument| argument == flag)
            .unwrap_or_else(|| panic!("no {flag}"));
        arguments[at + 1].as_str()
    };
    assert_eq!(
        std::fs::read_to_string(at("--system-prompt-file")).expect("read"),
        SYSTEM
    );
    assert!(
        arguments.iter().all(|argument| !argument.contains(SYSTEM)),
        "{arguments:?}"
    );
    assert_eq!(at("--tools"), "");
    assert_eq!(at("--setting-sources"), "");
    assert_eq!(at("--allowedTools"), "mcp__dotori__*");
    assert_eq!(at("--model"), "chosen-model");
    let config: Value = serde_json::from_str(at("--mcp-config")).expect("json");
    assert_eq!(config["mcpServers"]["dotori"]["type"], "sdk");
    assert!(arguments.contains(&String::from("--strict-mcp-config")));
    assert!(!arguments.contains(&String::from("--system-prompt")));
}

#[test]
fn only_agents_that_may_chat_start_to_chat() {
    let folder = chat_folder("agents");
    let codex =
        chat_start(CodingAgent::Codex, &folder, SYSTEM, &[], None, Some("m")).expect("chats");
    assert_eq!(codex.arguments, vec![String::from("app-server")]);
    assert!(codex.env.is_empty());
    assert!(
        chat_start(CodingAgent::Gemini, &folder, SYSTEM, &[], None, None).is_err(),
        "Gemini needs dotori's tools over HTTP"
    );
    for agent in [
        CodingAgent::OpenCode,
        CodingAgent::Pi,
        CodingAgent::Antigravity,
    ] {
        assert!(chat_start(agent, &folder, SYSTEM, &[], None, None).is_err());
        assert!(!agent.chats());
    }
}

#[test]
fn gemini_reads_dotoris_instructions_trusts_only_dotoris_tools_and_waits_for_them() {
    let folder = chat_folder("gemini");
    let start = chat_start(
        CodingAgent::Gemini,
        &folder,
        SYSTEM,
        &["say", "read_file"],
        Some(&address()),
        Some("m"),
    )
    .expect("chats");
    assert_eq!(
        start.arguments,
        vec![
            String::from("--acp"),
            String::from("--model"),
            String::from("m")
        ]
    );
    let system = std::fs::read_to_string(variable(&start, "GEMINI_SYSTEM_MD")).expect("read");
    assert_eq!(system, SYSTEM);
    let written = std::fs::read_to_string(start.folder.join(GEMINI_SETTINGS)).expect("read");
    assert_eq!(
        variable(&start, "GEMINI_CLI_TRUST_WORKSPACE"),
        "true",
        "Gemini CLI reads no settings of a folder it does not trust, and would use its own tools"
    );
    assert!(!written.contains("secret"), "{written}");
    let settings: Value = serde_json::from_str(&written).expect("json");
    assert_eq!(
        settings["tools"]["core"],
        serde_json::json!(["mcp_dotori_say", "mcp_dotori_read_file"])
    );
    let server = &settings["mcpServers"]["dotori"];
    assert_eq!(server["httpUrl"], "http://127.0.0.1:4000/mcp");
    assert_eq!(
        server["headers"]["Authorization"],
        "Bearer ${DOTORI_MCP_TOKEN}"
    );
    assert_eq!(server["trust"], true);
    assert!(server["timeout"].as_u64().expect("a timeout") >= 60 * 60 * 1000);
    assert!(server["timeout"].as_u64().expect("a timeout") < 1 << 31);
    assert_eq!(variable(&start, TOKEN_VARIABLE), "secret");
}

#[test]
fn sessions_opened_together_each_read_their_own_files_which_go_with_them() {
    let folder = chat_folder("together");
    let other = McpAddress {
        url: String::from("http://127.0.0.1:5000/mcp"),
        token: Secret::new(String::from("other")),
        tools: Vec::new(),
    };
    let chat = chat_start(
        CodingAgent::Gemini,
        &folder,
        SYSTEM,
        &["say"],
        Some(&address()),
        None,
    )
    .expect("chats");
    let summary = chat_start(
        CodingAgent::Gemini,
        &folder,
        "Summarize.",
        &[],
        Some(&other),
        None,
    )
    .expect("chats");
    let read = |start: &ChatStart, name: &str| {
        std::fs::read_to_string(variable(start, name)).expect("read")
    };
    assert_eq!(read(&chat, "GEMINI_SYSTEM_MD"), SYSTEM);
    assert_eq!(read(&summary, "GEMINI_SYSTEM_MD"), "Summarize.");
    let settings = |start: &ChatStart| {
        std::fs::read_to_string(start.folder.join(GEMINI_SETTINGS)).expect("read")
    };
    assert!(settings(&chat).contains("127.0.0.1:4000"));
    assert!(settings(&summary).contains("127.0.0.1:5000"));
    let system = PathBuf::from(variable(&chat, "GEMINI_SYSTEM_MD"));
    drop(chat);
    assert!(!system.exists());
    assert_eq!(read(&summary, "GEMINI_SYSTEM_MD"), "Summarize.");
    drop(summary);
    assert_eq!(
        std::fs::read_dir(&folder).expect("listed").count(),
        0,
        "nothing of the sessions is left"
    );
}

#[cfg(unix)]
#[test]
fn only_the_owner_reads_the_chat_files() {
    use std::os::unix::fs::PermissionsExt;
    let folder = chat_folder("private");
    std::fs::create_dir_all(&folder).expect("made");
    let start = chat_start(
        CodingAgent::Gemini,
        &folder,
        SYSTEM,
        &["say"],
        Some(&address()),
        None,
    )
    .expect("chats");
    let mode = |path: &Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
    let system = PathBuf::from(variable(&start, "GEMINI_SYSTEM_MD"));
    let own = system.parent().expect("its folder");
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(own), 0o700);
    assert_eq!(mode(&system), 0o600);
    assert_eq!(mode(&start.folder.join(GEMINI_SETTINGS)), 0o600);
}

#[test]
fn a_session_sweeps_away_what_sessions_that_never_ended_left_and_spares_live_ones() {
    let folder = chat_folder("swept");
    let live =
        chat_start(CodingAgent::ClaudeCode, &folder, SYSTEM, &[], None, None).expect("chats");
    let crashed = folder.join("0198crashed");
    std::fs::create_dir_all(&crashed).expect("made");
    std::fs::write(crashed.join("system.md"), SYSTEM).expect("written");
    std::fs::write(folder.join(format!("0198crashed{LOCK}")), "").expect("written");
    let unlocked = folder.join("0198unlocked");
    std::fs::create_dir_all(&unlocked).expect("made");
    let held = folder.join("0198held");
    std::fs::create_dir_all(&held).expect("made");
    let holder = std::fs::File::create(folder.join(format!("0198held{LOCK}"))).expect("made");
    holder.lock().expect("locked");

    let next =
        chat_start(CodingAgent::ClaudeCode, &folder, SYSTEM, &[], None, None).expect("chats");

    assert!(!crashed.exists(), "a folder whose lock nobody holds goes");
    assert!(!folder.join(format!("0198crashed{LOCK}")).exists());
    assert!(!unlocked.exists(), "a folder with no lock goes");
    let file = |start: &ChatStart| {
        let at = start
            .arguments
            .iter()
            .position(|argument| argument == "--system-prompt-file")
            .expect("a file");
        PathBuf::from(&start.arguments[at + 1])
    };
    assert!(held.exists(), "a folder whose lock is held stays");
    assert!(file(&live).exists(), "a live session keeps its files");
    assert!(file(&next).exists());
    drop(live);
    drop(next);
    drop(holder);
    std::fs::remove_dir(&held).expect("removed");
    std::fs::remove_file(folder.join(format!("0198held{LOCK}"))).expect("removed");
    assert_eq!(
        std::fs::read_dir(&folder).expect("listed").count(),
        0,
        "sessions that end take their locks with them"
    );
}
