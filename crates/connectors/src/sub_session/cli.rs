//! The runners that hand a sub-session to a coding agent's command line, connected to dotori's
//! MCP server.

use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;
use dotori_reach::Private;
use dotori_secret::Secret;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::process::Child;
use tokio::process::Command;
use tokio::time;

use super::Approver;
use super::DeclineAll;
use super::SUB_SESSION_SYSTEM;
use super::acp;
use super::codex;
use super::rpc::Job;
use super::working_folder;
use crate::process::Tree;
use crate::sandbox::Sandbox;

pub(crate) const TOKEN_VARIABLE: &str = "DOTORI_MCP_TOKEN";
const URL_VARIABLE: &str = "DOTORI_MCP_URL";
const SHOWN_ERROR: usize = 2000;
const TEXT_FILE_BUSY: i32 = if cfg!(unix) { 26 } else { -1 };
const BUSY_TRIES: u32 = 20;
const BUSY_WAIT: std::time::Duration = std::time::Duration::from_millis(50);

static NEXT: AtomicU64 = AtomicU64::new(0);

const PI_MCP_EXTENSION: &str = r#"export default function (pi) {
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

/// Where dotori's MCP server listens now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpAddress {
    pub url: String,
    pub token: Secret<String>,
}

/// The MCP server a coding agent connects to. Its address can change when it restarts.
pub trait McpServer: Send + Sync + 'static {
    /// The address for one run, which drives a browser tab of its own there. Fails when the
    /// server is down and could not start again.
    fn address(&self) -> BoxFuture<'_, Result<McpAddress, String>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodingAgent {
    ClaudeCode,
    Codex,
    OpenCode,
    Pi,
}

impl CodingAgent {
    /// The command each agent installs.
    pub fn program(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Pi => "pi",
        }
    }

    /// The agent's command, found where dotori finds every program it starts.
    pub fn find(self) -> Option<PathBuf> {
        dotori_native::find_program(self.program())
    }

    fn converses(self) -> bool {
        matches!(self, Self::Codex | Self::OpenCode)
    }
}

struct Removed(PathBuf);

impl Drop for Removed {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Runs each sub-session as one run of a coding agent in `folder`: one non-interactive command,
/// or one conversation over the agent's own protocol for an agent that has one.
pub struct CliRunner {
    pub agent: CodingAgent,
    pub program: PathBuf,
    /// The model the agent is asked for. Without one the agent uses its own default.
    pub model: Option<String>,
    /// The folder of the account the agent signs in with, if it has one of its own.
    pub account: Option<PathBuf>,
    /// dotori's folder, of which a job may name only the work folder to work in.
    pub private: Private,
    /// The sandbox the agent runs in where this PC has one, which hides dotori's folder.
    pub sandbox: Option<Arc<Sandbox>>,
    pub mcp: Option<Arc<dyn McpServer>>,
    pub limit: Duration,
    /// Environment variables the coding agent must not see, such as tokens of servers only the
    /// main session may reach.
    pub hidden_env: Vec<String>,
    /// Answers what the agent asks leave for, for an agent that asks.
    pub approver: Arc<dyn Approver>,
}

impl std::fmt::Debug for CliRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CliRunner")
            .field("agent", &self.agent)
            .field("program", &self.program)
            .field("model", &self.model)
            .field("account", &self.account)
            .field("private", &self.private)
            .finish_non_exhaustive()
    }
}

impl CliRunner {
    async fn work(&self, spec: SubSessionSpec) -> SubSessionOutcome {
        match self.attempt(spec).await {
            Ok(outcome) => outcome,
            Err(error) => SubSessionOutcome::Failed(error),
        }
    }

