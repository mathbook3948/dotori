//! What a card that waits for the owner says, the same in the chat window and in a chat room.

use dotori_connectors::tool::basic::PURPOSE;
use dotori_connectors::tool::basic::VERSION;
use dotori_core::sub_session::DELEGATE;
use dotori_link::form;
use dotori_link::form::Closed;
use dotori_link::form::Entry;
use dotori_link::form::Form;
use dotori_link::window::AskFace;
use dotori_link::window::AskRow;
use dotori_link::window::FormFace;
use dotori_link::window::FormField;

use crate::confirm::UNCONFINED;
use crate::desktop::ACT_ON_DESKTOP;
use crate::desktop::HIDDEN as ACT_HIDDEN;
use crate::desktop::shown as act_shown;
use crate::fleet::PC;
use crate::fleet::RUNNER;
use crate::forget::CARRIERS_SHOWN;
use crate::forget::COUNTED;
use crate::forget::FACTS_SHOWN;
use crate::forget::FORGET;
use crate::forget::RECORDS_SHOWN;
use crate::main_tools::ADD_FACT;
use crate::main_tools::EDIT_INSTRUCTIONS;
use crate::permits::SUB_SESSION_ASK;
use crate::skill_tools;
use crate::skill_tools::Draft;
use crate::skill_tools::Edit;
use crate::skill_tools::Shown;
use crate::window::identity::Particle;
use crate::window::identity::called;
use crate::window::parts::short_url;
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
const SKILL_BODY: &str = "skill_body";
const SKILL_FILES: &str = "skill_files";
const SKILL_FILE: &str = "skill_file";
const SKILL_SKIPPED: &str = "skill_skipped";
const HIDDEN_FIELDS: [&str; 3] = ["records", "carriers", "facts"];
const SHELL_HIDDEN: [&str; 1] = ["seconds"];
const FILE_HIDDEN: [&str; 1] = [VERSION];
const UPLOAD_HIDDEN: [&str; 2] = ["ref", "drop"];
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
            | DELEGATE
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

/// One file of a skill besides `SKILL.md`, as a card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillFile {
    pub(crate) path: String,
    /// How the file changes in a skill that is replaced.
    pub(crate) shown: Option<Shown>,
    /// What the file says once saved, whole. A file that goes has none.
    pub(crate) text: Option<String>,
}

/// A skill call as its card shows it: what would be saved, as the owner reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillCard {
    pub(crate) name: String,
    pub(crate) description: String,
    /// The skill's instructions, whole, when the call saves them.
    pub(crate) body: Option<String>,
    /// The other files of the skill, whole, and for a skill that is replaced only those that
    /// change.
    pub(crate) files: Vec<SkillFile>,
    pub(crate) source: Option<String>,
    /// The origin the skill is bound to, if it is bound to one.
    pub(crate) origin: Option<String>,
    pub(crate) edit: Option<Edit>,
    /// What the source holds that a skill has no place for.
    pub(crate) skipped: Vec<String>,
}

