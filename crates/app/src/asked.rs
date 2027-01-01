//! What a card that waits for the owner says, the same in the chat window and in a chat room.

use std::collections::BTreeSet;

use dotori_connectors::tool::basic::PURPOSE;
use dotori_connectors::tool::basic::VERSION;
use dotori_core::unseen;
use dotori_link::form;
use dotori_link::form::Closed;
use dotori_link::form::Entry;
use dotori_link::form::Form;
use dotori_link::form::Lent;
use dotori_link::window::AskFace;
use dotori_link::window::AskPart;
use dotori_link::window::AskRow;
use dotori_link::window::FormFace;
use dotori_link::window::FormField;
use dotori_mcp::fetch::Url;

use crate::desktop::ACT_ON_DESKTOP;
use crate::desktop::HIDDEN as ACT_HIDDEN;
use crate::desktop::shown as act_shown;
use crate::forget::CARRIERS_SHOWN;
use crate::forget::COUNTED;
use crate::forget::FACTS_SHOWN;
use crate::forget::FORGET;
use crate::forget::RECORDS_SHOWN;
use crate::main_tools::ADD_FACT;
use crate::main_tools::EDIT_INSTRUCTIONS;
use crate::main_tools::TOPIC;
use crate::main_tools::connector_changes;
use crate::main_tools::connector_shown;
use crate::main_tools::routine_shown;
use crate::permits::SUB_SESSION_ASK;
use crate::routines;
use crate::skill_tools;
use crate::skill_tools::Draft;
use crate::skill_tools::Shown;
use crate::topics;
use crate::words::words;
use dotori_mcp::browser::UPLOAD;
use dotori_mcp::skills;
use dotori_mcp::skills::MAIN;
use serde_json::Value;

pub(crate) const SHOWN_VALUE: usize = 600;
const INPUT: &str = "input";
const INDENT: &str = "    ";
const MARKED: &str = "  ";
const GOES_ON: &str = "| ";
const SKILL_NAME: &str = "skill_name";
const SKILL_DESCRIPTION: &str = "skill_description";
const SKILL_SOURCE: &str = "skill_source";
const SKILL_FILES: &str = "skill_files";
const HIDDEN_FIELDS: [&str; 3] = ["records", "carriers", "facts"];
const SHELL_HIDDEN: [&str; 2] = ["seconds", "pc"];
const FILE_HIDDEN: [&str; 2] = [VERSION, "pc"];
const UPLOAD_HIDDEN: [&str; 2] = ["ref", "drop"];
const INSTRUCTIONS_HIDDEN: [&str; 1] = [TOPIC];
const ROUTINE_HIDDEN: [&str; 2] = [routine_shown::ASKED, routine_shown::SAVED];
const CONNECTOR_HIDDEN: [&str; 6] = [
    connector_shown::ASKED,
    connector_shown::SAVED,
    connector_shown::BASE_HASH,
    "connector_kind",
    "connector_tools",
    "connector_test",
];
const FACT: &str = "fact";
const FACT_ABOUT: &str = "fact_about";

/// Whether `tool` is one of dotori's own, whose card says what it does without naming the tool.
pub(crate) fn is_own(tool: &str) -> bool {
    matches!(
        tool,
        "run_shell"
            | "write_file"
            | "edit_file"
            | FORGET
            | UPLOAD
            | ACT_ON_DESKTOP
            | ADD_FACT
            | EDIT_INSTRUCTIONS
            | routines::ADD
            | routines::EDIT
            | connector_changes::ADD
            | connector_changes::EDIT
            | connector_changes::REMOVE
            | SUB_SESSION_ASK
    ) || is_skill_tool(tool)
}

/// Whether a card shows what `tool` returned once it ran. dotori's own tools and the browser
/// tools answer the model, as with a file's new version or the page as the model reads it, so
/// their cards show only how the call ended. A command shows its output, and another server's
/// tool what that server answered.
pub(crate) fn shows_output(tool: &str) -> bool {
    tool == "run_shell" || !(is_own(tool) || dotori_mcp::browser::TOOLS.contains(&tool))
}

/// Whether `tool` is one that saves, changes or removes a skill.
pub(crate) fn is_skill_tool(tool: &str) -> bool {
    skill_tools::TOOLS.contains(&tool)
}

