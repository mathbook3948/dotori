//! Whether a coding agent is there and signed in, the accounts it signs in with, and the sign-in
//! that runs inside dotori without a terminal of its own.

use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::Command;
use std::process::ExitStatus;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_connectors::sub_session::cli::CodingAgent;
use serde::Deserialize;
use serde::Serialize;

use crate::settings::RunnerKind;

const CARD: &str = "dotori-account.json";

const SAID: usize = 600;

/// What a coding agent provider is doing now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Checking,
    Missing,
    SignedOut {
        version: String,
    },
    Ready {
        version: String,
        account: Option<String>,
        plan: Option<String>,
    },
    Failed,
}

/// One account a coding agent signs in with, in a folder of its own under the dotori home.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Account {
    pub(crate) id: String,
    pub(crate) kind: RunnerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) plan: Option<String>,
}

impl Account {
    /// The name the agent gave this account, if it gave one.
    pub(crate) fn named(&self) -> Option<String> {
        match (&self.email, &self.plan) {
            (Some(email), _) => Some(email.clone()),
            (None, Some(plan)) => Some(plan.clone()),
            (None, None) => None,
        }
    }
}

/// Every account of `kind` that dotori signed in before, newest first.
pub(crate) fn accounts(root: &Path, kind: RunnerKind) -> Vec<Account> {
    let Ok(folders) = std::fs::read_dir(root.join("accounts")) else {
        return Vec::new();
    };
    let mut found: Vec<Account> = folders
        .flatten()
        .filter_map(|folder| std::fs::read(folder.path().join(CARD)).ok())
        .filter_map(|card| serde_json::from_slice::<Account>(&card).ok())
        .filter(|account| account.kind == kind)
        .collect();
    found.sort_by(|left, right| right.id.cmp(&left.id));
    found
}

/// Keeps the name of the account just signed in, so it can be picked again.
pub(crate) fn remember(root: &Path, kind: RunnerKind, id: &str, status: &Status) {
    let Status::Ready {
        account: email,
        plan,
        ..
    } = status
    else {
        return;
    };
    let account = Account {
        id: id.to_owned(),
        kind,
        email: email.clone(),
        plan: plan.clone(),
    };
    let folder = root.join("accounts").join(id);
    if std::fs::create_dir_all(&folder).is_ok()
        && let Ok(card) = serde_json::to_vec(&account)
    {
        let _ = std::fs::write(folder.join(CARD), card);
    }
}

pub(crate) fn read(kind: RunnerKind, typed: Option<&Path>, account: Option<&Path>) -> Status {
    let Some(agent) = agent(kind) else {
        return Status::Ready {
            version: String::new(),
            account: None,
            plan: None,
        };
    };
    let program = program(agent, typed);
    let version = match version(kind, &program, account) {
        Some(version) => version,
        None => return Status::Missing,
    };
    match kind {
        RunnerKind::ClaudeCode => claude(&program, account, version),
        RunnerKind::Codex => codex(&program, account, version),
        RunnerKind::Llm => Status::Ready {
            version,
            account: None,
            plan: None,
        },
    }
}

fn claude(program: &Path, account: Option<&Path>, version: String) -> Status {
    let output = account_command(RunnerKind::ClaudeCode, program, account)
        .args(["auth", "status", "--json"])
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            eprintln!("dotori: claude auth status: {error}");
            return Status::Failed;
        }
    };
    let answer: serde_json::Value = match serde_json::from_slice(&output.stdout) {
        Ok(answer) => answer,
        Err(error) => {
            eprintln!("dotori: claude auth status did not read: {error}");
            return Status::Failed;
        }
    };
    if answer.get("loggedIn").and_then(serde_json::Value::as_bool) != Some(true) {
        return Status::SignedOut { version };
    }
    let account = answer
        .get("email")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let plan = answer
        .get("subscriptionType")
        .or_else(|| answer.get("planTier"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    Status::Ready {
        version,
        account,
        plan,
    }
}

fn codex(program: &Path, account: Option<&Path>, version: String) -> Status {
    let output = account_command(RunnerKind::Codex, program, account)
        .args(["login", "status"])
        .output();
    let output = match output {
        Ok(output) => output,
        Err(error) => {
            eprintln!("dotori: codex login status: {error}");
            return Status::Failed;
        }
    };
    let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stderr));
    if output.status.success() && said.to_lowercase().contains("logged in") {
        let plan = said
            .to_lowercase()
            .contains("chatgpt")
            .then(|| String::from("ChatGPT"));
        return Status::Ready {
            version,
            account: None,
            plan,
        };
    }
    Status::SignedOut { version }
}

fn version(kind: RunnerKind, program: &Path, account: Option<&Path>) -> Option<String> {
    let output = account_command(kind, program, account)
        .arg("--version")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let said = String::from_utf8_lossy(&output.stdout);
    let line = said.lines().next()?.trim();
    let version = match kind {
        RunnerKind::ClaudeCode => line.split_whitespace().next(),
        RunnerKind::Codex => line.split_whitespace().last(),
        RunnerKind::Llm => None,
    }?;
    Some(version.to_owned())
}

/// What a sign-in has said so far: where to go, the code to type there, and everything it printed.
#[derive(Clone, Debug, Default)]
pub(crate) struct Seen {
    pub(crate) url: Option<String>,
    pub(crate) code: Option<String>,
    pub(crate) said: String,
    after_code: bool,
}

