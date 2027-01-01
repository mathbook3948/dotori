//! Whether a coding agent is there and signed in, the accounts it signs in with, and the sign-in
//! that runs inside dotori without a terminal of its own.

use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::Command;
use std::process::ExitStatus;
use std::process::Output;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::agent::CodingAgent;
use dotori_core::lock::locked;
use dotori_link::window::RanTone;
use serde::Deserialize;
use serde::Serialize;

use crate::home::Home;
use crate::pc_store::AccountCard;
use crate::pc_store::PcStore;
use crate::settings::RunnerKind;
use crate::words::words;
pub(crate) use models::Model;
pub(crate) use models::models;

const SAID: usize = 600;

const LIMIT: Duration = Duration::from_secs(8);

const GRACE: Duration = Duration::from_millis(1500);

/// What a coding agent provider is doing now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Checking,
    Missing,
    SignedOut {
        version: String,
    },
    /// The agent is installed and dotori does not check its sign-in, because the agent signs in
    /// with its own tools.
    Present {
        version: String,
    },
    Ready {
        version: String,
        account: Option<String>,
        plan: Option<String>,
    },
    Failed,
}

impl Status {
    /// What the owner reads about it with the agent's version and how loudly, or nothing while it
    /// is still being checked.
    pub(crate) fn said(&self) -> Option<(String, &str, RanTone)> {
        let words = &words().settings;
        Some(match self {
            Self::Checking => return None,
            Self::Missing => (words.account_missing.to_owned(), "", RanTone::Danger),
            Self::SignedOut { version } => {
                (words.account_needs_login.to_owned(), version, RanTone::Warn)
            }
            Self::Present { version } => {
                (words.account_present.to_owned(), version, RanTone::Quiet)
            }
            Self::Ready {
                version,
                account,
                plan,
            } => {
                let said = match plan {
                    Some(plan) if account.is_none() => (words.account_signed_in_with)(plan),
                    _ => words.account_signed_in.to_owned(),
                };
                (said, version, RanTone::Quiet)
            }
            Self::Failed => (words.account_failed.to_owned(), "", RanTone::Warn),
        })
    }

    /// The plan that stands beside an account's state: the one just read, or `kept` from the last
    /// sign-in while there is none.
    pub(crate) fn plan_beside<'a>(&'a self, kept: Option<&'a str>) -> Option<&'a str> {
        match self {
            Self::Ready {
                plan: Some(_),
                account: None,
                ..
            } => None,
            Self::Ready {
                plan: Some(read), ..
            } => Some(read),
            _ => kept,
        }
    }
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
pub(crate) fn accounts(home: &Home, kind: RunnerKind) -> Vec<Account> {
    let Some(code) = kind_code(kind) else {
        return Vec::new();
    };
    PcStore::new(home)
        .accounts(&code)
        .unwrap_or_default()
        .into_iter()
        .map(|card| Account {
            id: card.id,
            kind,
            email: card.email,
            plan: card.plan,
        })
        .collect()
}

/// Keeps the name of the account just signed in, so it can be picked again.
pub(crate) fn remember(home: &Home, kind: RunnerKind, id: &str, status: &Status) {
    let Status::Ready {
        account: email,
        plan,
        ..
    } = status
    else {
        return;
    };
    let Some(code) = kind_code(kind) else {
        return;
    };
    let card = AccountCard {
        id: id.to_owned(),
        kind: code,
        email: email.clone(),
        plan: plan.clone(),
    };
    if let Err(error) = PcStore::new(home).remember_account(&card) {
        eprintln!("dotori: the account just signed in was not kept: {error}");
    }
}

/// Removes the folder of a sign-in that never finished, unless it already holds an account.
/// Says whether it was removed.
pub(crate) fn abandon(home: &Home, id: &str) -> bool {
    !PcStore::new(home).has_account(id).unwrap_or(true)
        && std::fs::remove_dir_all(home.account(id)).is_ok()
}

/// Removes an account the owner no longer wants, with the folder it signed in with.
pub(crate) fn forget(home: &Home, id: &str) {
    if let Err(error) = PcStore::new(home).forget_account(id) {
        eprintln!("dotori: the account is still listed: {error}");
    }
    let _ = std::fs::remove_dir_all(home.account(id));
}

fn kind_code(kind: RunnerKind) -> Option<String> {
    match serde_json::to_value(kind) {
        Ok(serde_json::Value::String(code)) => Some(code),
        _ => None,
    }
}

/// Looks at the agent without a terminal. Anything it takes longer than a few seconds to answer
/// is `Failed`. The variables in `hidden` never reach it.
pub(crate) fn read(
    kind: RunnerKind,
    typed: Option<&Path>,
    account: Option<&Path>,
    hidden: &[String],
) -> Status {
    let agent = agent(kind);
    let program = program(agent, typed);
    let version = match version(kind, &program, account, hidden) {
        Ok(version) => version,
        Err(status) => return status,
    };
    match kind {
        RunnerKind::ClaudeCode => claude(&program, account, hidden, version),
        RunnerKind::Codex => codex(&program, account, hidden, version),
        RunnerKind::OpenCode => open_code(&program, account, hidden, version),
        RunnerKind::Pi | RunnerKind::Gemini | RunnerKind::Antigravity => {
            Status::Present { version }
        }
    }
}

fn open_code(program: &Path, account: Option<&Path>, hidden: &[String], version: String) -> Status {
    let output = match ask_open_code(program, account, hidden, &["auth", "list"], LIMIT) {
        Ok(output) => output,
        Err(error) => {
            eprintln!("dotori: opencode auth list: {error}");
            return Status::Failed;
        }
    };
    if !output.status.success() {
        eprintln!("dotori: opencode auth list ended with {}", output.status);
        return Status::Failed;
    }
    let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
    said.push_str(&String::from_utf8_lossy(&output.stderr));
    if open_code_signed_out(&said) {
        return Status::SignedOut { version };
    }
    Status::Ready {
        version,
        account: None,
        plan: None,
    }
}

fn ask_open_code(
    program: &Path,
    account: Option<&Path>,
    hidden: &[String],
    asked: &[&str],
    limit: Duration,
) -> std::io::Result<Output> {
    let answer = |first: &[&str]| {
        let mut command = account_command(RunnerKind::OpenCode, program, account, hidden);
        command.args(first).args(asked);
        run(command, limit)
    };
    let output = answer(&["--standalone"])?;
    if output.status.success() {
        return Ok(output);
    }
    answer(&[])
}

fn open_code_signed_out(said: &str) -> bool {
    if said.trim().is_empty()
        || said
            .to_lowercase()
            .contains("no authenticated integrations")
    {
        return true;
    }
    let counted = |noun: &str| {
        said.lines().find_map(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            words.windows(2).find_map(|pair| {
                pair[1]
                    .trim_end_matches('s')
                    .eq_ignore_ascii_case(noun)
                    .then(|| pair[0].parse::<usize>().ok())
                    .flatten()
            })
        })
    };
    counted("credential") == Some(0) && counted("environment").unwrap_or(0) == 0
}

