//! The tools that both add and edit one kind of thing, such as `save_routine`. The model sees one
//! tool, so what the two share is described to it once. dotori itself keeps them apart: a call is
//! told as the add or the edit it is as soon as the model makes it, and cards, the record and
//! linked PCs only ever know `add_routine` or `edit_routine`.

use dotori_connectors::channel::DECISION;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::message::Place;
use dotori_core::tool::ToolCall;
use serde_json::Map;
use serde_json::Value;

use crate::main_tools::connector_changes;
use crate::routines;
use crate::skill_tools;

/// The input key that names what a call changes. A call without it adds.
pub(crate) const EDITED: &str = "edit";
const NAME: &str = "name";
const NEW_NAME: &str = "new_name";

struct Saves {
    save: &'static str,
    add: &'static str,
    edit: &'static str,
}

const ALL: [Saves; 3] = [
    Saves {
        save: routines::SAVE,
        add: routines::ADD,
        edit: routines::EDIT,
    },
    Saves {
        save: connector_changes::SAVE,
        add: connector_changes::ADD,
        edit: connector_changes::EDIT,
    },
    Saves {
        save: skill_tools::SAVE,
        add: skill_tools::ADD,
        edit: skill_tools::EDIT,
    },
];

/// The name the model calls `tool` by.
pub(crate) fn known_as(tool: &str) -> &str {
    ALL.iter()
        .find(|saves| [saves.add, saves.edit].contains(&tool))
        .map_or(tool, |saves| saves.save)
}

fn fields(call: &ToolCall) -> Option<Map<String, Value>> {
    serde_json::from_str(&call.input).ok()
}

/// Tells each call the model made as the add or the edit it is.
pub(crate) fn told_apart(actions: &mut [Action]) {
    for action in actions {
        if let Action::UseTool(call) = action
            && let Some(saves) = ALL.iter().find(|saves| saves.save == call.name)
        {
            tell_apart(call, saves);
        }
    }
}

fn tell_apart(call: &mut ToolCall, saves: &Saves) {
    call.name = saves.add.to_owned();
    let Some(mut fields) = fields(call) else {
        return;
    };
    let edited = match fields.remove(EDITED) {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) if name.trim().is_empty() => None,
        Some(name) => Some(name),
    };
    if let Some(edited) = edited {
        call.name = saves.edit.to_owned();
        if let Some(name) = fields.insert(NAME.to_owned(), edited)
            && !name.is_null()
            && Some(&name) != fields.get(NAME)
        {
            fields.insert(NEW_NAME.to_owned(), name);
        }
    }
    call.input = Value::Object(fields).to_string();
}

/// Shows the model its earlier calls under the names it knows.
pub(crate) fn as_known(conversation: &mut [Entry]) {
    for entry in conversation {
        match entry {
            Entry::Acted { actions, .. } => actions.iter_mut().for_each(join),
            Entry::Refused(action) => join(action),
            Entry::Heard { message, .. } if message.address.channel.as_str() == DECISION => {
                let tool = message.address.place.as_str();
                let known = known_as(tool);
                if known != tool {
                    message.address.place = Place::new(known.to_owned());
                }
            }
            _ => {}
        }
    }
}

fn join(action: &mut Action) {
    let Action::UseTool(call) = action else {
        return;
    };
    let edits = ALL.iter().any(|saves| saves.edit == call.name);
    call.name = known_as(&call.name).to_owned();
    if edits && let Some(mut fields) = fields(call) {
        if let Some(name) = fields.remove(NAME) {
            fields.insert(EDITED.to_owned(), name);
        }
        if let Some(name) = fields.remove(NEW_NAME) {
            fields.insert(NAME.to_owned(), name);
        }
        call.input = Value::Object(fields).to_string();
    }
}

#[cfg(test)]
#[path = "saves.test.rs"]
mod tests;