/// One file of a skill besides `SKILL.md`, as a card names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillFile {
    pub(crate) path: String,
    /// How the file changes in a skill that is replaced or edited.
    pub(crate) shown: Option<Shown>,
}

/// A skill call as its card shows it: what the skill is for, never the instructions it gives
/// the model, so it reads as short as every other card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillCard {
    pub(crate) name: String,
    pub(crate) description: String,
    /// The other files of a new skill, and for a skill that is replaced or edited only those
    /// that change.
    pub(crate) files: Vec<SkillFile>,
    pub(crate) source: Option<String>,
    /// The origin the skill is bound to, if it is bound to one.
    pub(crate) origin: Option<String>,
}

/// The card of a call to a skill tool, once `Drafted` worked out what it saves. A call as the
/// model made it, as an earlier conversation shows it, has no such card.
pub(crate) fn skill_card(tool: &str, input: &str) -> Option<SkillCard> {
    if !is_skill_tool(tool) {
        return None;
    }
    let draft: Draft = serde_json::from_str(input).ok()?;
    if tool != skill_tools::REMOVE {
        skills::parse(&draft.name, draft.files.clone()).ok()?;
    }
    let other = |path: &str| path != MAIN;
    let files = if !draft.edits.is_empty() {
        let changed: BTreeSet<&str> = draft.edits.iter().map(|edit| edit.file.as_str()).collect();
        changed
            .into_iter()
            .filter(|path| other(path))
            .map(|path| SkillFile {
                path: path.to_owned(),
                shown: Some(Shown::Changed),
            })
            .collect()
    } else if !draft.changes.is_empty() {
        draft
            .changes
            .iter()
            .filter(|change| other(&change.path))
            .map(|change| SkillFile {
                path: change.path.clone(),
                shown: Some(change.shown),
            })
            .collect()
    } else {
        draft
            .files
            .iter()
            .filter(|entry| other(&entry.path))
            .map(|entry| SkillFile {
                path: entry.path.clone(),
                shown: None,
            })
            .collect()
    };
    Some(SkillCard {
        name: draft.name,
        description: draft.description,
        files,
        source: draft.source,
        origin: draft.origin,
    })
}

/// How a file of a skill that is replaced changes, in the owner's words.
pub(crate) fn shown_word(shown: Shown) -> &'static str {
    let chat = &words().chat;
    match shown {
        Shown::Added => chat.skill_added,
        Shown::Changed => chat.skill_changed,
        Shown::Removed => chat.skill_removed,
    }
}

fn skill_fields(card: &SkillCard) -> Vec<(String, String)> {
    let mut described = card.description.clone();
    if let Some(origin) = &card.origin {
        described.push('\n');
        described.push_str(&(words().chat.skill_origin_note)(origin));
    }
    let mut fields = vec![
        (String::from(SKILL_NAME), card.name.clone()),
        (String::from(SKILL_DESCRIPTION), described),
    ];
    if let Some(source) = &card.source {
        fields.push((String::from(SKILL_SOURCE), source.clone()));
    }
    if !card.files.is_empty() {
        let lines: Vec<String> = card
            .files
            .iter()
            .map(|file| match file.shown {
                Some(shown) => format!("{} ({})", file.path, shown_word(shown)),
                None => file.path.clone(),
            })
            .collect();
        fields.push((String::from(SKILL_FILES), lines.join("\n")));
    }
    fields
}