/// The card of a call to a skill tool, once `Drafted` worked out what it saves. A call as the
/// model made it, as an earlier conversation shows it, has no such card.
pub(crate) fn skill_card(tool: &str, input: &str) -> Option<SkillCard> {
    if !is_skill_tool(tool) {
        return None;
    }
    let draft: Draft = serde_json::from_str(input).ok()?;
    let removes = tool == skill_tools::REMOVE;
    let skill = if removes {
        None
    } else {
        Some(skills::parse(&draft.name, draft.files.clone()).ok()?)
    };
    let replacing = !draft.changes.is_empty();
    let main_changed = draft.changes.iter().any(|change| change.path == MAIN);
    let body = skill
        .as_ref()
        .filter(|_| draft.edit.is_none() && (!replacing || main_changed))
        .map(|skill| skill.body.clone());
    let files = match &skill {
        Some(_) if draft.edit.is_some() => Vec::new(),
        Some(skill) if replacing => draft
            .changes
            .iter()
            .filter(|change| change.path != MAIN)
            .map(|change| SkillFile {
                path: change.path.clone(),
                shown: Some(change.shown),
                text: skill
                    .file(&change.path)
                    .filter(|_| change.shown != Shown::Removed)
                    .map(str::to_owned),
            })
            .collect(),
        Some(skill) => skill
            .files
            .iter()
            .filter(|entry| entry.path != MAIN)
            .map(|entry| SkillFile {
                path: entry.path.clone(),
                shown: None,
                text: Some(entry.text.clone()),
            })
            .collect(),
        None => Vec::new(),
    };
    Some(SkillCard {
        name: draft.name,
        description: draft.description,
        body,
        files,
        source: draft.source,
        origin: draft.origin,
        edit: draft.edit,
        skipped: draft.skipped,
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
    if let Some(body) = &card.body {
        fields.push((String::from(SKILL_BODY), body.clone()));
    }
    if let Some(edit) = &card.edit {
        fields.push((String::from(SKILL_FILE), edit.file.clone()));
        fields.push((String::from("old"), edit.old.clone()));
        fields.push((String::from("new"), edit.new.clone()));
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
        fields.extend(
            card.files
                .iter()
                .filter_map(|file| Some((file.path.clone(), file.text.clone()?))),
        );
    }
    if !card.skipped.is_empty() {
        fields.push((String::from(SKILL_SKIPPED), card.skipped.join(", ")));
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
        "folder" => chat.folder_field,
        "path" => chat.path_field,
        "title" => chat.title_field,
        "url" => chat.url_field,
        "code" => chat.code_field,
        "brief" => chat.brief_field,
        RUNNER => chat.runner_field,
        PC => chat.pc_field,
        UNCONFINED => chat.unconfined_field,
        "files" => chat.files_field,
        "site" => chat.site_field,
        "content" => chat.content_field,
        "old" => chat.old_field,
        "new" => chat.new_field,
        "all" => chat.all_field,
        act_shown::ACT => chat.action_field,
        act_shown::TEXT => chat.text_field,
        SKILL_NAME => chat.skill_name_field,
        SKILL_DESCRIPTION => chat.skill_description_field,
        SKILL_SOURCE => chat.skill_source_field,
        SKILL_BODY => chat.skill_body_field,
        SKILL_FILES => chat.skill_files_field,
        SKILL_FILE => chat.skill_file_field,
        SKILL_SKIPPED => chat.skill_skipped_field,
        FACTS_SHOWN => chat.facts_shown_field,
        FACT => chat.fact_field,
        FACT_ABOUT => chat.fact_about_field,
        RECORDS_SHOWN => chat.records_shown_field,
        CARRIERS_SHOWN => chat.carriers_shown_field,
        COUNTED => chat.counted_field,
        INPUT => chat.input_field,
        "job" => chat.job_field,
        "details" => chat.details_field,
        "paths" => chat.paths_field,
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

/// The fields of a waiting call as the card shows them, and whether any was shortened. An erase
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
        _ => &[],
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
                _ => (shown_key(tool, key), value),
            })
            .filter(|(_, value)| tool != EDIT_INSTRUCTIONS || value.as_str() != Some(""))
            .map(|(key, value)| {
                let shown = match value {
                    _ if is_empty(&value) => String::from(words().chat.empty_value),
                    Value::String(text) => text,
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
            let (shown, shortened) = shown_value(&value, whole);
            cut |= shortened;
            (key, shown)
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

/// The card for a call to `tool` with `input` as a chat room or a phone shows it: its title, a
/// row naming another app's tool, then the rows of what it would do. A call to act on the screen
/// that points at a spot is answered in the chat window on a PC, so it is not answerable here.
pub(crate) fn face(tool: &str, input: &str) -> AskFace {
    let (fields, cut) = asked_fields(tool, input, false);
    let named = (!is_own(tool)).then(|| AskRow {
        label: String::from(words().chat.tool_row),
        value: tool.replacen("__", " ", 1),
        code: false,
    });
    let rows = named
        .into_iter()
        .chain(fields.into_iter().map(|(key, value)| AskRow {
            label: field_label(&key).to_owned(),
            code: is_code(&key),
            value,
        }))
        .collect();
    let spot = tool == ACT_ON_DESKTOP
        && serde_json::from_str::<Value>(input)
            .is_ok_and(|input| input.get(crate::desktop::shown::SPOT).is_some());
    AskFace {
        title: title(tool, &called(Particle::Subject)),
        rows,
        cut,
        answerable: !spot,
    }
}

/// The title of a card for a call to `tool` that waits, where `subject` names the assistant with
/// its particle, such as "Dotori가". A card that asks to erase memories says so.
pub(crate) fn title(tool: &str, subject: &str) -> String {
    let chat = &words().chat;
    match tool {
        FORGET => (chat.asking_to_erase)(subject),
        skill_tools::ADD => (chat.asking_to_add_skill)(subject),
        skill_tools::EDIT => (chat.asking_to_edit_skill)(subject),
        skill_tools::REMOVE => (chat.asking_to_remove_skill)(subject),
        skill_tools::FETCH => (chat.asking_to_fetch_skill)(subject),
        UPLOAD => (chat.asking_to_upload)(subject),
        ACT_ON_DESKTOP => (chat.asking_to_act)(subject),
        ADD_FACT => (chat.asking_to_remember)(subject),
        EDIT_INSTRUCTIONS => (chat.asking_to_change_instructions)(subject),
        DELEGATE => (chat.asking_to_delegate)(subject),
        SUB_SESSION_ASK => (chat.asking_in_sub_session)(subject),
        _ => (chat.asking)(subject),
    }
}

/// The title of a card that asks the owner to type, or to allow, something dotori keeps.
pub(crate) fn form_title(form: &Form) -> String {
    match form {
        Form::Secret { name, login, .. } => (words().chat.form_title)(name, *login),
        Form::Grant { routine, .. } => (words().chat.grant_title)(routine, &form_lends(form)),
        Form::Connector { name, .. } => (words().chat.connector_title)(name),
    }
}

/// What a routine's grant lends, in the words its card uses, or nothing for any other card.
pub(crate) fn form_lends(form: &Form) -> String {
    match form {
        Form::Grant { secrets, tools, .. } => {
            (words().chat.grant_what)(!secrets.is_empty(), !tools.is_empty()).to_owned()
        }
        _ => String::new(),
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

/// An account as a log-in card lists it.
pub(crate) fn log_in_account(host: &str, site: &str, id: &str) -> String {
    format!("{host} ({site}), {id}")
}

/// Where a log-in card's account goes, and that the model never sees its password.
pub(crate) fn log_in_note(subject: &str, host: &str, path: &str) -> String {
    (words().chat.log_in_note)(subject, host, path)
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

/// The lines under a form card's title: where a secret goes, what a grant lends, or a
/// connector's address.
pub(crate) fn form_lines(form: &Form) -> Vec<String> {
    let chat = &words().chat;
    match form {
        Form::Secret {
            hosts, replaces, ..
        } => {
            let mut lines = vec![(chat.form_hosts)(&hosts.join(", "))];
            if let Some(old) = replaces {
                lines.push(if old == hosts {
                    String::from(chat.form_replaces_same)
                } else {
                    (chat.form_replaces)(&old.join(", "))
                });
            }
            lines
        }
        Form::Grant { secrets, tools, .. } => {
            let mut lines: Vec<String> = secrets
                .iter()
                .map(|lent| (chat.grant_line)(&lent.name, &lent.hosts.join(", ")))
                .collect();
            if !tools.is_empty() {
                lines.push((chat.grant_tools_line)(&tools.join(", ")));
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
        (Form::Grant { routine, .. }, Closed::Kept) => {
            (chat.grant_kept)(routine, &form_lends(form))
        }
        (Form::Grant { routine, .. }, Closed::Later) => {
            (chat.grant_declined)(routine, &form_lends(form))
        }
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
        Form::Grant { .. } => (chat.decline, chat.allow),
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
    }
}
