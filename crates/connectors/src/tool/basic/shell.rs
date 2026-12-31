//! The run_shell tool: running a command in the PC's shell and keeping the end of its output.

use std::collections::BTreeMap;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use dotori_core::lock::locked;
use dotori_core::tool::Told;
use dotori_mcp::routine::without;
use dotori_mcp::routine::without_cut;
use serde::Deserialize;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::task::JoinHandle;
use tokio::time;

use crate::askpass;
use crate::process::Tree;

use super::BasicTools;
use super::Lent;
use super::OUTPUT;

const DRAIN: Duration = Duration::from_secs(1);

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

struct Given {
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

    fn hide(&self, text: &str, cut: bool) -> String {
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

fn reading(from: impl AsyncRead + Unpin + Send + 'static) -> (Kept, JoinHandle<()>) {
    let kept: Kept = Arc::default();
    let filling = Arc::clone(&kept);
    let task = tokio::spawn(async move {
        let mut from = from;
        let mut buffer = [0u8; 8192];
        while let Ok(read) = from.read(&mut buffer).await {
            if read == 0 {
                break;
            }
            let mut kept = locked(&filling);
            kept.0.extend_from_slice(&buffer[..read]);
            if kept.0.len() > OUTPUT * 2 {
                let extra = kept.0.len() - OUTPUT;
                kept.0.drain(..extra);
                kept.1 = true;
            }
        }
    });
    (kept, task)
}

async fn drained(reading: Option<(Kept, JoinHandle<()>)>, given: &Given) -> String {
    let Some((kept, mut task)) = reading else {
        return String::new();
    };
    let ended = time::timeout(DRAIN, &mut task).await.is_ok();
    let (bytes, cut) = locked(&kept).clone();
    let text = given.hide(&console_text(&bytes, cut), cut);
    let mut shown = tail(&text);
    if cut && !shown.starts_with("(only the last part)") {
        shown = format!("(only the last part)\n{shown}");
    }
    if !ended {
        shown.push_str("\n(something the command left running still writes here)");
    }
    shown
}

fn tail(text: &str) -> String {
    if text.len() <= OUTPUT {
        return text.to_owned();
    }
    let mut start = text.len() - OUTPUT;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("(only the last part)\n{}", &text[start..])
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

    pub(super) async fn shell(&self, input: ShellInput) -> Result<String, Told> {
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
        let limit = input
            .seconds
            .map(Duration::from_secs)
            .unwrap_or(self.limit)
            .min(self.limit);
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
        let mut child = dotori_native::spawn_async(&mut command)
            .map_err(|error| format!("cannot run in {}: {error}", folder.display()))?;
        let mut tree = Tree(child.id());
        let stdout = child.stdout.take().map(reading);
        let stderr = child.stderr.take().map(reading);
        let status = match time::timeout(limit, child.wait()).await {
            Ok(status) => status.map_err(|error| error.to_string())?,
            Err(_) => {
                drop(tree);
                return Err(Told::from(format!(
                    "the command did not finish in {} seconds and was stopped. Its output so far:\n{}",
                    limit.as_secs(),
                    outputs(
                        &drained(stdout, &given).await,
                        &drained(stderr, &given).await
                    )
                )));
            }
        };
        tree.0 = None;
        let code = status.code().map_or_else(
            || String::from("none (stopped by a signal)"),
            |code| code.to_string(),
        );
        Ok(format!(
            "exit code: {code}\n{}",
            outputs(
                &drained(stdout, &given).await,
                &drained(stderr, &given).await
            )
        ))
    }
}

#[cfg(test)]
#[path = "shell.test.rs"]
mod tests;
