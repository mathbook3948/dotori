//! The run_shell tool: running a command in the PC's shell and keeping the end of its output.

use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_core::lock::locked;
use dotori_core::tool::Running;
use dotori_core::tool::Told;
use dotori_core::tool::ToolOutput;
use dotori_mcp::routine::without;
use dotori_mcp::routine::without_cut;
use serde::Deserialize;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time;

use crate::askpass;

use super::BasicTools;
use super::Lent;
use super::OUTPUT;
use super::commands::End;
use super::commands::Waited;

const DRAIN: Duration = Duration::from_secs(1);
const ONLY_LAST: &str = "(only the last part)";

#[derive(Deserialize)]
pub(super) struct ShellInput {
    command: String,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    seconds: Option<u64>,
    #[serde(default)]
    vault: BTreeMap<String, String>,
}

/// The secrets a command of `input`, as the model called run_shell, asks for, each by its name.
pub fn asked_of_vault(input: &str) -> Vec<String> {
    let mut names: Vec<String> = serde_json::from_str::<ShellInput>(input)
        .map(|input| input.vault.into_values().collect())
        .unwrap_or_default();
    names.sort();
    names.dedup();
    names
}

/// What a command got from the vault.
#[derive(Debug)]
pub(super) struct Given {
    variables: Vec<(String, Lent)>,
}

impl Given {
    fn set(&self, command: &mut Command) -> Result<(), String> {
        for (variable, lent) in &self.variables {
            command.env(variable, lent.value.expose());
        }
        let [(variable, lent)] = self.variables.as_slice() else {
            return Ok(());
        };
        let program = dotori_native::own_program().map_err(|error| error.to_string())?;
        command
            .env(askpass::ANSWERS, variable)
            .env(askpass::HOSTS, lent.hosts.join(","))
            .env("SSH_ASKPASS_REQUIRE", "force");
        for asks in ["SSH_ASKPASS", "GIT_ASKPASS", "SUDO_ASKPASS"] {
            command.env(asks, &program);
        }
        match &lent.id {
            Some(id) => command.env(askpass::ID, id),
            None => command.env_remove(askpass::ID),
        };
        Ok(())
    }

    pub(super) fn hide(&self, text: &str, cut: bool) -> String {
        self.variables
            .iter()
            .map(|(_, lent)| lent.value.expose())
            .fold(text.to_owned(), |text, value| {
                let text = without(&text, value);
                if cut { without_cut(&text, value) } else { text }
            })
    }
}

fn variable_fits(name: &str) -> bool {
    let mut letters = name.bytes();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
        && letters.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !steers(&name.to_ascii_uppercase())
}

fn steers(name: &str) -> bool {
    ["DOTORI_", "LD_", "DYLD_", "BASH_FUNC_"]
        .iter()
        .any(|start| name.starts_with(start))
        || name.ends_with("_PROXY")
        || [
            "PATH",
            "IFS",
            "ENV",
            "BASH_ENV",
            "SHELL",
            "COMSPEC",
            "PROMPT_COMMAND",
            "PS4",
            "GIT_SSH_COMMAND",
        ]
        .contains(&name)
}

/// A command's two outputs, each headed with its length in characters so a reader can tell them
/// apart whatever they hold.
pub fn outputs(stdout: &str, stderr: &str) -> String {
    format!(
        "stdout ({} characters):\n{stdout}\nstderr ({} characters):\n{stderr}",
        stdout.chars().count(),
        stderr.chars().count()
    )
}

fn console_text(bytes: &[u8], cut: bool) -> String {
    let bytes = if cut {
        from_a_whole_character(bytes)
    } else {
        bytes
    };
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(error) if error.error_len().is_none() => String::from_utf8_lossy(bytes).into_owned(),
        Err(_) => local_text(bytes).unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned()),
    }
}

fn from_a_whole_character(bytes: &[u8]) -> &[u8] {
    let inside = bytes
        .iter()
        .take(3)
        .take_while(|byte| (0x80..0xC0).contains(*byte))
        .count();
    &bytes[inside..]
}

#[cfg(windows)]
fn local_text(bytes: &[u8]) -> Option<String> {
    dotori_native::console_text(bytes)
}

#[cfg(not(windows))]
fn local_text(_: &[u8]) -> Option<String> {
    None
}

#[cfg(windows)]
fn shell_command(line: &str) -> Command {
    let mut command = Command::from(dotori_native::command("cmd"));
    command.raw_arg(format!("/S /C \"{line}\""));
    command
}

#[cfg(not(windows))]
fn shell_command(line: &str) -> Command {
    let mut command = Command::from(dotori_native::command("sh"));
    command.arg("-c").arg(line);
    command
}

type Kept = Arc<Mutex<(Vec<u8>, bool)>>;

/// The end of what a command writes to one of its outputs, as it comes in.
#[derive(Clone, Debug)]
pub(super) struct Stream {
    kept: Kept,
    closed: watch::Receiver<bool>,
}

impl Stream {
    pub(super) fn of(from: Option<impl AsyncRead + Unpin + Send + 'static>) -> Self {
        let kept: Kept = Arc::default();
        let filling = Arc::clone(&kept);
        let (close, closed) = watch::channel(false);
        tokio::spawn(async move {
            if let Some(from) = from {
                keep_end(from, &filling).await;
            }
            let _ = close.send(true);
        });
        Self { kept, closed }
    }

