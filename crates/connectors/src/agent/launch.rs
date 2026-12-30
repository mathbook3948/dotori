//! Starting a coding agent's command: its arguments, its account, the way it reaches dotori's
//! tools, and the sandbox it runs in.

use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::io::BufReader;
use tokio::process::Child;
use tokio::process::ChildStdin;
use tokio::process::ChildStdout;
use tokio::process::Command;
use tokio::task::JoinHandle;
use tokio::time;

use super::CodingAgent;
use super::McpAddress;
use super::SERVER;
use crate::process::Tree;
use crate::sandbox::Sandbox;

pub(crate) const TOKEN_VARIABLE: &str = "DOTORI_MCP_TOKEN";
const URL_VARIABLE: &str = "DOTORI_MCP_URL";
const WAIT_VARIABLE: &str = "DOTORI_MCP_WAIT";
pub(crate) const OPEN_CODE_CONFIG: &str = "OPENCODE_CONFIG_CONTENT";
/// How long an agent waits for one of dotori's tools, which can wait for the owner's answer. Every
/// agent that takes a limit is told, as each gives up after minutes by itself.
pub(crate) const TOOL_WAIT: Duration = Duration::from_secs(24 * 60 * 60);
pub(crate) const SHOWN_ERROR: usize = 2000;
const TEXT_FILE_BUSY: i32 = if cfg!(unix) { 26 } else { -1 };
const BUSY_TRIES: u32 = 20;
const BUSY_WAIT: Duration = Duration::from_millis(50);

pub(crate) const PI_MCP_EXTENSION: &str = r#"export default function (pi) {
  const url = process.env.DOTORI_MCP_URL;
  const token = process.env.DOTORI_MCP_TOKEN;
  if (!url || !token) return;
  pi.registerMcpServer("dotori", {
    url,
    headers: { Authorization: `Bearer ${token}` },
    exposure: "direct",
    timeout: Number(process.env.DOTORI_MCP_WAIT),
  });
}
"#;

/// How one coding agent is started.
pub(crate) struct Launch<'a> {
    pub(crate) agent: CodingAgent,
    pub(crate) program: &'a Path,
    pub(crate) folder: &'a Path,
    /// The folder of the account the agent signs in with, if it has one of its own.
    pub(crate) account: Option<&'a Path>,
    /// The sandbox the agent runs in where this PC has one.
    pub(crate) sandbox: Option<&'a Sandbox>,
    /// Environment variables the agent must not see.
    pub(crate) hidden_env: &'a [String],
    pub(crate) mcp: Option<&'a McpAddress>,
    /// What is added to the agent's own instructions, for an agent that reads it from a file. A
    /// `.cmd` file, as npm installs an agent on Windows, takes no argument of more than one line.
    pub(crate) instructions: Option<&'a str>,
    pub(crate) arguments: Vec<String>,
    /// Environment variables the agent is started with, on top of dotori's own.
    pub(crate) env: Vec<(&'static str, OsString)>,
}

impl Launch<'_> {
    /// Starts the agent with its input and output piped.
    pub(crate) async fn start(self) -> Result<Running, String> {
        let mut command = match self.sandbox {
            Some(sandbox) => match sandbox.ready().await {
                Ok(Some(found)) => sandbox.program(found, self.program, self.folder),
                Ok(None) => Command::from(dotori_native::command(self.program)),
                Err(blocked) => return Err(blocked.to_string()),
            },
            None => Command::from(dotori_native::command(self.program)),
        };
        command
            .current_dir(self.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        for hidden in self.hidden_env {
            command.env_remove(hidden);
        }
        set_account(&mut command, self.agent, self.account);
        if self.agent == CodingAgent::ClaudeCode {
            command.env("CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS", "0");
        }
        for (name, value) in &self.env {
            command.env(name, value);
        }
        let extension = match self.mcp {
            Some(address) => configure_mcp(&mut command, self.agent, address)?,
            None => None,
        };
        command.args(self.arguments);
        if let Some(extension) = &extension {
            command.arg("--extension").arg(&extension.0);
        }
        let instructions = match (instructions_flag(self.agent), self.instructions) {
            (Some(flag), Some(text)) => {
                let file = Removed::holding(text, "md")?;
                command.arg(flag).arg(&file.0);
                Some(file)
            }
            _ => None,
        };
        let mut tries = 0;
        let child = loop {
            match dotori_native::spawn_async(&mut command) {
                Ok(child) => break child,
                Err(error)
                    if error.raw_os_error() == Some(TEXT_FILE_BUSY) && tries < BUSY_TRIES =>
                {
                    tries += 1;
                    time::sleep(BUSY_WAIT).await;
                }
                Err(error) => {
                    return Err(format!("cannot start {}: {error}", self.program.display()));
                }
            }
        };
        Ok(Running {
            _tree: Tree(child.id()),
            child,
            said: None,
            _files: [extension, instructions],
        })
    }
}

