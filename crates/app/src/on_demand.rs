//! The tools the model reads only once it needs one. Every request carries the description and
//! input of each tool it lists, so the tools of rare work are told by name alone in `read_tools`,
//! which gives the rest as text, and are called through `call_tool`. What a request lists then
//! stays the same through a conversation, so any provider can go on reading its prompt cache.
//!
//! What `read_tools` says counts as dotori's own words, so the description of a tool told there
//! never holds text from outside, such as the name of a connector or of a skill.
//!
//! Only the model calls them that way. dotori takes each call as one to the tool itself as soon as
//! the model makes it, so cards, the judge and the record know nothing of `call_tool`.

use std::sync::Arc;

use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use serde::Deserialize;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

use crate::desktop::ACT_ON_DESKTOP;
use crate::desktop::READ_DESKTOP;
use crate::desktop::SCREENSHOT_DESKTOP;
use crate::forms;
use crate::main_tools::LIST_VAULT;
use crate::main_tools::connector_changes;
use crate::routines;
use crate::saves;
use crate::skill_tools;
use crate::topics;

pub(crate) const READ: &str = "read_tools";
pub(crate) const CALL: &str = "call_tool";

struct Group {
    what_for: &'static str,
    tools: &'static [&'static str],
}

const GROUPS: [Group; 6] = [
    Group {
        what_for: "anything at a set time, regularly, or once something changes or arrives, such \
                   as a reminder, a briefing or waiting for a reply",
        tools: &[routines::SAVE, routines::REMOVE],
    },
    Group {
        what_for: "the owner's screen and the apps open on it",
        tools: &[READ_DESKTOP, SCREENSHOT_DESKTOP, ACT_ON_DESKTOP],
    },
    Group {
        what_for: "keeping or changing how to do a kind of work, or getting a skill from the \
                   internet",
        tools: &[skill_tools::SAVE, skill_tools::REMOVE, skill_tools::FETCH],
    },
    Group {
        what_for: "connecting a service, such as a mailbox or an API, and changing or removing \
                   one that is connected",
        tools: &[
            connector_changes::LIST,
            connector_changes::READ,
            connector_changes::SAVE,
            connector_changes::REMOVE,
        ],
    },
    Group {
        what_for: "the secrets and linked sites in the vault, and asking the owner for a new \
                   secret or connector",
        tools: &[LIST_VAULT, forms::ADD],
    },
    Group {
        what_for: "making or removing one of the owner's channels",
        tools: &[topics::ADD, topics::REMOVE],
    },
];

fn is_on_demand(tool: &str) -> bool {
    GROUPS.iter().any(|group| group.tools.contains(&tool))
}

#[derive(Deserialize)]
struct Called {
    name: String,
    #[serde(default)]
    input: Value,
}

/// Takes each call made through `call_tool` as one to the tool it names. One that names no such
/// tool, or gives it no object, stays as it is and fails when it runs.
pub(crate) fn unwrapped(actions: &mut [Action]) {
    for action in actions {
        if let Action::UseTool(call) = action
            && call.name == CALL
            && let Ok(called) = serde_json::from_str::<Called>(&call.input)
            && is_on_demand(&called.name)
            && let Some(input) = object(called.input)
        {
            call.name = called.name;
            call.input = Value::Object(input).to_string();
        }
    }
}

fn object(input: Value) -> Option<Map<String, Value>> {
    match input {
        Value::Object(fields) => Some(fields),
        Value::Null => Some(Map::new()),
        Value::String(text) => serde_json::from_str(&text).ok(),
        _ => None,
    }
}

/// Shows the model its earlier calls the way it makes them.
pub(crate) fn wrapped(conversation: &mut [Entry]) {
    for entry in conversation {
        match entry {
            Entry::Acted { actions, .. } => actions.iter_mut().for_each(wrap),
            Entry::Refused(action) => wrap(action),
            _ => {}
        }
    }
}

fn wrap(action: &mut Action) {
    if let Action::UseTool(call) = action
        && is_on_demand(&call.name)
    {
        let input =
            serde_json::from_str(&call.input).unwrap_or_else(|_| Value::String(call.input.clone()));
        call.input = json!({ "name": call.name, "input": input }).to_string();
        call.name = CALL.to_owned();
    }
}

