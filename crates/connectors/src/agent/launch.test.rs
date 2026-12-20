use dotori_secret::Secret;
use serde_json::Value;

use super::*;

const SYSTEM: &str = "Be a sub-session.";

fn address() -> McpAddress {
    McpAddress {
        url: String::from("http://127.0.0.1:4000/mcp"),
        token: Secret::new(String::from("secret")),
    }
}

#[test]
fn claude_runs_in_auto_mode_over_stream_json_with_the_server_and_no_token_on_the_command_line() {
    let arguments = work_arguments(CodingAgent::ClaudeCode, SYSTEM, Some(&address()), None);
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
    let arguments = work_arguments(
        CodingAgent::Codex,
        SYSTEM,
        Some(&address()),
        Some("chosen-model"),
    );
    assert_eq!(arguments, ["app-server"]);
}

#[test]
fn no_server_means_no_server_arguments() {
    let claude = work_arguments(CodingAgent::ClaudeCode, SYSTEM, None, None);
    assert!(!claude.contains(&String::from("--mcp-config")));
}

#[test]
fn opencode_speaks_the_agent_client_protocol() {
    let arguments = work_arguments(
        CodingAgent::OpenCode,
        SYSTEM,
        Some(&address()),
        Some("chosen-model"),
    );
    assert_eq!(arguments, ["acp"]);
}

#[test]
fn gemini_speaks_the_agent_client_protocol_with_its_model_on_the_command_line() {
    let chosen = work_arguments(
        CodingAgent::Gemini,
        SYSTEM,
        Some(&address()),
        Some("chosen-model"),
    );
    assert_eq!(chosen, ["--acp", "--model", "chosen-model"]);
    let default = work_arguments(CodingAgent::Gemini, SYSTEM, None, None);
    assert_eq!(default, ["--acp"]);
}

#[test]
fn antigravity_speaks_the_agent_client_protocol() {
    let arguments = work_arguments(
        CodingAgent::Antigravity,
        SYSTEM,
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
    let arguments = work_arguments(CodingAgent::Pi, SYSTEM, None, None);
    assert!(arguments.contains(&String::from("--print")));
    assert!(arguments.contains(&String::from("--no-session")));
    assert!(arguments.contains(&String::from("--no-approve")));
    let at = arguments
        .iter()
        .position(|argument| argument == "--append-system-prompt")
        .expect("the instructions");
    assert_eq!(arguments[at + 1], SYSTEM);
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
        let with = work_arguments(agent, SYSTEM, None, Some("chosen-model"));
        let at = with
            .iter()
            .position(|argument| argument == "--model")
            .expect("a model");
        assert_eq!(with[at + 1], "chosen-model");
        let without = work_arguments(agent, SYSTEM, None, None);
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

#[test]
fn claude_chats_with_dotoris_instructions_and_only_dotoris_tools() {
    let arguments =
        chat_arguments(CodingAgent::ClaudeCode, SYSTEM, Some("chosen-model")).expect("chats");
    let at = |flag: &str| {
        let at = arguments
            .iter()
            .position(|argument| argument == flag)
            .unwrap_or_else(|| panic!("no {flag}"));
        arguments[at + 1].as_str()
    };
    assert_eq!(at("--system-prompt"), SYSTEM);
    assert_eq!(at("--tools"), "");
    assert_eq!(at("--setting-sources"), "");
    assert_eq!(at("--allowedTools"), "mcp__dotori__*");
    assert_eq!(at("--model"), "chosen-model");
    let config: Value = serde_json::from_str(at("--mcp-config")).expect("json");
    assert_eq!(config["mcpServers"]["dotori"]["type"], "sdk");
    assert!(arguments.contains(&String::from("--strict-mcp-config")));
    assert!(!arguments.contains(&String::from("--append-system-prompt")));
}

#[test]
fn only_agents_that_may_chat_get_chat_arguments() {
    assert_eq!(
        chat_arguments(CodingAgent::Codex, SYSTEM, Some("m")),
        Some(vec![String::from("app-server")])
    );
    assert_eq!(
        chat_arguments(CodingAgent::Gemini, SYSTEM, Some("m")),
        Some(vec![
            String::from("--acp"),
            String::from("--model"),
            String::from("m")
        ])
    );
    for agent in [
        CodingAgent::OpenCode,
        CodingAgent::Pi,
        CodingAgent::Antigravity,
    ] {
        assert_eq!(chat_arguments(agent, SYSTEM, None), None, "{agent:?}");
        assert!(!agent.chats());
    }
}

#[test]
fn gemini_reads_dotoris_instructions_and_allows_only_dotoris_tools() {
    let folder = std::env::temp_dir().join(format!("dotori-gemini-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let env = gemini_chat_files(&folder, SYSTEM, &["say", "read_file"]).expect("written");
    let path = |name: &str| {
        env.iter()
            .find(|(variable, _)| *variable == name)
            .map(|(_, path)| PathBuf::from(path))
            .unwrap_or_else(|| panic!("no {name}"))
    };
    let system = std::fs::read_to_string(path("GEMINI_SYSTEM_MD")).expect("read");
    assert_eq!(system, SYSTEM);
    let settings: Value = serde_json::from_str(
        &std::fs::read_to_string(path("GEMINI_CLI_SYSTEM_SETTINGS_PATH")).expect("read"),
    )
    .expect("json");
    assert_eq!(
        settings["tools"]["core"],
        serde_json::json!(["mcp_dotori_say", "mcp_dotori_read_file"])
    );
    let _ = std::fs::remove_dir_all(&folder);
}
