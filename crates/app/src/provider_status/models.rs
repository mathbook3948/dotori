//! The models each coding agent offers, asked of the agent itself.

use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::ChildStdin;
use std::process::Command;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use crate::settings::RunnerKind;

use super::account_command;
use super::agent;
use super::detach;
use super::program;
use super::run;
use super::signal_group;

const MODELS: Duration = Duration::from_secs(20);

const LIST_MODELS: &str = concat!(
    "{\"type\":\"control_request\",\"request_id\":\"dotori-models\",",
    "\"request\":{\"subtype\":\"list_models\"}}\n"
);

/// One model a coding agent offers for its model setting, as the agent lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Model {
    pub(crate) value: String,
    pub(crate) label: String,
}

/// The models an agent offers, read from the agent itself so the list matches what the login in
/// use can run. An agent that cannot list them gives none.
pub(crate) fn models(
    kind: RunnerKind,
    typed: Option<&Path>,
    account: Option<&Path>,
    hidden: &[String],
) -> Vec<Model> {
    let agent = agent(kind);
    match kind {
        RunnerKind::ClaudeCode => claude_models(program(agent, typed), account, hidden),
        RunnerKind::Codex => codex_models(program(agent, typed), account, hidden),
        RunnerKind::OpenCode => open_code_models(program(agent, typed), account, hidden),
        RunnerKind::Pi => pi_models(program(agent, typed), account, hidden),
        RunnerKind::Gemini | RunnerKind::Antigravity => Vec::new(),
    }
}

fn pi_models(program: PathBuf, account: Option<&Path>, hidden: &[String]) -> Vec<Model> {
    let mut command = account_command(RunnerKind::Pi, &program, account, hidden);
    command.arg("--list-models");
    let output = match run(command, MODELS) {
        Ok(output) => output,
        Err(error) => {
            eprintln!("dotori: pi models: {error}");
            return Vec::new();
        }
    };
    if !output.status.success() {
        return Vec::new();
    }
    let mut models: Vec<Model> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split_whitespace();
        let (Some(provider), Some(model)) = (fields.next(), fields.next()) else {
            continue;
        };
        if provider == "provider" && model == "model" {
            continue;
        }
        if !provider
            .chars()
            .any(|character| character.is_alphanumeric())
            || !model.chars().any(|character| character.is_alphanumeric())
        {
            continue;
        }
        let value = format!("{provider}/{model}");
        if models.iter().any(|kept| kept.value == value) {
            continue;
        }
        models.push(Model {
            label: value.clone(),
            value,
        });
    }
    models
}

fn open_code_models(program: PathBuf, account: Option<&Path>, hidden: &[String]) -> Vec<Model> {
    let mut command = account_command(RunnerKind::OpenCode, &program, account, hidden);
    command.args(["--standalone", "models"]);
    let output = match run(command, MODELS) {
        Ok(output) => output,
        Err(error) => {
            eprintln!("dotori: opencode models: {error}");
            return Vec::new();
        }
    };
    if !output.status.success() {
        return Vec::new();
    }
    let mut models: Vec<Model> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let value = line.trim();
        if value.is_empty() || models.iter().any(|kept| kept.value == value) {
            continue;
        }
        models.push(Model {
            value: value.to_owned(),
            label: value.to_owned(),
        });
    }
    models
}

fn claude_models(program: PathBuf, account: Option<&Path>, hidden: &[String]) -> Vec<Model> {
    let mut command = account_command(RunnerKind::ClaudeCode, &program, account, hidden);
    command.args([
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--strict-mcp-config",
        "--settings",
        "{\"disableAllHooks\":true}",
    ]);
    converse(command, |stdin, answers, deadline| {
        stdin.write_all(LIST_MODELS.as_bytes()).ok()?;
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            let answer = answers.recv_timeout(left).ok()?;
            if let Some(models) = claude_answer(&answer) {
                return Some(models);
            }
        }
    })
}