/// The label a field of a waiting call shows under, in the owner's words where dotori knows the
/// field.
pub(crate) fn field_label(key: &str) -> &str {
    let chat = &words().chat;
    match key {
        PURPOSE => chat.purpose_field,
        "command" => chat.command_field,
        "vault" => chat.vault_field,
        "folder" => chat.folder_field,
        "path" => chat.path_field,
        "title" => chat.title_field,
        "url" => chat.url_field,
        "code" => chat.code_field,
        "files" => chat.files_field,
        "site" => chat.site_field,
        "content" | "body" | "text" => chat.content_field,
        "to" | "recipient" | "recipients" => chat.to_field,
        "cc" => chat.cc_field,
        "bcc" => chat.bcc_field,
        "subject" => chat.subject_field,
        "message" => chat.message_field,
        "name" => chat.skill_name_field,
        "description" => chat.skill_description_field,
        "channel" => chat.channel_field,
        "query" => chat.query_field,
        "date" => chat.date_field,
        "time" => chat.time_field,
        "old" => chat.old_field,
        "new" => chat.new_field,
        "all" => chat.all_field,
        act_shown::ACT => chat.action_field,
        act_shown::TEXT => chat.text_field,
        SKILL_NAME => chat.skill_name_field,
        SKILL_DESCRIPTION => chat.skill_description_field,
        SKILL_SOURCE => chat.skill_source_field,
        SKILL_FILES => chat.skill_files_field,
        FACTS_SHOWN => chat.facts_shown_field,
        FACT => chat.fact_field,
        FACT_ABOUT => chat.fact_about_field,
        RECORDS_SHOWN => chat.records_shown_field,
        CARRIERS_SHOWN => chat.carriers_shown_field,
        COUNTED => chat.counted_field,
        routine_shown::NAME => chat.routine_name_field,
        routine_shown::SCHEDULE => chat.routine_schedule_field,
        routine_shown::DESCRIPTION => chat.routine_description_field,
        routine_shown::DELIVER => chat.routine_deliver_field,
        routine_shown::SECRETS => chat.routine_secrets_field,
        routine_shown::TOOLS => chat.routine_tools_field,
        routine_shown::HOSTS => chat.routine_hosts_field,
        connector_shown::NAME => chat.connector_name_field,
        connector_shown::DESCRIPTION => chat.connector_description_field,
        connector_shown::ACCESS => chat.connector_access_field,
        connector_shown::HOSTS => chat.connector_hosts_field,
        connector_shown::SECRETS => chat.connector_secrets_field,
        connector_shown::NOTE => chat.connector_note_field,
        INPUT => chat.input_field,
        "job" => chat.job_field,
        "details" => chat.details_field,
        "paths" => chat.paths_field,
        other => other,
    }
}

/// Formats vault secret grants for a card without repeating hosts already shown on the card or
/// repeating a secret name that is itself the single host.
pub(crate) fn vault_lines(lent: &[Lent], shown_hosts: &[String]) -> Vec<String> {
    let chat = &words().chat;
    lent.iter()
        .map(|item| {
            if same_hosts(&item.hosts, shown_hosts) {
                item.name.clone()
            } else if item.hosts.len() == 1 && item.hosts[0].eq_ignore_ascii_case(&item.name) {
                (chat.form_hosts)(&item.hosts[0])
            } else {
                (chat.grant_line)(&item.name, &item.hosts.join(", "))
            }
        })
        .collect()
}

fn same_hosts(a: &[String], b: &[String]) -> bool {
    !a.is_empty()
        && !b.is_empty()
        && a.iter()
            .all(|host| b.iter().any(|other| host.eq_ignore_ascii_case(other)))
        && b.iter()
            .all(|host| a.iter().any(|other| host.eq_ignore_ascii_case(other)))
}

fn routine_tool_name(tool: &str) -> String {
    if let Some(label) = (words().chat.routine_tool_label)(tool) {
        return label.to_owned();
    }
    if let Some((server, action)) = tool.split_once("__") {
        return format!("{server} ({action})");
    }
    tool.to_owned()
}

fn routine_tools(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| match item {
                    Value::String(name) => Value::String(routine_tool_name(&name)),
                    other => other,
                })
                .collect(),
        ),
        other => other,
    }
}

fn connector_access(value: Value) -> Value {
    let chat = &words().chat;
    match value {
        Value::String(level) => Value::String(
            match level.as_str() {
                connector_changes::access::READ_ONLY => chat.connector_access_read_only,
                connector_changes::access::WRITE => chat.connector_access_write,
                connector_changes::access::READ_WRITE => chat.connector_access_read_write,
                other => other,
            }
            .to_owned(),
        ),
        other => other,
    }
}

fn placed(value: Value) -> Value {
    match value {
        Value::Array(files) => files
            .into_iter()
            .map(|file| match (file["path"].as_str(), file["pc"].as_str()) {
                (Some(path), Some(pc)) => Value::from(format!("{path} ({pc})")),
                (Some(path), None) => Value::from(path),
                _ => file,
            })
            .collect(),
        other => other,
    }
}

