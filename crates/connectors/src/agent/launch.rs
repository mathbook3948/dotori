//! Starting a coding agent's command: its arguments, its account, the way it reaches dotori's
//! tools, and the sandbox it runs in.

use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;
use std::process::Output;
use std::process::Stdio;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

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
use super::claude::SERVER;
use crate::process::Tree;
use crate::sandbox::Sandbox;

pub(crate) const TOKEN_VARIABLE: &str = "DOTORI_MCP_TOKEN";
const URL_VARIABLE: &str = "DOTORI_MCP_URL";
pub(crate) const SHOWN_ERROR: usize = 2000;
const TEXT_FILE_BUSY: i32 = if cfg!(unix) { 26 } else { -1 };
const BUSY_TRIES: u32 = 20;
const BUSY_WAIT: Duration = Duration::from_millis(50);

static NEXT: AtomicU64 = AtomicU64::new(0);

pub(crate) const PI_MCP_EXTENSION: &str = r#"export default function (pi) {
  const url = process.env.DOTORI_MCP_URL;
  const token = process.env.DOTORI_MCP_TOKEN;
  if (!url || !token) return;
  pi.registerMcpServer("dotori", {
    url,
    headers: { Authorization: `Bearer ${token}` },
    exposure: "direct",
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
        for (name, value) in &self.env {
            command.env(name, value);
        }
        let extension = match self.mcp {
            Some(address) => configure_mcp(&mut command, self.agent, address)?,
            None => None,
        };
        let mut arguments = self.arguments;
        if let Some(extension) = &extension {
            let at = arguments
                .iter()
                .position(|argument| argument == "--")
                .unwrap_or(arguments.len());
            arguments.splice(
                at..at,
                [
                    String::from("--extension"),
                    extension.0.display().to_string(),
                ],
            );
        }
        command.args(arguments);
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
            tree: Tree(child.id()),
            child,
            said: None,
            _extension: extension,
        })
    }
}

/// A started agent, ended with everything it started when dropped.
pub(crate) struct Running {
    child: Child,
    tree: Tree,
    said: Option<JoinHandle<String>>,
    _extension: Option<Removed>,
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

    /// Waits up to `limit` for an agent that runs once, with nothing on its input.
    pub(crate) async fn output(mut self, limit: Duration) -> Result<Output, String> {
        drop(self.child.stdin.take());
        let output = time::timeout(limit, self.child.wait_with_output())
            .await
            .map_err(|_| format!("the sub-session did not finish in {limit:?}"))?
            .map_err(|error| error.to_string())?;
        self.tree.0 = None;
        Ok(output)
    }
}

struct Removed(PathBuf);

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

fn configure_mcp(
    command: &mut Command,
    agent: CodingAgent,
    address: &McpAddress,
) -> Result<Option<Removed>, String> {
    if agent.protocol() == Some(super::Protocol::Acp) {
        return Ok(None);
    }
    command.env(TOKEN_VARIABLE, address.token.expose());
    if agent != CodingAgent::Pi {
        return Ok(None);
    }
    command.env(URL_VARIABLE, &address.url);
    let path = std::env::temp_dir().join(format!(
        "dotori-sub-session-{}-{}.ts",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&path, PI_MCP_EXTENSION)
        .map_err(|error| format!("cannot make {}: {error}", path.display()))?;
    Ok(Some(Removed(path)))
}

/// The arguments that start `agent` to work on a job with `system` added to its instructions.
pub(crate) fn work_arguments(
    agent: CodingAgent,
    system: &str,
    address: Option<&McpAddress>,
    model: Option<&str>,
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
                    "--permission-prompt-tool",
                    "stdio",
                    "--permission-mode",
                    "auto",
                    "--disallowedTools",
                    "WebFetch",
                    "--append-system-prompt",
                    system,
                ]
                .map(String::from),
            );
            if let Some(model) = model {
                arguments.push(String::from("--model"));
                arguments.push(model.to_owned());
            }
            if let Some(address) = address {
                let config = json!({
                    "mcpServers": {
                        "dotori": {
                            "type": "http",
                            "url": address.url,
                            "headers": { "Authorization": format!("Bearer ${{{TOKEN_VARIABLE}}}") }
                        }
                    }
                });
                arguments.push(String::from("--mcp-config"));
                arguments.push(config.to_string());
            }
        }
        CodingAgent::Codex => arguments.push(String::from("app-server")),
        CodingAgent::OpenCode | CodingAgent::Antigravity => arguments.push(String::from("acp")),
        CodingAgent::Gemini => {
            arguments.push(String::from("--acp"));
            if let Some(model) = model {
                arguments.push(String::from("--model"));
                arguments.push(model.to_owned());
            }
        }
        CodingAgent::Pi => {
            arguments.extend(
                [
                    "--print",
                    "--no-session",
                    "--no-approve",
                    "--append-system-prompt",
                    system,
                ]
                .map(String::from),
            );
            if let Some(model) = model {
                arguments.push(String::from("--model"));
                arguments.push(model.to_owned());
            }
        }
    }
    arguments
}

/// The arguments that start `agent` to carry dotori's conversation, with `system` in place of
/// its own instructions and dotori's tools in place of its own, or `None` for an agent that
/// cannot.
pub(crate) fn chat_arguments(
    agent: CodingAgent,
    system: &str,
    model: Option<&str>,
) -> Option<Vec<String>> {
    let mut arguments: Vec<String> = match agent {
        CodingAgent::ClaudeCode => {
            let config = json!({ "mcpServers": { SERVER: { "type": "sdk", "name": SERVER } } });
            let mut arguments: Vec<String> = [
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
                "--allowedTools",
            ]
            .map(String::from)
            .into();
            arguments.push(format!("mcp__{SERVER}__*"));
            arguments.push(String::from("--mcp-config"));
            arguments.push(config.to_string());
            arguments.push(String::from("--system-prompt"));
            arguments.push(system.to_owned());
            arguments
        }
        CodingAgent::Codex => vec![String::from("app-server")],
        CodingAgent::Gemini => vec![String::from("--acp")],
        CodingAgent::OpenCode | CodingAgent::Pi | CodingAgent::Antigravity => return None,
    };
    if agent != CodingAgent::Codex
        && let Some(model) = model
    {
        arguments.push(String::from("--model"));
        arguments.push(model.to_owned());
    }
    Some(arguments)
}

/// Writes the files Gemini CLI reads its instructions and settings from into `folder`, which
/// must sit where nobody else may write, and gives the variables that point Gemini at them. The
/// settings leave Gemini no tools but dotori's `tools`.
pub(crate) fn gemini_chat_files(
    folder: &Path,
    system: &str,
    tools: &[&str],
) -> Result<Vec<(&'static str, OsString)>, String> {
    let written = |name: &str, text: &str| {
        let path = folder.join(name);
        match std::fs::write(&path, text) {
            Ok(()) => Ok(path.into_os_string()),
            Err(error) => Err(format!("cannot write {}: {error}", path.display())),
        }
    };
    let core: Vec<String> = tools
        .iter()
        .map(|tool| format!("mcp_{SERVER}_{tool}"))
        .collect();
    let settings = json!({
        "tools": { "core": core },
        "skills": { "enabled": false },
        "security": { "folderTrust": { "enabled": false } },
    });
    Ok(vec![
        ("GEMINI_SYSTEM_MD", written("system.md", system)?),
        (
            "GEMINI_CLI_SYSTEM_SETTINGS_PATH",
            written("settings.json", &settings.to_string())?,
        ),
    ])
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