/// A started agent, ended with everything it started when dropped.
pub(crate) struct Running {
    child: Child,
    _tree: Tree,
    said: Option<JoinHandle<String>>,
    _files: [Option<Removed>; 2],
}

impl Running {
    /// The agent's output and input, for a conversation over its protocol. What it writes to its
    /// error output is kept for [`Running::failed`].
    pub(crate) fn talk(&mut self) -> Option<(BufReader<ChildStdout>, ChildStdin)> {
        let stdout = self.child.stdout.take()?;
        let stdin = self.child.stdin.take()?;
        self.said = self.child.stderr.take().map(|mut stderr| {
            tokio::spawn(async move {
                let mut said = Vec::new();
                let mut chunk = [0; 4096];
                while let Ok(read @ 1..) = stderr.read(&mut chunk).await {
                    said.extend_from_slice(&chunk[..read]);
                    let over = said.len().saturating_sub(SHOWN_ERROR * 4);
                    said.drain(..over);
                }
                String::from_utf8_lossy(&said).into_owned()
            })
        });
        Some((BufReader::new(stdout), stdin))
    }

    /// Ends the agent and gives `why` with the end of what it wrote to its error output.
    pub(crate) async fn failed(&mut self, why: String) -> String {
        let _ = self.child.start_kill();
        let said = match self.said.take() {
            Some(said) => time::timeout(Duration::from_secs(1), said)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
            None => String::new(),
        };
        match said.trim() {
            "" => why,
            said => format!("{why}: {}", tail(said)),
        }
    }
}

struct Removed(PathBuf);

impl Removed {
    fn holding(text: &str, extension: &str) -> Result<Self, String> {
        let name = format!(
            "dotori-sub-session-{}.{extension}",
            uuid::Uuid::now_v7().simple()
        );
        private_file(&std::env::temp_dir(), &name, text).map(Self)
    }
}

impl Drop for Removed {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn set_account(command: &mut Command, agent: CodingAgent, account: Option<&Path>) {
    if let (Some(account), Some(variable)) = (account, agent.account_variable()) {
        command.env(variable, account);
    }
}

fn instructions_flag(agent: CodingAgent) -> Option<&'static str> {
    match agent {
        CodingAgent::ClaudeCode => Some("--append-system-prompt-file"),
        CodingAgent::Pi => Some("--append-system-prompt"),
        CodingAgent::Codex
        | CodingAgent::OpenCode
        | CodingAgent::Gemini
        | CodingAgent::Antigravity => None,
    }
}

fn configure_mcp(
    command: &mut Command,
    agent: CodingAgent,
    address: &McpAddress,
) -> Result<Option<Removed>, String> {
    if agent.protocol() == super::Protocol::Acp {
        return Ok(None);
    }
    command.env(TOKEN_VARIABLE, address.token.expose());
    if agent != CodingAgent::Pi {
        return Ok(None);
    }
    command.env(URL_VARIABLE, &address.url);
    command.env(WAIT_VARIABLE, TOOL_WAIT.as_secs().to_string());
    Removed::holding(PI_MCP_EXTENSION, "ts").map(Some)
}

fn wait_ms() -> u64 {
    TOOL_WAIT.as_secs() * 1000
}

/// Where a job runs and what dotori gives it there.
pub(crate) struct Place<'a> {
    pub(crate) folder: &'a Path,
    /// Whether dotori made the folder for this job, so nothing of anyone else's is in it.
    pub(crate) made: bool,
    pub(crate) mcp: Option<&'a McpAddress>,
}

