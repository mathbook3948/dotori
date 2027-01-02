//! Where each tool of the main session works. The main session moves between the owner's PCs, so
//! a tool that touches a file, a program or an address of one PC must be told which PC that is.
//! Every tool is listed here, and [`unplaced`] finds one that is not or that takes a path without
//! its PC, so a new tool cannot forget that the owner has more than one.

use dotori_connectors::tool::basic::works_on_a_pc;
use dotori_core::tool::ToolSpec;
use dotori_mcp::browser::SCREENSHOT;
use dotori_mcp::browser::TOOLS as BROWSER_TOOLS;
use dotori_mcp::browser::UPLOAD;
use serde_json::Value;

use crate::desktop;
use crate::outbound::FETCH_URL;
use crate::topics;

/// The input that names the PC a call is for.
pub(crate) const PC: &str = "pc";
/// The input that names files, each with its own PC.
pub(crate) const FILES: &str = "files";

/// Where a tool works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Works {
    /// On the PC its call names, which it must while the owner has more than one.
    There,
    /// On the PC its call names, or on the one that runs the main session when it names none, as
    /// most addresses open from any PC.
    ThereOrHere,
    /// On a window of the PC its call names, which `desktop` finds.
    Desktop,
    /// In the browser of a PC, which `browser_route` picks.
    Browser,
    /// On what every PC has alike, such as the record, the memory or the web.
    Anywhere,
}

const ANYWHERE: [&str; 38] = [
    "add_fact",
    "answer_card",
    "ask_owner_to_add",
    "call_tool",
    "delegate",
    "edit_instructions",
    "edit_memory",
    "end_turn",
    "fetch_skill",
    "forget",
    "list_cards",
    "list_connectors",
    "list_jobs",
    "list_providers",
    "list_rooms",
    "list_routines",
    "list_vault",
    "read_connector",
    "read_memory",
    "read_room",
    "read_skill",
    "read_tools",
    "remove_connector",
    "remove_memory",
    "remove_routine",
    "remove_skill",
    "save_connector",
    "save_routine",
    "save_skill",
    "say",
    "say_to_job",
    "search_memory",
    "stop_job",
    topics::LIST,
    topics::READ,
    topics::SAY,
    topics::ADD,
    topics::REMOVE,
];

/// Where the tool `name` works, or nothing for one no one listed, such as a connector's.
pub(crate) fn works(name: &str) -> Option<Works> {
    match name {
        _ if works_on_a_pc(name) => Some(Works::There),
        FETCH_URL | SCREENSHOT => Some(Works::ThereOrHere),
        _ if desktop::is_desktop_tool(name) => Some(Works::Desktop),
        _ if BROWSER_TOOLS.contains(&name) => Some(Works::Browser),
        _ if ANYWHERE.contains(&name) => Some(Works::Anywhere),
        _ => None,
    }
}

/// Whether the tool `name` takes files for a card the owner answers, so each must say its PC
/// before the card shows.
pub(crate) fn asks_with_files(name: &str) -> bool {
    name == UPLOAD
}

/// What is wrong with the first of `specs` that says nothing of which PC it works on: it is not
/// listed here, or it takes a path or files and no `pc` beside them. A connector's tools are not
/// dotori's, so they are left out.
pub(crate) fn unplaced(specs: &[ToolSpec]) -> Option<String> {
    specs
        .iter()
        .filter(|spec| !spec.name.as_str().contains("__"))
        .find_map(|spec| {
            let name = spec.name.as_str();
            let Some(works) = works(name) else {
                return Some(format!(
                    "`{name}` is in no list of tool_place.rs: say there which PC it works on"
                ));
            };
            let schema: Value = serde_json::from_str(&spec.input_schema).ok()?;
            let has_pc = schema["properties"].get(PC).is_some();
            if works == Works::There && !has_pc {
                return Some(format!("`{name}` works on one PC but takes no `{PC}`"));
            }
            path_without_pc(&schema)
                .filter(|key| !PC_KNOWN_ANOTHER_WAY.contains(&(name, key.as_str())))
                .map(|key| format!("`{name}` takes `{key}` but not the PC it is on"))
        })
}

const PC_KNOWN_ANOTHER_WAY: [(&str, &str); 3] = [
    ("delegate", "folder"),
    ("read_skill", "file"),
    ("save_skill", "file"),
];

fn path_without_pc(schema: &Value) -> Option<String> {
    let fields = schema["properties"].as_object();
    if let Some(fields) = fields {
        let bare = fields.iter().find(|(key, field)| {
            let names_one = matches!(
                key.as_str(),
                "path"
                    | "paths"
                    | "file"
                    | "files"
                    | "folder"
                    | "folders"
                    | "directory"
                    | "dir"
                    | "file_path"
                    | "filename"
                    | "source"
                    | "destination"
                    | "output"
            );
            let holds_text = field["type"] == "string" || field["items"]["type"] == "string";
            names_one && holds_text && !fields.contains_key(PC)
        });
        if let Some((key, _)) = bare {
            return Some(key.clone());
        }
        if let Some(found) = fields.values().find_map(path_without_pc) {
            return Some(found);
        }
    }
    schema.get("items").and_then(path_without_pc)
}

#[cfg(test)]
#[path = "tool_place.test.rs"]
mod tests;