fn claude_answer(answer: &serde_json::Value) -> Option<Vec<Model>> {
    if answer.get("type").and_then(serde_json::Value::as_str) != Some("control_response")
        || answer
            .pointer("/response/subtype")
            .and_then(serde_json::Value::as_str)
            != Some("success")
    {
        return None;
    }
    let models = answer
        .pointer("/response/response/models")
        .and_then(serde_json::Value::as_array)?;
    Some(
        models
            .iter()
            .filter_map(|model| {
                let value = model.get("value")?.as_str()?.trim();
                if value.is_empty()
                    || value == "default"
                    || model.get("disabled").and_then(serde_json::Value::as_bool) == Some(true)
                {
                    return None;
                }
                let label = model
                    .get("displayName")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|label| !label.is_empty())
                    .unwrap_or(value);
                Some(Model {
                    value: value.to_owned(),
                    label: label.to_owned(),
                })
            })
            .collect(),
    )
}

fn codex_models(program: PathBuf, account: Option<&Path>, hidden: &[String]) -> Vec<Model> {
    let mut command = account_command(RunnerKind::Codex, &program, account, hidden);
    command.args([
        "-c",
        "approval_policy=never",
        "-c",
        "features.plugins=false",
        "app-server",
    ]);
    converse(command, ask_codex)
}

fn converse(
    mut command: Command,
    talk: impl FnOnce(
        &mut ChildStdin,
        &mpsc::Receiver<serde_json::Value>,
        Instant,
    ) -> Option<Vec<Model>>,
) -> Vec<Model> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    detach(&mut command);
    let mut child = match dotori_native::spawn(&mut command) {
        Ok(child) => child,
        Err(error) => {
            eprintln!("dotori: model list: {error}");
            return Vec::new();
        }
    };
    let group = child.id();
    let models = (|| {
        let stdout = child.stdout.take()?;
        let mut stdin = child.stdin.take()?;
        let (sender, answers) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(answer) = serde_json::from_str::<serde_json::Value>(&line)
                    && sender.send(answer).is_err()
                {
                    break;
                }
            }
        });
        talk(&mut stdin, &answers, Instant::now() + MODELS)
    })()
    .unwrap_or_default();
    signal_group(group, true);
    let _ = child.kill();
    let _ = child.wait();
    models
}

fn ask_codex(
    stdin: &mut ChildStdin,
    answers: &mpsc::Receiver<serde_json::Value>,
    deadline: Instant,
) -> Option<Vec<Model>> {
    let mut next = 0;
    let mut ask = |stdin: &mut ChildStdin, method: &str, params: serde_json::Value| {
        next += 1;
        let id = next;
        let request = serde_json::json!({ "id": id, "method": method, "params": params });
        stdin.write_all(format!("{request}\n").as_bytes()).ok()?;
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            let answer = answers.recv_timeout(left).ok()?;
            if answer.get("id").and_then(serde_json::Value::as_u64) == Some(id) {
                return answer.get("result").cloned();
            }
        }
    };
    ask(
        stdin,
        "initialize",
        serde_json::json!({
            "clientInfo": {
                "name": "dotori",
                "title": "Dotori",
                "version": env!("CARGO_PKG_VERSION"),
            },
        }),
    )?;
    stdin.write_all(b"{\"method\":\"initialized\"}\n").ok()?;
    let mut models = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..5 {
        let mut params = serde_json::json!({ "limit": 100, "includeHidden": false });
        if let Some(after) = &cursor {
            params["cursor"] = serde_json::Value::from(after.clone());
        }
        let Some(result) = ask(stdin, "model/list", params) else {
            break;
        };
        let (page, next) = listed_codex_models(&result);
        for model in page {
            if !models.iter().any(|kept: &Model| kept.value == model.value) {
                models.push(model);
            }
        }
        cursor = next;
        if cursor.is_none() {
            break;
        }
    }
    Some(models)
}

fn listed_codex_models(result: &serde_json::Value) -> (Vec<Model>, Option<String>) {
    let rows = result
        .get("data")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let models = rows
        .iter()
        .filter(|row| row.get("hidden").and_then(serde_json::Value::as_bool) != Some(true))
        .filter_map(|row| {
            let value = row
                .get("model")
                .or_else(|| row.get("id"))
                .and_then(serde_json::Value::as_str)?
                .trim()
                .to_owned();
            if value.is_empty() {
                return None;
            }
            let label = row
                .get("displayName")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|label| !label.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| value.clone());
            Some(Model { value, label })
        })
        .collect();
    let cursor = result
        .get("nextCursor")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    (models, cursor)
}

#[cfg(test)]
#[path = "models.test.rs"]
mod tests;