/// What an agent reads besides its arguments.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct WorkSettings {
    /// Environment variables on top of dotori's own.
    pub(crate) env: Vec<(&'static str, OsString)>,
    /// Whether they name dotori's MCP server, which the protocol then must not name again.
    pub(crate) name_mcp: bool,
}

/// Gives `agent` the settings a job in `place` needs that neither its arguments nor its protocol
/// carry: that dotori's tools, and commands where the agent caps them, may take as long as they
/// need. A file goes only in a folder dotori made, which goes when the job ends. Antigravity gives
/// each call three minutes, and takes another limit only from its own settings, whose servers a
/// session over its protocol does not show the model.
pub(crate) fn work_settings(
    agent: CodingAgent,
    place: &Place<'_>,
    open_code_config: Option<&str>,
) -> Result<WorkSettings, String> {
    let mut settings = WorkSettings::default();
    match agent {
        CodingAgent::ClaudeCode => settings
            .env
            .push(("BASH_MAX_TIMEOUT_MS", wait_ms().to_string().into())),
        CodingAgent::OpenCode => {
            if let Some(address) = place.mcp
                && let Some(config) = open_code_with_dotori(open_code_config, address)
            {
                settings.env.push((OPEN_CODE_CONFIG, config.into()));
                settings
                    .env
                    .push((TOKEN_VARIABLE, address.token.expose().into()));
                settings.name_mcp = true;
            }
        }
        CodingAgent::Gemini if place.made => {
            let mut own = json!({
                "tools": { "shell": { "inactivityTimeout": TOOL_WAIT.as_secs() } },
            });
            if let Some(address) = place.mcp {
                own["mcpServers"] = gemini_servers(address);
                settings
                    .env
                    .push((TOKEN_VARIABLE, address.token.expose().into()));
                settings.name_mcp = true;
            }
            settings.env.push(gemini_settings(place.folder, &own)?);
        }
        CodingAgent::Codex | CodingAgent::Gemini | CodingAgent::Pi | CodingAgent::Antigravity => {}
    }
    Ok(settings)
}

fn open_code_with_dotori(given: Option<&str>, address: &McpAddress) -> Option<String> {
    let mut config = match given.map(str::trim).filter(|given| !given.is_empty()) {
        Some(given) => serde_json::from_str::<Value>(given).ok()?,
        None => json!({}),
    };
    let servers = config
        .as_object_mut()?
        .entry("mcp")
        .or_insert_with(|| json!({}))
        .as_object_mut()?;
    servers.insert(
        String::from(SERVER),
        json!({
            "type": "remote",
            "url": address.url,
            "enabled": true,
            "oauth": false,
            "headers": { "Authorization": format!("Bearer {{env:{TOKEN_VARIABLE}}}") },
            "timeout": wait_ms(),
        }),
    );
    Some(config.to_string())
}

fn gemini_servers(address: &McpAddress) -> Value {
    json!({
        SERVER: {
            "httpUrl": address.url,
            "headers": { "Authorization": format!("Bearer ${{{TOKEN_VARIABLE}}}") },
            "trust": true,
            "timeout": wait_ms(),
        }
    })
}

fn gemini_settings(folder: &Path, settings: &Value) -> Result<(&'static str, OsString), String> {
    let place = folder.join(".gemini");
    private_folder(&place)?;
    private_file(&place, "settings.json", &settings.to_string())?;
    Ok(("GEMINI_CLI_TRUST_WORKSPACE", OsString::from("true")))
}

