//! What a coding agent does, as each protocol tells it, read as the [`Step`]s dotori shows the
//! owner. Only names and the words searched for are kept: never a command, code, or a path past
//! its file name.

use std::path::Path;

use dotori_core::sub_session::Step;
use serde_json::Value;

const WORDS_LONGEST: usize = 80;

/// A tool call of Claude Code, by the tool's name and its input.
pub(crate) fn of_claude(name: &str, input: &Value) -> Option<Step> {
    if let Some(tool) = name.strip_prefix("mcp__") {
        let (server, tool) = tool.split_once("__").unwrap_or(("", tool));
        return of_mcp(server, tool, input);
    }
    Some(match name {
        "WebSearch" => Step::Search(words(input.get("query"))?),
        "WebFetch" => Step::Open(site(input.get("url"))?),
        "Read" => Step::Read(file(input.get("file_path"))?),
        "Write" => Step::Write(file(input.get("file_path"))?),
        "Edit" | "MultiEdit" => Step::Change(file(input.get("file_path"))?),
        "NotebookEdit" => Step::Change(file(input.get("notebook_path"))?),
        "Grep" | "Glob" | "LS" => Step::Look,
        "Bash" | "BashOutput" | "KillShell" => Step::Run,
        _ => return None,
    })
}

/// An item of a Codex turn as it starts.
pub(crate) fn of_codex(item: &Value) -> Option<Step> {
    Some(match item.get("type").and_then(Value::as_str)? {
        "commandExecution" => Step::Run,
        "fileChange" => {
            let name = file(item.pointer("/changes/0/path"))?;
            let kind = item.pointer("/changes/0/kind");
            let kind = kind.and_then(|kind| kind.as_str().or_else(|| kind.get("type")?.as_str()));
            match kind {
                Some("add") => Step::Write(name),
                _ => Step::Change(name),
            }
        }
        "webSearch" => Step::Search(words(item.get("query"))?),
        "mcpToolCall" => {
            let text = |name: &str| item.get(name).and_then(Value::as_str).unwrap_or("");
            let input = item.get("arguments").unwrap_or(&Value::Null);
            of_mcp(text("server"), text("tool"), input)?
        }
        _ => return None,
    })
}

/// A tool call the Agent Client Protocol reports as it starts.
pub(crate) fn of_acp(call: &Value) -> Option<Step> {
    if let Some((server, tool, arguments)) = super::acp::antigravity_mcp(call) {
        return of_mcp(server, tool, arguments);
    }
    let input = call.get("rawInput").unwrap_or(&Value::Null);
    let at = || {
        file(call.pointer("/locations/0/path"))
            .or_else(|| file(input.get("path")))
            .or_else(|| file(input.get("file_path")))
            .or_else(|| file(input.get("filePath")))
    };
    let title = call.get("title").and_then(Value::as_str).unwrap_or("");
    match call.get("kind").and_then(Value::as_str).unwrap_or("other") {
        "read" => Some(at().map_or(Step::Look, Step::Read)),
        "edit" | "delete" | "move" => at().map(Step::Change),
        "search" => Some(Step::Look),
        "execute" => Some(Step::Run),
        "fetch" => site(input.get("url"))
            .map(Step::Open)
            .or_else(|| words(input.get("query")).map(Step::Search)),
        "think" | "switch_mode" => None,
        _ => of_dotori(dotori_tool(title)?, input),
    }
}

fn of_mcp(server: &str, tool: &str, input: &Value) -> Option<Step> {
    if server.is_empty() || server == "dotori" {
        return of_dotori(dotori_tool(tool)?, input);
    }
    let name = connector(server)?;
    let sought = words(input.get("query")).or_else(|| words(input.get("q")));
    Some(match sought {
        Some(words) => Step::Find(name, words),
        None => Step::Use(name),
    })
}

fn connector(server: &str) -> Option<String> {
    let name = server.strip_prefix("claude_ai_").unwrap_or(server);
    let name = name.split(['_', '-']).filter(|word| !word.is_empty());
    let name = name.collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

fn dotori_tool(named: &str) -> Option<&str> {
    const OWN: [&str; 4] = ["fetch_url", "read_document", "read_file", "search_memory"];
    let after = |own: &str| {
        named == own
            || named
                .strip_suffix(own)
                .is_some_and(|server| server.ends_with(['_', '/', '.', ':', ' ']))
    };
    OWN.into_iter().find(|own| after(own)).or_else(|| {
        let tool = named.rsplit(['/', '.', ':', ' ']).next().unwrap_or(named);
        let tool = tool.rsplit("__").next().unwrap_or(tool);
        browses(tool).then_some(tool)
    })
}

fn browses(tool: &str) -> bool {
    tool.ends_with("_page")
        || tool.ends_with("_tab")
        || matches!(
            tool,
            "run_in_browser" | "screenshot" | "act" | "fill" | "upload"
        )
}

fn of_dotori(tool: &str, input: &Value) -> Option<Step> {
    match tool {
        "fetch_url" => site(input.get("url")).map(Step::Open),
        "read_document" | "read_file" => file(input.get("path")).map(Step::Read),
        "search_memory" => Some(Step::Recall),
        tool if browses(tool) => Some(Step::Browse),
        _ => None,
    }
}

fn words(value: Option<&Value>) -> Option<String> {
    let words = value?.as_str()?.split_whitespace().collect::<Vec<_>>();
    if words.is_empty() {
        return None;
    }
    let words = words.join(" ");
    if words.chars().count() <= WORDS_LONGEST {
        return Some(words);
    }
    let kept: String = words.chars().take(WORDS_LONGEST - 1).collect();
    Some(format!("{}…", kept.trim_end()))
}

fn site(value: Option<&Value>) -> Option<String> {
    let url = reqwest::Url::parse(value?.as_str()?.trim()).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

fn file(value: Option<&Value>) -> Option<String> {
    let path = value?.as_str()?.trim();
    let name = path.rsplit(['/', '\\']).next()?;
    let name = Path::new(name).file_name()?.to_string_lossy();
    (!name.is_empty()).then(|| name.into_owned())
}

#[cfg(test)]
#[path = "steps.test.rs"]
mod tests;
