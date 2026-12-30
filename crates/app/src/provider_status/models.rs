//! The models each coding agent offers, asked of the agent itself.

use std::fs::File;
use std::fs::OpenOptions;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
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
const ACP_VERSION: u64 = 1;
const AGY_APP_DATA_DIR: &str = "antigravity-cli";
const MAX_PROBE_FILE_BYTES: u64 = 2 << 20;

const AGY_PROBE_FILES: &[&[&str]] = &[
    &["antigravity-unified-session"],
    &["config", "config.json"],
    &["antigravity-cli", "settings.json"],
    &["antigravity-cli", "installation_id"],
    &["antigravity-cli", "antigravity-oauth-token"],
    &["antigravity-cli", "antigravity-oauth-token-unified"],
    &["antigravity-cli", "antigravity-oauth-token-unified-session"],
    &[
        "antigravity-cli",
        "cache",
        "antigravity-keyring-unavailable",
    ],
];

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
        RunnerKind::Antigravity => antigravity_models(program(agent, typed), account, hidden),
        RunnerKind::Gemini => gemini_models(program(agent, typed), account, hidden),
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

struct AntigravityProbe {
    root: PathBuf,
    cwd: PathBuf,
    gemini: PathBuf,
}

impl AntigravityProbe {
    fn prepare(source_gemini: Option<&Path>) -> std::io::Result<Self> {
        let root = std::env::temp_dir().join(format!(
            "dotori-agy-models-{}",
            uuid::Uuid::now_v7().simple()
        ));
        private_dir(&root)?;
        let probe = Self {
            cwd: root.join("cwd"),
            gemini: root.join("gemini"),
            root,
        };
        private_dir(&probe.cwd)?;
        private_dir(&probe.gemini)?;
        private_dir(&probe.gemini.join(AGY_APP_DATA_DIR))?;
        private_dir(&probe.gemini.join("config"))?;
        if let Some(source) = source_gemini {
            for segments in AGY_PROBE_FILES {
                let from = join_segments(source, segments);
                let to = join_segments(&probe.gemini, segments);
                copy_probe_file(&from, &to);
            }
        }
        Ok(probe)
    }
}