    pub(super) fn so_far(&self, given: &Given) -> String {
        let (bytes, cut) = locked(&self.kept).clone();
        let text = given.hide(&console_text(&bytes, cut), cut);
        let shown = tail(&text);
        if cut && !shown.starts_with(ONLY_LAST) {
            format!("{ONLY_LAST}\n{shown}")
        } else {
            shown
        }
    }

    /// All of it once the command ended, without waiting long for what it left running.
    pub(super) async fn drained(&self, given: &Given) -> String {
        let mut closed = self.closed.clone();
        let ended = time::timeout(DRAIN, closed.wait_for(|closed| *closed))
            .await
            .is_ok();
        let mut shown = self.so_far(given);
        if !ended {
            shown.push_str("\n(something the command left running still writes here)");
        }
        shown
    }
}

async fn keep_end(mut from: impl AsyncRead + Unpin, kept: &Kept) {
    let mut buffer = [0u8; 8192];
    while let Ok(read) = from.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        let mut kept = locked(kept);
        kept.0.extend_from_slice(&buffer[..read]);
        if kept.0.len() > OUTPUT * 2 {
            let extra = kept.0.len() - OUTPUT;
            kept.0.drain(..extra);
            kept.1 = true;
        }
    }
}

fn tail(text: &str) -> String {
    if text.len() <= OUTPUT {
        return text.to_owned();
    }
    let mut start = text.len() - OUTPUT;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("{ONLY_LAST}\n{}", &text[start..])
}

impl BasicTools {
    async fn given(&self, asked: BTreeMap<String, String>) -> Result<Given, Told> {
        if asked.is_empty() {
            return Ok(Given {
                variables: Vec::new(),
            });
        }
        if let Some(odd) = asked.keys().find(|name| !variable_fits(name)) {
            return Err(Told::from(format!(
                "`{odd}` is not a name for an environment variable here"
            )));
        }
        let Some(vault) = self.vault.clone() else {
            return Err(Told::from("commands get nothing from the vault here"));
        };
        let variables = tokio::task::spawn_blocking(move || {
            asked
                .into_iter()
                .map(|(variable, name)| Ok((variable, vault.lend(&name)?)))
                .collect::<Result<_, Told>>()
        })
        .await
        .map_err(|error| error.to_string())??;
        Ok(Given { variables })
    }

    /// Runs the command of `input` to its end, stopping it once this PC's limit is over.
    pub(super) async fn shell(&self, input: ShellInput) -> Result<String, Told> {
        let limit = input
            .seconds
            .map_or(self.limit, Duration::from_secs)
            .min(self.limit);
        match self.start(input, Some(limit)).await?.end_within(None).await {
            End::Came(came) => came,
            End::GoesOn { so_far, .. } => Ok(so_far),
        }
    }

    /// Runs the command of `input`, and leaves it running when it takes longer than a call waits.
    pub(super) async fn shell_going_on(&self, input: ShellInput) -> Result<ToolOutput, Told> {
        let limit = input.seconds.map(Duration::from_secs);
        let started = self.start(input, limit).await?;
        match started.end_within(Some(self.patience)).await {
            End::Came(came) => came.map(ToolOutput::from),
            End::GoesOn { id, so_far: wrote } => Ok(ToolOutput {
                running: Some(Running {
                    id: id.clone(),
                    pc: None,
                }),
                ..Told::happened(format!(
                    "the command still runs after {} seconds and goes on by itself. Its output \
                     so far:\n{wrote}",
                    self.patience.as_secs()
                ))
                .next(format!(
                    "It is command {id}. How it ends comes to you by itself, even if you end your \
                     turn, so never sleep or look again just to wait for it. Go on with what does \
                     not need it, or end your turn. read_command shows its output and \
                     stop_command ends it."
                ))
                .into()
            }),
        }
    }

    async fn start(&self, input: ShellInput, limit: Option<Duration>) -> Result<Waited, Told> {
        if input.command.trim().is_empty() {
            return Err(Told::from("the command is empty"));
        }
        let given = self.given(input.vault).await?;
        let folder = match &input.folder {
            Some(folder) => self.resolve(folder)?,
            None => {
                tokio::fs::create_dir_all(&self.folder)
                    .await
                    .map_err(|error| format!("{}: {error}", self.folder.display()))?;
                self.folder.clone()
            }
        };
        let confinement = match &self.sandbox {
            Some(sandbox) => sandbox
                .ready()
                .await
                .map_err(|blocked| blocked.to_string())?
                .map(|found| (sandbox, found)),
            None => None,
        };
        let mut command = match confinement {
            Some((sandbox, found)) => sandbox.command(found, &input.command, &folder),
            None => shell_command(&input.command),
        };
        command
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(unix)]
        command.process_group(0);
        for hidden in &self.hidden_env {
            command.env_remove(hidden);
        }
        given.set(&mut command)?;
        let child = dotori_native::spawn_async(&mut command)
            .map_err(|error| format!("cannot run in {}: {error}", folder.display()))?;
        Ok(self.commands.start(&input.command, child, given, limit))
    }
}

#[cfg(test)]
#[path = "shell.test.rs"]
mod tests;