fn named(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Array(items) => items
            .into_iter()
            .map(|item| match item.get("name") {
                Some(name @ serde_json::Value::String(_)) => name.clone(),
                _ => item,
            })
            .collect(),
        other => other,
    }
}

/// The fields of a waiting call as the card shows them, and whether any was shortened, with
/// every character that hides or reorders text written out where it sits. An erase
/// shows what the facts and records say, not their numbers, a command leaves out how long it
/// may run, and a file change leaves out the version it was made against. A fact shows what it
/// says first and then the names of what it is about, and a change to the instructions only the
/// parts it names.
pub(crate) fn asked_fields(tool: &str, input: &str, whole: bool) -> (Vec<(String, String)>, bool) {
    let hidden: &[&str] = match tool {
        FORGET => &HIDDEN_FIELDS,
        "run_shell" => &SHELL_HIDDEN,
        "write_file" | "edit_file" => &FILE_HIDDEN,
        UPLOAD => &UPLOAD_HIDDEN,
        ACT_ON_DESKTOP => &ACT_HIDDEN,
        routines::ADD | routines::EDIT => &ROUTINE_HIDDEN,
        connector_changes::ADD | connector_changes::EDIT | connector_changes::REMOVE => {
            &CONNECTOR_HIDDEN
        }
        EDIT_INSTRUCTIONS => &INSTRUCTIONS_HIDDEN,
        _ => &[crate::pc_connectors::ON],
    };
    let skilled = skill_card(tool, input).map(|card| skill_fields(&card));
    let fields: Vec<(String, String)> = match serde_json::from_str::<Value>(input) {
        _ if skilled.is_some() => skilled.unwrap_or_default(),
        Ok(Value::Object(fields))
            if tool == FORGET
                && !fields.contains_key(FACTS_SHOWN)
                && !fields.contains_key(RECORDS_SHOWN) =>
        {
            let counted = |key: &str| {
                fields
                    .get(key)
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len)
            };
            vec![(
                String::from(COUNTED),
                (words().chat.erase_count)(counted("facts"), counted("records")),
            )]
        }
        Ok(Value::Object(fields)) => fields
            .into_iter()
            .filter(|(key, _)| !hidden.contains(&key.as_str()))
            .map(|(key, value)| match (tool, key.as_str()) {
                (ADD_FACT, "about") => (shown_key(tool, key), named(value)),
                (topics::SAY | UPLOAD, "files") => (key, placed(value)),
                (routines::ADD | routines::EDIT, routine_shown::TOOLS) => {
                    (key, routine_tools(value))
                }
                (connector_changes::ADD | connector_changes::EDIT, connector_shown::ACCESS) => {
                    (key, connector_access(value))
                }
                _ => (shown_key(tool, key), value),
            })
            .filter(|(key, value)| {
                (tool != EDIT_INSTRUCTIONS || value.as_str() != Some(""))
                    && (tool != "edit_file" || key != "all" || value != &Value::Bool(false))
            })
            .map(|(key, value)| {
                let shown = match value {
                    _ if is_empty(&value) => String::from(words().chat.empty_value),
                    Value::String(text) => text,
                    Value::Bool(flag) => String::from(if flag {
                        words().chat.yes_value
                    } else {
                        words().chat.no_value
                    }),
                    Value::Array(items) if items.iter().all(Value::is_string) => items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n"),
                    other => readable(&other, Some(words().chat.empty_value)),
                };
                (key, shown)
            })
            .collect(),
        _ => vec![(String::from(INPUT), readable_text(input))],
    };
    let mut cut = false;
    let (purpose, rest): (Vec<_>, Vec<_>) = fields
        .into_iter()
        .partition(|(key, _)| key == PURPOSE || key == FACT);
    let fields = purpose
        .into_iter()
        .chain(rest)
        .map(|(key, value)| {
            let (shown, shortened) = shown_value(&unseen::shown(&value), whole);
            cut |= shortened;
            (unseen::shown(&key).into_owned(), shown)
        })
        .collect();
    (fields, cut)
}

