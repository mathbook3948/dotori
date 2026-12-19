//! The run_shell tool: running a command in the PC's shell and keeping the end of its output.

use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::task::JoinHandle;
use tokio::time;

use crate::process::Tree;

use super::BasicTools;
use super::OUTPUT;

const DRAIN: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
pub(super) struct ShellInput {
    command: String,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    seconds: Option<u64>,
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
            let mut kept = filling
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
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

async fn drained(reading: Option<(Kept, JoinHandle<()>)>) -> String {
    let Some((kept, mut task)) = reading else {
        return String::new();
    };
    let ended = time::timeout(DRAIN, &mut task).await.is_ok();
    let (bytes, cut) = kept
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let text = console_text(&bytes, cut);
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
    pub(super) async fn shell(&self, input: ShellInput) -> Result<String, String> {
        if input.command.trim().is_empty() {
            return Err(String::from("the command is empty"));
        }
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
        let mut child = dotori_native::spawn_async(&mut command)
            .map_err(|error| format!("cannot run in {}: {error}", folder.display()))?;
        let mut tree = Tree(child.id());
        let stdout = child.stdout.take().map(reading);
        let stderr = child.stderr.take().map(reading);
        let status = match time::timeout(limit, child.wait()).await {
            Ok(status) => status.map_err(|error| error.to_string())?,
            Err(_) => {
                drop(tree);
                return Err(format!(
                    "the command did not finish in {} seconds and was stopped. Its output so far:\n{}",
                    limit.as_secs(),
                    outputs(&drained(stdout).await, &drained(stderr).await)
                ));
            }
        };
        tree.0 = None;
        let code = status.code().map_or_else(
            || String::from("none (stopped by a signal)"),
            |code| code.to_string(),
        );
        Ok(format!(
            "exit code: {code}\n{}",
            outputs(&drained(stdout).await, &drained(stderr).await)
        ))
    }
}

#[cfg(test)]
#[path = "shell.test.rs"]
mod tests;