fn read_spec(rare: &[ToolSpec]) -> ToolSpec {
    let mut description = String::from(
        "Tells what the tools below do and what input each takes. They are yours like the others: \
         when one fits, use it, and never say you cannot do what it is for. Read a tool here \
         before you first call it with call_tool, with the others you will need for the same \
         work, and not again while what you read is still in this conversation. Where a \
         result or another tool names one of them, call it with call_tool too.",
    );
    for group in &GROUPS {
        let there: Vec<&str> = group
            .tools
            .iter()
            .copied()
            .filter(|name| rare.iter().any(|spec| spec.name.as_str() == *name))
            .collect();
        if !there.is_empty() {
            description.push_str(&format!("\n- {}: {}", there.join(", "), group.what_for));
        }
    }
    ToolSpec {
        name: ToolName::own(READ),
        description,
        input_schema: json!({
            "type": "object",
            "properties": {
                "names": { "type": "array", "items": { "type": "string" }, "minItems": 1 }
            },
            "required": ["names"]
        })
        .to_string(),
    }
}

fn call_spec() -> ToolSpec {
    ToolSpec {
        name: ToolName::own(CALL),
        description: String::from("Calls a tool that read_tools told you about."),
        input_schema: json!({
            "type": "object",
            "properties": {
                "name": { "type": "string" },
                "input": { "type": "object", "description": "The input of that tool, as read_tools gives it." }
            },
            "required": ["name", "input"]
        })
        .to_string(),
    }
}

/// The main session's tools as the model sees them.
pub(crate) struct OnDemand {
    pub(crate) rest: Arc<dyn Toolbox>,
}

impl OnDemand {
    fn rare(&self) -> Vec<ToolSpec> {
        let mut specs = self.rest.specs();
        specs.retain(|spec| is_on_demand(spec.name.as_str()));
        specs
    }

    fn read(&self, input: &str) -> Result<ToolOutput, ToolError> {
        #[derive(Deserialize)]
        struct Asked {
            names: Vec<String>,
        }
        let asked: Asked = serde_json::from_str(input)
            .map_err(|error| ToolError::new(format!("the input does not read: {error}")))?;
        let rare = self.rare();
        let mut told = Vec::new();
        for name in &asked.names {
            let known = saves::known_as(name);
            let Some(spec) = rare.iter().find(|spec| spec.name.as_str() == known) else {
                return Err(self.not_here(name));
            };
            let one = format!(
                "# {known}\n{}\nInput, as JSON Schema: {}",
                spec.description, spec.input_schema
            );
            if !told.contains(&one) {
                told.push(one);
            }
        }
        if told.is_empty() {
            return Err(ToolError::new(String::from("`names` is empty")));
        }
        Ok(ToolOutput::from(told.join("\n\n")))
    }

    fn not_here(&self, name: &str) -> ToolError {
        let listed = self
            .rest
            .specs()
            .iter()
            .any(|spec| spec.name.as_str() == name && !is_on_demand(name));
        let told = Told::happened("that tool is not one of these");
        ToolError::from(if listed {
            told.next(format!("Call `{name}` itself."))
        } else {
            told.next(format!(
                "There is no `{name}`. The description of {READ} names the tools it tells about."
            ))
        })
    }

    fn miscalled(&self, input: &str) -> ToolError {
        match serde_json::from_str::<Called>(input) {
            Ok(called) if is_on_demand(&called.name) => {
                ToolError::new(String::from("`input` is not an object"))
            }
            Ok(called) => self.not_here(&called.name),
            Err(error) => ToolError::new(format!("the input does not read: {error}")),
        }
    }
}

impl Toolbox for OnDemand {
    fn specs(&self) -> Vec<ToolSpec> {
        let (rare, mut specs): (Vec<_>, Vec<_>) = self
            .rest
            .specs()
            .into_iter()
            .partition(|spec| is_on_demand(spec.name.as_str()));
        if !rare.is_empty() {
            specs.extend([read_spec(&rare), call_spec()]);
        }
        specs
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        self.rest.waits_for_owner(call)
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        self.rest.only_reads(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        self.rest.holds_words(call)
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        match call.name.as_str() {
            READ => Box::pin(async move { self.read(&call.input) }),
            CALL => Box::pin(async move { Err(self.miscalled(&call.input)) }),
            _ => self.rest.run(call),
        }
    }
}

#[cfg(test)]
#[path = "on_demand.test.rs"]
mod tests;