    async fn attempt(&self, spec: SubSessionSpec) -> Result<SubSessionOutcome, String> {
        let folder = match working_folder(&self.private, spec.folder.as_deref()) {
            Ok(folder) => folder,
            Err(refused) => return Ok(SubSessionOutcome::Failed(refused)),
        };
        let address = match &self.mcp {
            Some(mcp) => Some(
                mcp.address()
                    .await
                    .map_err(|error| format!("dotori's tools are down: {error}"))?,
            ),
            None => None,
        };
        let folder = folder.path();
        let mut command = match &self.sandbox {
            Some(sandbox) => match sandbox.ready().await {
                Ok(Some(found)) => sandbox.program(found, &self.program, folder),
                Ok(None) => Command::from(dotori_native::command(&self.program)),
                Err(blocked) => return Ok(SubSessionOutcome::Failed(blocked.to_string())),
            },
            None => Command::from(dotori_native::command(&self.program)),
        };
        command
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        for hidden in &self.hidden_env {
            command.env_remove(hidden);
        }
        set_account(&mut command, self.agent, self.account.as_deref());
        let extension = match &address {
            Some(address) => configure_mcp(&mut command, self.agent, address)?,
            None => None,
        };
        let mut arguments = arguments(self.agent, address.as_ref(), self.model.as_deref());
        if let Some(extension) = &extension {
            arguments.push(String::from("--extension"));
            arguments.push(extension.0.display().to_string());
        }
        let prompt = format!("# {}\n\n{}", spec.title, spec.brief);
        let input = if self.agent.converses() {
            None
        } else if self.agent == CodingAgent::Pi {
            arguments.push(String::from("--"));
            arguments.push(prompt);
            None
        } else {
            Some(prompt)
        };
        command.args(arguments);
        let mut tries = 0;
        let mut child = loop {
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
        let mut tree = Tree(child.id());
        if self.agent.converses() {
            return Ok(self.converse(child, &spec, folder, address.as_ref()).await);
        }
        if let Some(prompt) = input {
            let mut stdin = child.stdin.take().ok_or("the agent has no input")?;
            tokio::spawn(async move {
                let _ = stdin.write_all(prompt.as_bytes()).await;
            });
        } else {
            drop(child.stdin.take());
        }
        let output = time::timeout(self.limit, child.wait_with_output())
            .await
            .map_err(|_| format!("the sub-session did not finish in {:?}", self.limit))?
            .map_err(|error| error.to_string())?;
        tree.0 = None;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let shown = if stderr.trim().is_empty() {
                stdout
            } else {
                stderr
            };
            return Ok(SubSessionOutcome::Failed(format!(
                "{} ended with {}: {}",
                self.agent.program(),
                output.status,
                tail(shown.trim())
            )));
        }
        if self.agent == CodingAgent::ClaudeCode {
            return Ok(claude_result(&String::from_utf8_lossy(&output.stdout)));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let text = text.trim();
        Ok(if text.is_empty() {
            SubSessionOutcome::Failed(format!("{} gave no final answer", self.agent.program()))
        } else {
            SubSessionOutcome::Finished(text.to_owned())
        })
    }
}

impl CliRunner {
    async fn converse(
        &self,
        mut child: Child,
        spec: &SubSessionSpec,
        folder: &Path,
        address: Option<&McpAddress>,
    ) -> SubSessionOutcome {
        let (Some(stdout), Some(stdin)) = (child.stdout.take(), child.stdin.take()) else {
            return SubSessionOutcome::Failed(String::from("the agent has no input or output"));
        };
        let said = child.stderr.take().map(|mut stderr| {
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
        let agent = self.agent.program();
        let job = Job {
            agent,
            spec,
            folder,
            mcp: address,
            model: self.model.as_deref(),
            system: SUB_SESSION_SYSTEM,
            approver: match self.agent {
                CodingAgent::Codex => &DeclineAll,
                _ => self.approver.as_ref(),
            },
            limit: self.limit,
        };
        let answer = match self.agent {
            CodingAgent::Codex => codex::run(BufReader::new(stdout), stdin, &job).await,
            _ => acp::run(BufReader::new(stdout), stdin, &job).await,
        };
        let outcome = job.outcome(answer);
        let SubSessionOutcome::Failed(why) = outcome else {
            return outcome;
        };
        let _ = child.start_kill();
        let said = match said {
            Some(said) => time::timeout(Duration::from_secs(1), said)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default(),
            None => String::new(),
        };
        match said.trim() {
            "" => SubSessionOutcome::Failed(why),
            said => SubSessionOutcome::Failed(format!("{why}: {}", tail(said))),
        }
    }
}

impl SubSessionRunner for CliRunner {
    fn run(&self, spec: SubSessionSpec) -> BoxFuture<'_, SubSessionOutcome> {
        Box::pin(self.work(spec))
    }
}

fn account_variable(agent: CodingAgent) -> &'static str {
    match agent {
        CodingAgent::ClaudeCode => "CLAUDE_CONFIG_DIR",
        CodingAgent::Codex => "CODEX_HOME",
        CodingAgent::OpenCode => "XDG_DATA_HOME",
        CodingAgent::Pi => "PI_CODING_AGENT_DIR",
    }
}

fn set_account(command: &mut Command, agent: CodingAgent, account: Option<&Path>) {
    if let Some(account) = account {
        command.env(account_variable(agent), account);
    }
}

fn configure_mcp(
    command: &mut Command,
    agent: CodingAgent,
    address: &McpAddress,
) -> Result<Option<Removed>, String> {
    if agent == CodingAgent::OpenCode {
        return Ok(None);
    }
    command.env(TOKEN_VARIABLE, address.token.expose());
    match agent {
        CodingAgent::ClaudeCode | CodingAgent::Codex | CodingAgent::OpenCode => Ok(None),
        CodingAgent::Pi => {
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
    }
}

fn arguments(agent: CodingAgent, address: Option<&McpAddress>, model: Option<&str>) -> Vec<String> {
    let mut arguments: Vec<String> = Vec::new();
    match agent {
        CodingAgent::ClaudeCode => {
            arguments.extend(
                [
                    "--print",
                    "--output-format",
                    "json",
                    "--permission-mode",
                    "auto",
                    "--disallowedTools",
                    "WebFetch",
                    "--append-system-prompt",
                    SUB_SESSION_SYSTEM,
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
        CodingAgent::OpenCode => arguments.push(String::from("acp")),
        CodingAgent::Pi => {
            arguments.extend(
                [
                    "--print",
                    "--no-session",
                    "--no-approve",
                    "--append-system-prompt",
                    SUB_SESSION_SYSTEM,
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

fn claude_result(stdout: &str) -> SubSessionOutcome {
    let Ok(answer) = serde_json::from_str::<Value>(stdout.trim()) else {
        return SubSessionOutcome::Failed(format!("claude said: {}", tail(stdout.trim())));
    };
    let text = answer
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    if answer.get("is_error").and_then(Value::as_bool) == Some(true) {
        let detail = if text.is_empty() {
            "no detail"
        } else {
            tail(&text)
        };
        return SubSessionOutcome::Failed(format!("claude failed: {detail}"));
    }
    if text.is_empty() {
        return SubSessionOutcome::Failed(String::from("claude gave no final answer"));
    }
    SubSessionOutcome::Finished(text)
}

fn tail(text: &str) -> &str {
    let mut start = text.len().saturating_sub(SHOWN_ERROR);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