/// A sign-in running in the background. Dropping it stops the agent it started and everything
/// that agent started.
pub(crate) struct Login {
    child: Child,
    id: u32,
    seen: Arc<Mutex<Seen>>,
    input: Option<std::process::ChildStdin>,
}

impl Login {
    pub(crate) fn seen(&self) -> Seen {
        self.seen
            .lock()
            .map(|seen| seen.clone())
            .unwrap_or_default()
    }

    /// Gives the agent the code the owner read from the browser.
    pub(crate) fn enter(&mut self, code: &str) -> Result<(), String> {
        let input = self.input.as_mut().ok_or("the agent asks for no code")?;
        writeln!(input, "{}", code.trim())
            .and_then(|()| input.flush())
            .map_err(|error| format!("cannot give the agent the code: {error}"))
    }

    pub(crate) fn finished(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        drop(Together(Some(self.id)));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Together(Option<u32>);

impl Drop for Together {
    fn drop(&mut self) {
        let Some(id) = self.0 else {
            return;
        };
        let mut kill = if cfg!(windows) {
            let mut kill = Command::new("taskkill");
            kill.args(["/T", "/F", "/PID", &id.to_string()]);
            kill
        } else {
            let mut kill = Command::new("kill");
            kill.args(["-TERM", "--", &format!("-{id}")]);
            kill
        };
        let _ = kill
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Starts signing `account` in to `kind` without a terminal of its own.
pub(crate) fn start(
    kind: RunnerKind,
    typed: Option<&Path>,
    account: &Path,
) -> Result<Login, String> {
    let Some(agent) = agent(kind) else {
        return Err(String::from("the built-in loop has no account"));
    };
    let program = program(agent, typed);
    let arguments: &[&str] = match kind {
        RunnerKind::ClaudeCode => &["auth", "login"],
        RunnerKind::Codex => &["login", "--device-auth"],
        RunnerKind::Llm => return Err(String::from("the built-in loop has no account")),
    };
    std::fs::create_dir_all(account)
        .map_err(|error| format!("cannot make {}: {error}", account.display()))?;
    let mut command = Command::new(&program);
    command
        .args(arguments)
        .env(variable(kind), account)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot start {}: {error}", program.display()))?;
    let id = child.id();
    let input = child.stdin.take();
    let seen = Arc::new(Mutex::new(Seen::default()));
    for stream in [
        child
            .stdout
            .take()
            .map(|out| Box::new(out) as Box<dyn std::io::Read + Send>),
        child
            .stderr
            .take()
            .map(|err| Box::new(err) as Box<dyn std::io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let seen = seen.clone();
        let agent = kind;
        std::thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if let Ok(mut seen) = seen.lock() {
                    seen.follow(&line, agent);
                }
            }
        });
    }
    Ok(Login {
        child,
        id,
        seen,
        input,
    })
}

impl Seen {
    fn follow(&mut self, line: &str, kind: RunnerKind) {
        let line = plain(line);
        if self.url.is_none()
            && let Some(url) = url_in(&line)
        {
            self.url = Some(url);
        }
        if kind == RunnerKind::Codex {
            let trimmed = line.trim();
            let code = self.after_code
                && !trimmed.is_empty()
                && trimmed
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-');
            if code {
                self.code = Some(trimmed.to_owned());
            }
            self.after_code = line.contains("one-time code");
        }
        self.said.push_str(&line);
        self.said.push('\n');
        if self.said.len() > SAID {
            let cut = self.said.len() - SAID;
            self.said.drain(..cut);
        }
    }
}

fn plain(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            for escaped in characters.by_ref() {
                if escaped.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        plain.push(character);
    }
    plain.trim_end_matches('\r').to_owned()
}

fn url_in(line: &str) -> Option<String> {
    let start = line.find("https://").or_else(|| line.find("http://"))?;
    let url: String = line[start..]
        .chars()
        .take_while(|character| !character.is_whitespace() && *character != '"')
        .collect();
    Some(url.trim_end_matches(['.', ',', ')']).to_owned())
}

fn agent(kind: RunnerKind) -> Option<CodingAgent> {
    match kind {
        RunnerKind::ClaudeCode => Some(CodingAgent::ClaudeCode),
        RunnerKind::Codex => Some(CodingAgent::Codex),
        RunnerKind::Llm => None,
    }
}

fn program(agent: CodingAgent, typed: Option<&Path>) -> PathBuf {
    typed
        .map(Path::to_path_buf)
        .or_else(|| agent.find())
        .unwrap_or_else(|| PathBuf::from(agent.program()))
}

fn account_command(kind: RunnerKind, program: &Path, account: Option<&Path>) -> Command {
    let mut command = Command::new(program);
    if let Some(account) = account {
        command.env(variable(kind), account);
    }
    command
}

fn variable(kind: RunnerKind) -> &'static str {
    match kind {
        RunnerKind::ClaudeCode => "CLAUDE_CONFIG_DIR",
        RunnerKind::Codex => "CODEX_HOME",
        RunnerKind::Llm => "",
    }
}

#[cfg(test)]
#[path = "provider_status.test.rs"]
mod tests;