/// `text` as a card shows what a tool returned: JSON that holds an object or a list as indented
/// lines, with `name: value` for each field, a name alone above what it holds, `- ` before each
/// item of a list, and no empty values. Anything else stays as it is.
pub(crate) fn readable_text(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Ok(value @ (Value::Object(_) | Value::Array(_))) => readable(&value, None),
        _ => text.to_owned(),
    }
}

fn readable(value: &Value, empty: Option<&str>) -> String {
    let mut lines = Vec::new();
    readable_lines(value, "", empty, &mut lines);
    lines.join("\n")
}

fn readable_lines(value: &Value, pad: &str, empty: Option<&str>, lines: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                match value {
                    _ if is_empty(value) => {
                        lines.extend(empty.map(|word| format!("{pad}{key}: {word}")));
                    }
                    Value::Array(items) if items.iter().all(|item| scalar(item).is_some()) => {
                        let items: Vec<String> = items.iter().filter_map(scalar).collect();
                        lines.push(format!("{pad}{key}: {}", items.join(", ")));
                    }
                    Value::Object(_) | Value::Array(_) => {
                        lines.push(format!("{pad}{key}"));
                        readable_lines(value, &format!("{pad}{INDENT}"), empty, lines);
                    }
                    other => said(&format!("{pad}{key}: "), other, pad, lines),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                if is_empty(item) {
                    lines.extend(empty.map(|word| format!("{pad}- {word}")));
                    continue;
                }
                let mut held = Vec::new();
                readable_lines(item, &format!("{pad}{MARKED}"), empty, &mut held);
                if let Some(first) = held.first_mut() {
                    *first = format!("{pad}- {}", first.trim_start());
                }
                lines.extend(held);
            }
        }
        other => said(pad, other, pad, lines),
    }
}

fn said(head: &str, value: &Value, pad: &str, lines: &mut Vec<String>) {
    let Some(text) = scalar(value) else {
        return;
    };
    let mut rows = text.lines();
    lines.push(format!("{head}{}", rows.next().unwrap_or_default()));
    lines.extend(rows.map(|row| format!("{pad}{INDENT}{GOES_ON}{row}")));
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        Value::String(_) | Value::Number(_) | Value::Bool(_) => false,
    }
}

fn shown_key(tool: &str, key: String) -> String {
    let shown = match (tool, key.as_str()) {
        (ADD_FACT, "text") => FACT,
        (ADD_FACT, "about") => FACT_ABOUT,
        (EDIT_INSTRUCTIONS, "from") => "old",
        (EDIT_INSTRUCTIONS, "to") => "new",
        _ => return key,
    };
    String::from(shown)
}

fn shown_value(value: &str, whole: bool) -> (String, bool) {
    let mut lines: Vec<&str> = Vec::new();
    for line in value.lines() {
        if line.trim().is_empty() && lines.last().is_some_and(|last| last.trim().is_empty()) {
            continue;
        }
        lines.push(line);
    }
    let joined = lines.join("\n");
    let total = joined.chars().count();
    if whole || total <= SHOWN_VALUE {
        return (joined, false);
    }
    let cut: String = joined.chars().take(SHOWN_VALUE).collect();
    (format!("{cut}\n{}", (words().chat.cut_note)(total)), true)
}

/// Whether the field `key` of a call holds code, as a command or a file's text.
pub(crate) fn is_code(key: &str) -> bool {
    matches!(key, "command" | "content" | "old" | "new" | "code")
}

/// The card for a call to `tool` with `input` as a phone shows it: its title, a row naming another
/// app's tool, then the rows of all it would do, so nothing the owner allows is out of the card.
/// A call to act on the screen that points at a spot is answered in the chat window on a PC, so it
/// is not answerable here. `pc` is the PC the call acts on, if it acts on one.
pub(crate) fn face(tool: &str, input: &str, pc: Option<&str>) -> AskFace {
    faced(tool, asked_fields(tool, input, true), input, pc)
}

/// [`face`] with long values cut short, for a chat room whose messages have a most length.
pub(crate) fn short_face(tool: &str, input: &str, pc: Option<&str>) -> AskFace {
    faced(tool, asked_fields(tool, input, false), input, pc)
}