/// The arguments that start `agent` to work on a job with `outbox` as one more folder it may write
/// in.
pub(crate) fn work_arguments(
    agent: CodingAgent,
    address: Option<&McpAddress>,
    model: Option<&str>,
    resume: Option<&str>,
    skip_permissions: bool,
    outbox: &Path,
) -> Vec<String> {
    let mut arguments: Vec<String> = Vec::new();
    match agent {
        CodingAgent::ClaudeCode => {
            arguments.extend(
                [
                    "--print",
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                    "--permission-prompt-tool",
                    "stdio",
                ]
                .map(String::from),
            );
            if skip_permissions {
                arguments.push(String::from("--dangerously-skip-permissions"));
            } else {
                arguments.extend(["--permission-mode", "auto"].map(String::from));
            }
            arguments.extend(["--disallowedTools", "WebFetch"].map(String::from));
            arguments.push(format!("--add-dir={}", outbox.display()));
            if let Some(session) = resume {
                arguments.push(format!("--resume={session}"));
            }
            if let Some(model) = model {
                arguments.push(String::from("--model"));
                arguments.push(model.to_owned());
            }
            if let Some(address) = address {
                let config = json!({
                    "mcpServers": {
                        SERVER: {
                            "type": "http",
                            "url": address.url,
                            "headers": { "Authorization": format!("Bearer ${{{TOKEN_VARIABLE}}}") },
                            "timeout": wait_ms()
                        }
                    }
                });
                arguments.push(String::from("--allowedTools"));
                arguments.push(format!("mcp__{SERVER}__*"));
                arguments.push(String::from("--mcp-config"));
                arguments.push(config.to_string());
            }
        }
        CodingAgent::Codex => arguments.push(String::from("app-server")),
        CodingAgent::OpenCode => arguments.push(String::from("acp")),
        CodingAgent::Antigravity => {
            arguments.push(String::from("acp"));
            arguments.push(format!("--add-dir={}", outbox.display()));
            if skip_permissions {
                arguments.push(String::from("--dangerously-skip-permissions"));
            }
        }
        CodingAgent::Gemini => {
            let approval = if skip_permissions {
                "yolo"
            } else {
                "auto_edit"
            };
            arguments.extend(["--acp", "--approval-mode", approval].map(String::from));
            arguments.push(format!("--include-directories={}", outbox.display()));
            if let Some(model) = model {
                arguments.push(String::from("--model"));
                arguments.push(model.to_owned());
            }
        }
        CodingAgent::Pi => {
            arguments.extend(["--mode", "rpc", "--no-session", "--no-approve"].map(String::from));
            if let Some(model) = model {
                arguments.push(String::from("--model"));
                arguments.push(model.to_owned());
            }
        }
    }
    arguments
}

/// How an agent is started to carry dotori's conversation.
pub(crate) struct ChatStart {
    pub(crate) arguments: Vec<String>,
    pub(crate) env: Vec<(&'static str, OsString)>,
    /// The folder the agent starts in.
    pub(crate) folder: PathBuf,
    /// The files the agent reads, removed when dropped, so they must outlive it.
    pub(crate) files: Option<ChatFiles>,
}

/// A folder of one session's own files, removed with everything in it when dropped. Its lock
/// file, held while the session lives and let go by the system when the process ends, tells a
/// later session that a folder left by one that never dropped is no one's.
pub(crate) struct ChatFiles {
    own: PathBuf,
    lock: PathBuf,
    _held: std::fs::File,
}

impl ChatFiles {
    fn new(folder: &Path) -> Result<Self, String> {
        sweep(folder);
        for _ in 0..LOCK_TRIES {
            let name = uuid::Uuid::now_v7().simple().to_string();
            let lock = folder.join(format!("{name}{LOCK}"));
            let failed = |error: std::io::Error| format!("cannot lock {}: {error}", lock.display());
            let held = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock)
                .map_err(failed)?;
            match held.lock() {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::Unsupported => {}
                Err(error) => return Err(failed(error)),
            }
            if std::fs::symlink_metadata(&lock).is_err() {
                continue;
            }
            let own = folder.join(name);
            private_folder(&own)?;
            return Ok(Self {
                own,
                lock,
                _held: held,
            });
        }
        Err(format!(
            "cannot keep a lock in {} for the session's files",
            folder.display()
        ))
    }
}

impl Drop for ChatFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.own);
        let _ = std::fs::remove_file(&self.lock);
    }
}

const LOCK: &str = ".lock";
const LOCK_TRIES: usize = 8;

fn sweep(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if let Some(session) = name.strip_suffix(LOCK) {
            let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) else {
                continue;
            };
            if file.try_lock().is_ok() {
                let _ = std::fs::remove_dir_all(folder.join(session));
                let _ = std::fs::remove_file(&path);
            }
        } else if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && std::fs::symlink_metadata(folder.join(format!("{name}{LOCK}"))).is_err()
        {
            let _ = std::fs::remove_dir_all(&path);
        }
    }
}