impl Drop for AntigravityProbe {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn join_segments(root: &Path, segments: &[&str]) -> PathBuf {
    segments
        .iter()
        .fold(root.to_path_buf(), |path, segment| path.join(segment))
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn copy_probe_file(from: &Path, to: &Path) {
    let Ok(file) = File::open(from) else {
        return;
    };
    let Ok(meta) = file.metadata() else {
        return;
    };
    if !meta.is_file() || meta.len() > MAX_PROBE_FILE_BYTES {
        return;
    }
    let mut bytes = Vec::new();
    if file
        .take(MAX_PROBE_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_PROBE_FILE_BYTES
    {
        return;
    }
    if let Some(parent) = to.parent()
        && private_dir(parent).is_err()
    {
        return;
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let Ok(mut target) = options.open(to) else {
        return;
    };
    if target.write_all(&bytes).is_err() {
        let _ = std::fs::remove_file(to);
        return;
    }
    if let Ok(modified) = meta.modified() {
        let _ = target.set_modified(modified);
    }
}

fn user_gemini_home(hidden: &[String]) -> Option<PathBuf> {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    if hidden.iter().any(|name| name == variable) {
        return None;
    }
    std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join(".gemini"))
}

fn antigravity_models(program: PathBuf, account: Option<&Path>, hidden: &[String]) -> Vec<Model> {
    antigravity_models_from(
        program,
        account,
        hidden,
        user_gemini_home(hidden).as_deref(),
    )
}

fn antigravity_models_from(
    program: PathBuf,
    account: Option<&Path>,
    hidden: &[String],
    source_gemini: Option<&Path>,
) -> Vec<Model> {
    let Ok(probe) = AntigravityProbe::prepare(source_gemini) else {
        return Vec::new();
    };
    let mut command = account_command(RunnerKind::Antigravity, &program, account, hidden);
    command
        .arg("acp")
        .arg("--gemini-dir")
        .arg(&probe.gemini)
        .arg("--app-data-dir")
        .arg(AGY_APP_DATA_DIR)
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    let cwd = probe.cwd.to_string_lossy().into_owned();
    let models = converse(command, move |stdin, answers, deadline| {
        ask_acp(stdin, answers, deadline, &cwd)
    });
    drop(probe);
    models
}

struct EmptyFolder(PathBuf);

impl EmptyFolder {
    fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "dotori-gemini-models-{}",
            uuid::Uuid::now_v7().simple()
        ));
        private_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for EmptyFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn gemini_models(program: PathBuf, account: Option<&Path>, hidden: &[String]) -> Vec<Model> {
    let Ok(folder) = EmptyFolder::new() else {
        return Vec::new();
    };
    let mut command = account_command(RunnerKind::Gemini, &program, account, hidden);
    command.arg("--acp").current_dir(&folder.0);
    let cwd = folder.0.to_string_lossy().into_owned();
    converse(command, move |stdin, answers, deadline| {
        ask_acp(stdin, answers, deadline, &cwd)
    })
}

fn ask_acp(
    stdin: &mut ChildStdin,
    answers: &mpsc::Receiver<serde_json::Value>,
    deadline: Instant,
    cwd: &str,
) -> Option<Vec<Model>> {
    let mut next = 0_u64;
    let mut ask = |stdin: &mut ChildStdin, method: &str, params: serde_json::Value| {
        next += 1;
        let id = next;
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        stdin.write_all(format!("{request}\n").as_bytes()).ok()?;
        loop {
            let left = deadline.checked_duration_since(Instant::now())?;
            let answer = answers.recv_timeout(left).ok()?;
            if answer.get("method").is_none()
                && answer.get("id").and_then(serde_json::Value::as_u64) == Some(id)
            {
                return answer.get("result").cloned();
            }
        }
    };
    let started = ask(
        stdin,
        "initialize",
        serde_json::json!({
            "protocolVersion": ACP_VERSION,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
            },
            "clientInfo": {
                "name": "dotori",
                "version": env!("CARGO_PKG_VERSION"),
            },
        }),
    )?;
    if started
        .get("protocolVersion")
        .and_then(serde_json::Value::as_u64)
        != Some(ACP_VERSION)
    {
        return None;
    }
    let opened = ask(
        stdin,
        "session/new",
        serde_json::json!({
            "cwd": cwd,
            "mcpServers": [],
        }),
    )?;
    Some(listed_acp_models(&opened))
}

fn listed_acp_models(result: &serde_json::Value) -> Vec<Model> {
    let listed = result
        .pointer("/models/availableModels")
        .and_then(serde_json::Value::as_array);
    if let Some(listed) = listed {
        return named_models(listed, "modelId");
    }
    let Some(options) = result
        .get("configOptions")
        .and_then(serde_json::Value::as_array)
    else {
        return Vec::new();
    };
    let Some(option) = options
        .iter()
        .find(|option| option.get("category").and_then(serde_json::Value::as_str) == Some("model"))
    else {
        return Vec::new();
    };
    let Some(offered) = option.get("options").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    named_models(
        offered.iter().flat_map(|entry| match entry.get("options") {
            Some(serde_json::Value::Array(grouped)) => grouped.as_slice(),
            _ => std::slice::from_ref(entry),
        }),
        "value",
    )
}

fn named_models<'a>(rows: impl IntoIterator<Item = &'a serde_json::Value>, id: &str) -> Vec<Model> {
    let mut models: Vec<Model> = Vec::new();
    for row in rows {
        let text = |name: &str| {
            row.get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
        };
        let Some(value) = text(id) else {
            continue;
        };
        if models.iter().any(|kept| kept.value == value) {
            continue;
        }
        models.push(Model {
            value: value.to_owned(),
            label: text("name").unwrap_or(value).to_owned(),
        });
    }
    models
}

#[cfg(test)]
#[path = "models.test.rs"]
mod tests;