fn claude(program: &Path, account: Option<&Path>, hidden: &[String], version: String) -> Status {
    let mut command = account_command(RunnerKind::ClaudeCode, program, account, hidden);
    command.args(["auth", "status", "--json"]);
    let output = run(command, LIMIT);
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

fn codex(program: &Path, account: Option<&Path>, hidden: &[String], version: String) -> Status {
    let mut command = account_command(RunnerKind::Codex, program, account, hidden);
    command.args(["login", "status"]);
    let output = run(command, LIMIT);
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

fn version(
    kind: RunnerKind,
    program: &Path,
    account: Option<&Path>,
    hidden: &[String],
) -> Result<String, Status> {
    let mut command = account_command(kind, program, account, hidden);
    command.arg("--version");
    let output = match run(command, LIMIT) {
        Ok(output) => output,
        Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            eprintln!("dotori: {} --version did not answer", program.display());
            return Err(Status::Failed);
        }
        Err(_) => return Err(Status::Missing),
    };
    if !output.status.success() {
        return Err(Status::Missing);
    }
    let said = String::from_utf8_lossy(&output.stdout);
    let line = said.lines().next().map(str::trim).ok_or(Status::Missing)?;
    match kind {
        RunnerKind::ClaudeCode => line.split_whitespace().next(),
        RunnerKind::Codex
        | RunnerKind::OpenCode
        | RunnerKind::Pi
        | RunnerKind::Gemini
        | RunnerKind::Antigravity => line.split_whitespace().last(),
    }
    .map(str::to_owned)
    .ok_or(Status::Missing)
}

fn run(mut command: Command, limit: Duration) -> std::io::Result<Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    detach(&mut command);
    let mut child = dotori_native::spawn(&mut command)?;
    let id = child.id();
    let stdout = collect(child.stdout.take());
    let stderr = collect(child.stderr.take());
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            signal_group(id, true);
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let rest = Duration::from_secs(1);
    Ok(Output {
        status,
        stdout: stdout.recv_timeout(rest).unwrap_or_default(),
        stderr: stderr.recv_timeout(rest).unwrap_or_default(),
    })
}

fn collect(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            let _ = sender.send(bytes);
        });
    }
    receiver
}

fn detach(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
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
        locked(&self.seen).clone()
    }

    /// Gives the agent the code the owner read from the browser.
    pub(crate) fn enter(&mut self, code: &str) -> Result<(), LoginTrouble> {
        let input = self.input.as_mut().ok_or(LoginTrouble::Failed)?;
        writeln!(input, "{}", code.trim())
            .and_then(|()| input.flush())
            .map_err(|error| {
                eprintln!("dotori: cannot give the agent the code: {error}");
                LoginTrouble::Failed
            })
    }

    pub(crate) fn finished(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }
}