fn part(tool: &str, key: &str) -> Option<AskPart> {
    match key {
        PURPOSE | FACTS_SHOWN | COUNTED | act_shown::ACT => Some(AskPart::Lead),
        _ if tool == FORGET => Some(AskPart::Records),
        SKILL_NAME | connector_shown::NAME => Some(AskPart::CodeName),
        routine_shown::NAME => Some(AskPart::Name),
        SKILL_DESCRIPTION | connector_shown::DESCRIPTION | routine_shown::DESCRIPTION => {
            Some(AskPart::About)
        }
        SKILL_SOURCE | SKILL_FILES => Some(AskPart::Paths),
        _ => None,
    }
}

fn faced(
    tool: &str,
    (fields, cut): (Vec<(String, String)>, bool),
    input: &str,
    pc: Option<&str>,
) -> AskFace {
    let named = (!is_own(tool)).then(|| AskRow {
        label: String::from(words().chat.tool_row),
        value: tool.replacen("__", " ", 1),
        code: false,
        part: Some(AskPart::Tool),
    });
    let rows = named
        .into_iter()
        .chain(fields.into_iter().map(|(key, value)| AskRow {
            label: field_label(&key).to_owned(),
            code: is_code(&key),
            part: part(tool, &key),
            value,
        }))
        .collect();
    let spot = tool == ACT_ON_DESKTOP
        && serde_json::from_str::<Value>(input)
            .is_ok_and(|input| input.get(crate::desktop::shown::SPOT).is_some());
    AskFace {
        title: String::from(title(tool)),
        settled: String::from(settled_title(tool)),
        rows,
        cut,
        answerable: !spot,
        pc: pc.map(str::to_owned),
    }
}

/// The question a card asks about a call to `tool` that waits, such as whether to erase memories.
pub(crate) fn title(tool: &str) -> &'static str {
    let chat = &words().chat;
    match tool {
        "write_file" => chat.asking_to_write_file,
        "edit_file" => chat.asking_to_edit_file,
        FORGET => chat.asking_to_erase,
        skill_tools::ADD => chat.asking_to_add_skill,
        skill_tools::EDIT => chat.asking_to_edit_skill,
        skill_tools::REMOVE => chat.asking_to_remove_skill,
        skill_tools::FETCH => chat.asking_to_fetch_skill,
        UPLOAD => chat.asking_to_upload,
        ACT_ON_DESKTOP => chat.asking_to_act,
        ADD_FACT => chat.asking_to_remember,
        EDIT_INSTRUCTIONS => chat.asking_to_change_instructions,
        routines::ADD => chat.asking_to_add_routine,
        routines::EDIT => chat.asking_to_change_routine,
        connector_changes::ADD => chat.asking_to_add_connector,
        connector_changes::EDIT => chat.asking_to_edit_connector,
        connector_changes::REMOVE => chat.asking_to_remove_connector,
        SUB_SESSION_ASK => chat.asking_in_sub_session,
        _ => chat.asking,
    }
}

/// What the card of a call to `tool` is titled once it no longer asks: the name of what was asked
/// for, whatever came of it.
pub(crate) fn settled_title(tool: &str) -> &'static str {
    let chat = &words().chat;
    match tool {
        "run_shell" => chat.asked_to_run,
        "write_file" => chat.asked_to_write_file,
        "edit_file" => chat.asked_to_edit_file,
        FORGET => chat.asked_to_erase,
        skill_tools::ADD => chat.asked_to_add_skill,
        skill_tools::EDIT => chat.asked_to_edit_skill,
        skill_tools::REMOVE => chat.asked_to_remove_skill,
        skill_tools::FETCH => chat.asked_to_fetch_skill,
        UPLOAD => chat.asked_to_upload,
        ACT_ON_DESKTOP => chat.asked_to_act,
        ADD_FACT => chat.asked_to_remember,
        EDIT_INSTRUCTIONS => chat.asked_to_change_instructions,
        routines::ADD => chat.asked_to_add_routine,
        routines::EDIT => chat.asked_to_change_routine,
        connector_changes::ADD => chat.asked_to_add_connector,
        connector_changes::EDIT => chat.asked_to_edit_connector,
        connector_changes::REMOVE => chat.asked_to_remove_connector,
        SUB_SESSION_ASK => chat.asked_in_sub_session,
        _ => chat.asked,
    }
}