/// Starts `agent` with `system` in place of its own instructions and dotori's `tools`, served at
/// `mcp` when the agent reaches them over HTTP, in place of its own. The instructions hold what
/// the owner told dotori, so they go in files of the session's own under `folder`, which only the
/// owner may read, and never on the command line, where other users see them and its length is
/// capped.
pub(crate) fn chat_start(
    agent: CodingAgent,
    folder: &Path,
    system: &str,
    tools: &[&str],
    mcp: Option<&McpAddress>,
    model: Option<&str>,
) -> Result<ChatStart, String> {
    let mut arguments: Vec<String> = Vec::new();
    let mut env: Vec<(&'static str, OsString)> = Vec::new();
    let mut files = None;
    let mut start = folder.to_path_buf();
    if !agent.chats() {
        return Err(format!("{} cannot carry the conversation", agent.program()));
    }
    private_folder(folder)?;
    match agent {
        CodingAgent::ClaudeCode => {
            let config = json!({ "mcpServers": { SERVER: { "type": "sdk", "name": SERVER } } });
            arguments.extend(
                [
                    "--print",
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--permission-prompt-tool",
                    "stdio",
                    "--setting-sources",
                    "",
                    "--tools",
                    "",
                    "--strict-mcp-config",
                ]
                .map(String::from),
            );
            arguments.push(String::from("--allowedTools"));
            arguments.push(format!("mcp__{SERVER}__*"));
            arguments.push(String::from("--mcp-config"));
            arguments.push(config.to_string());
            let own = ChatFiles::new(folder)?;
            arguments.push(String::from("--system-prompt-file"));
            arguments.push(
                private_file(&own.own, "system.md", system)?
                    .display()
                    .to_string(),
            );
            files = Some(own);
        }
        CodingAgent::Codex => arguments.push(String::from("app-server")),
        CodingAgent::Gemini => {
            let mcp = mcp
                .ok_or_else(|| String::from("Gemini CLI reaches dotori's tools only over HTTP"))?;
            let core: Vec<String> = tools
                .iter()
                .map(|tool| format!("mcp_{SERVER}_{tool}"))
                .collect();
            let settings = json!({
                "tools": { "core": core },
                "skills": { "enabled": false },
                "mcpServers": gemini_servers(mcp),
            });
            let own = ChatFiles::new(folder)?;
            env.push((
                "GEMINI_SYSTEM_MD",
                private_file(&own.own, "system.md", system)?.into_os_string(),
            ));
            env.push(gemini_settings(&own.own, &settings)?);
            start = own.own.clone();
            files = Some(own);
            env.push((TOKEN_VARIABLE, OsString::from(mcp.token.expose())));
            arguments.push(String::from("--acp"));
        }
        CodingAgent::OpenCode | CodingAgent::Pi | CodingAgent::Antigravity => {}
    }
    if agent != CodingAgent::Codex
        && let Some(model) = model
    {
        arguments.push(String::from("--model"));
        arguments.push(model.to_owned());
    }
    Ok(ChatStart {
        arguments,
        env,
        folder: start,
        files,
    })
}

fn private_folder(folder: &Path) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("cannot make {}: {error}", folder.display());
    std::fs::create_dir_all(folder).map_err(failed)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).map_err(failed)?;
    }
    Ok(())
}

fn private_file(folder: &Path, name: &str, text: &str) -> Result<PathBuf, String> {
    use std::io::Write;
    let path = folder.join(name);
    let failed = |error: std::io::Error| format!("cannot write {}: {error}", path.display());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::fs::PermissionsExt;
        options.mode(0o600);
        let mut file = options.open(&path).map_err(failed)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(failed)?;
        file.write_all(text.as_bytes()).map_err(failed)?;
    }
    #[cfg(not(unix))]
    options
        .open(&path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(failed)?;
    Ok(path)
}

/// The model the agent's protocol is told, for an agent that does not take it on its command
/// line.
pub(crate) fn protocol_model(agent: CodingAgent, model: Option<&str>) -> Option<&str> {
    model.filter(|_| !matches!(agent, CodingAgent::ClaudeCode | CodingAgent::Gemini))
}

pub(crate) fn tail(text: &str) -> &str {
    let mut start = text.len().saturating_sub(SHOWN_ERROR);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

#[cfg(test)]
#[path = "launch.test.rs"]
mod tests;