impl Drop for Login {
    fn drop(&mut self) {
        if self.finished().is_some() {
            return;
        }
        signal_group(self.id, false);
        let stop = Instant::now() + GRACE;
        while Instant::now() < stop {
            if self.finished().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        signal_group(self.id, true);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn signal_group(id: u32, force: bool) {
    let mut kill = if cfg!(windows) {
        let mut kill = dotori_native::command("taskkill");
        kill.args(["/T", "/F", "/PID", &id.to_string()]);
        kill
    } else {
        let mut kill = dotori_native::command("kill");
        kill.args([
            if force { "-KILL" } else { "-TERM" },
            "--",
            &format!("-{id}"),
        ]);
        kill
    };
    let _ = dotori_native::status(
        kill.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    );
}

/// Why a sign-in did not start or a code did not reach the agent. What went wrong in detail goes
/// to the log, since the owner can act only on whether the agent is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoginTrouble {
    /// The agent's program is not where dotori looks for it.
    Missing,
    Failed,
}

/// Starts signing `account` in to `kind` without a terminal of its own. The variables in `hidden`
/// never reach the agent.
pub(crate) fn start(
    kind: RunnerKind,
    typed: Option<&Path>,
    account: Option<&Path>,
    hidden: &[String],
) -> Result<Login, LoginTrouble> {
    let agent = agent(kind);
    let program = program(agent, typed);
    let arguments: &[&str] = match kind {
        RunnerKind::ClaudeCode => &["auth", "login"],
        RunnerKind::Codex => &["login", "--device-auth"],
        RunnerKind::OpenCode | RunnerKind::Pi | RunnerKind::Gemini | RunnerKind::Antigravity => {
            eprintln!("dotori: {} signs in only in a terminal", agent.program());
            return Err(LoginTrouble::Failed);
        }
    };
    if let Some(account) = account {
        std::fs::create_dir_all(account).map_err(|error| {
            eprintln!("dotori: cannot make {}: {error}", account.display());
            LoginTrouble::Failed
        })?;
    }
    let mut command = account_command(kind, &program, account, hidden);
    command
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    detach(&mut command);
    let mut child = dotori_native::spawn(&mut command).map_err(|error| {
        eprintln!("dotori: cannot start {}: {error}", program.display());
        if error.kind() == std::io::ErrorKind::NotFound {
            LoginTrouble::Missing
        } else {
            LoginTrouble::Failed
        }
    })?;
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
            let mut lines = BufReader::new(stream);
            let mut line = Vec::new();
            loop {
                line.clear();
                if !matches!(lines.read_until(b'\n', &mut line), Ok(read) if read > 0) {
                    break;
                }
                let text = String::from_utf8_lossy(&line);
                locked(&seen).follow(text.trim_end_matches('\n'), agent);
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
        if let Some(url) = url_in(&line)
            && (is_sign_in(&url) || !self.url.as_deref().is_some_and(is_sign_in))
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
            let mut cut = self.said.len() - SAID;
            while !self.said.is_char_boundary(cut) {
                cut += 1;
            }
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

fn is_sign_in(url: &str) -> bool {
    ["oauth", "authorize", "device", "login"]
        .iter()
        .any(|word| url.contains(word))
}

fn url_in(line: &str) -> Option<String> {
    let start = line.find("https://").or_else(|| line.find("http://"))?;
    let url: String = line[start..]
        .chars()
        .take_while(|character| !character.is_whitespace() && *character != '"')
        .collect();
    Some(url.trim_end_matches(['.', ',', ')']).to_owned())
}

fn agent(kind: RunnerKind) -> CodingAgent {
    match kind {
        RunnerKind::ClaudeCode => CodingAgent::ClaudeCode,
        RunnerKind::Codex => CodingAgent::Codex,
        RunnerKind::OpenCode => CodingAgent::OpenCode,
        RunnerKind::Pi => CodingAgent::Pi,
        RunnerKind::Gemini => CodingAgent::Gemini,
        RunnerKind::Antigravity => CodingAgent::Antigravity,
    }
}

fn program(agent: CodingAgent, typed: Option<&Path>) -> PathBuf {
    typed
        .map(Path::to_path_buf)
        .or_else(|| agent.find())
        .unwrap_or_else(|| PathBuf::from(agent.program()))
}

fn account_command(
    kind: RunnerKind,
    program: &Path,
    account: Option<&Path>,
    hidden: &[String],
) -> Command {
    let mut command = dotori_native::command(program);
    for name in hidden {
        command.env_remove(name);
    }
    if let (Some(account), Some(variable)) = (account, agent(kind).account_variable()) {
        command.env(variable, account);
    }
    command
}

mod models;

#[cfg(test)]
#[path = "provider_status.test.rs"]
mod tests;