/// The title of a card that asks the owner to type, or to allow, something dotori keeps.
pub(crate) fn form_title(form: &Form) -> String {
    match form {
        Form::Secret { name, login, .. } => (words().chat.form_title)(name, *login),
        Form::Connector { name, .. } => (words().chat.connector_title)(name),
    }
}

/// What a card says once its call no longer waits.
pub(crate) fn lapsed() -> &'static str {
    words().chat.expired
}

/// The title of a card that asks to log in with a kept account.
pub(crate) fn log_in_title(host: &str, site: &str) -> String {
    (words().chat.log_in_with_kept)(host, site)
}

/// Where a log-in card's account goes, and that the model never sees its password.
pub(crate) fn log_in_note(subject: &str, host: &str, path: &str) -> String {
    (words().chat.log_in_note)(subject, host, path)
}

/// `address` cut to fit one line of a field. Its scheme and host are always whole, so the owner
/// sees where it goes; only a long path is cut.
pub(crate) fn short_url(address: &str) -> String {
    const SHOWN: usize = 56;
    let Ok(url) = Url::parse(address) else {
        return address.to_owned();
    };
    let origin = url.origin().ascii_serialization();
    let mut rest = url.path().to_owned();
    if let Some(query) = url.query() {
        rest.push('?');
        rest.push_str(query);
    }
    let room = SHOWN.saturating_sub(origin.chars().count()).max(2);
    if rest.chars().count() <= room {
        return format!("{origin}{rest}");
    }
    let cut: String = rest.chars().take(room - 1).collect();
    format!("{origin}{cut}…")
}

#[cfg(test)]
#[path = "asked.test.rs"]
mod tests;

/// The label of a form card's field, by its key.
pub(crate) fn form_field_label(key: &str) -> &'static str {
    let chat = &words().chat;
    match key {
        form::ID => chat.login_name,
        form::PASSWORD => chat.login_secret,
        _ => chat.form_value,
    }
}

/// The lines under a form card's title: where a secret goes, or a connector's address.
pub(crate) fn form_lines(form: &Form) -> Vec<String> {
    let chat = &words().chat;
    match form {
        Form::Secret {
            hosts,
            replaces,
            commands,
            ..
        } => {
            let shown = hosts.join(", ");
            let mut lines = vec![match (commands, hosts.is_empty()) {
                (true, true) => String::from(chat.form_commands),
                (true, false) => (chat.form_commands_at)(&shown),
                (false, _) => (chat.form_hosts)(&shown),
            }];
            if let Some(old) = replaces {
                lines.push(if old == hosts || old.is_empty() {
                    String::from(chat.form_replaces_same)
                } else {
                    (chat.form_replaces)(&old.join(", "))
                });
            }
            lines
        }
        Form::Connector { address, .. } => vec![short_url(address)],
    }
}

/// How a form card reads once it is answered.
pub(crate) fn form_came(form: &Form, closed: &Closed) -> String {
    let chat = &words().chat;
    match (form, closed) {
        (Form::Secret { name, login, .. }, Closed::Kept) => (chat.form_kept)(name, *login),
        (Form::Connector { name, .. }, Closed::Kept) => (chat.connector_kept)(name),
        (Form::Connector { .. }, Closed::Failed { .. }) => String::from(chat.connector_failed),
        (_, Closed::Later) => String::from(chat.chose_later),
        (_, Closed::Lapsed) => (chat.lapsed)(&form_title(form)),
        (_, Closed::Failed { .. }) => String::from(chat.form_failed),
    }
}

/// A form card worded for a window that cannot word it itself, such as a phone's.
pub(crate) fn form_face(form: &Form) -> FormFace {
    let chat = &words().chat;
    let (later, keep) = match form {
        Form::Secret { .. } => (chat.later, chat.form_keep),
        Form::Connector { .. } => (chat.later, chat.connect),
    };
    FormFace {
        title: form_title(form),
        lines: form_lines(form),
        fields: form
            .fields()
            .iter()
            .map(|(key, entry)| FormField {
                name: (*key).to_owned(),
                label: form_field_label(key).to_owned(),
                hidden: *entry == Entry::Hidden,
            })
            .collect(),
        keep: keep.to_owned(),
        later: later.to_owned(),
        on_pc: matches!(form, Form::Connector { token: false, .. }),
        connector: matches!(form, Form::Connector { .. }),
    }
}
