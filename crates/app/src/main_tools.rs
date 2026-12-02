//! The main session's own tools: memory the owner asks for, the owner's instructions, routines,
//! and linked sites. Only the main session has them, and what changes memory, instructions or
//! routines runs only right after the owner spoke.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::message::Message;
use dotori_core::message::Role;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_memory::EntityName;
use dotori_memory::FactSource;
use dotori_memory::Memory;
use dotori_memory::NewFact;
use serde_json::Value;
use serde_json::json;

use crate::accounts::LinkedSites;
use crate::confirm;
use crate::extraction::Activity;
use crate::instructions;
use crate::instructions::Attach;
use crate::recall::Recall;
use crate::routines;
use crate::routines::Routines;

const ADD_MEMORY: &str = "add_memory";
const ADD_INSTRUCTION: &str = "add_instruction";
const REMOVE_INSTRUCTION: &str = "remove_instruction";
const READ_ROUTINES: &str = "read_routines";
const READ_SITES: &str = "read_sites";
const OWN_TOOLS: [&str; 7] = [
    ADD_MEMORY,
    ADD_INSTRUCTION,
    REMOVE_INSTRUCTION,
    READ_ROUTINES,
    READ_SITES,
    routines::ADD,
    routines::REMOVE,
];
pub(crate) const MAX_LENGTH: usize = 500;
pub(crate) const MAX_NAME: usize = 100;
pub(crate) const MAX_ABOUT: usize = 5;
pub(crate) const KINDS: [&str; 3] = ["person", "place", "thing"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Spoke {
    channel: String,
    message: String,
    at_ms: i64,
}

/// Whether the owner spoke last, as the main session's model last read the conversation.
#[derive(Debug, Default)]
pub(crate) struct OwnerTurn(Mutex<Option<Spoke>>);

impl OwnerTurn {
    fn heard(&self, conversation: &[Entry]) {
        let mut held = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let before = held.take();
        *held = owner_asked(conversation).map(|message| {
            let channel = message.address.channel.as_str().to_owned();
            let id = message.id.as_str().to_owned();
            match before {
                Some(same) if same.channel == channel && same.message == id => same,
                _ => Spoke {
                    channel,
                    message: id,
                    at_ms: ms(message.at.unwrap_or_else(SystemTime::now)),
                },
            }
        });
    }

    fn spoke(&self) -> Result<Spoke, String> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .ok_or_else(|| {
                String::from(
                    "only the owner can change memory, instructions and routines, right after \
                     they ask and before any tool or sub-session result; ask the owner to say it \
                     again",
                )
            })
    }
}

fn owner_asked(conversation: &[Entry]) -> Option<&Message> {
    let last = conversation
        .iter()
        .rposition(|entry| matches!(entry, Entry::Heard { .. }))?;
    let Entry::Heard { message, .. } = &conversation[last] else {
        return None;
    };
    let channel = message.address.channel.as_str();
    if message.sender.role != Role::Owner
        || channel == confirm::DECISION
        || channel == routines::ROUTINE
    {
        return None;
    }
    let since = &conversation[last + 1..];
    let own: Vec<&str> = since
        .iter()
        .filter_map(|entry| match entry {
            Entry::Acted { actions, .. } => Some(actions),
            _ => None,
        })
        .flatten()
        .filter_map(|action| match action {
            Action::UseTool(call) if OWN_TOOLS.contains(&call.name.as_str()) => {
                Some(call.id.as_str())
            }
            _ => None,
        })
        .collect();
    since
        .iter()
        .all(|entry| match entry {
            Entry::ToolReturned { call, .. } => own.contains(&call.as_str()),
            Entry::SubSessionReturned { .. } => false,
            _ => true,
        })
        .then_some(message)
}

fn ms(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// The main session's model, which notes whether the owner spoke last, gives the owner's
/// instructions after the system prompt, attaches related memory to each message, reads
/// routines in the owner's time zone, and tells extraction when it works and summarizes.
pub(crate) struct MainModel {
    pub(crate) model: Arc<dyn Model>,
    pub(crate) turn: Arc<OwnerTurn>,
    pub(crate) instructions: Arc<Attach>,
    pub(crate) recall: Arc<Recall>,
    pub(crate) routines: Arc<Routines>,
    pub(crate) activity: Arc<Activity>,
}

impl Model for MainModel {
    fn complete(&self, mut request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.activity.moved();
        self.turn.heard(&request.conversation);
        request.context = self.instructions.context();
        let zone = self.routines.zone();
        request.time_zone = zone.iana_name().map(str::to_owned);
        Box::pin(async move {
            request.attached = self.recall.attach(&request.conversation, &zone).await;
            let reply = self.model.complete(request).await;
            self.activity.moved();
            reply
        })
    }

    fn summarize(&self, mut request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        request.time_zone = self.routines.zone().iana_name().map(str::to_owned);
        Box::pin(async move {
            let summary = self.model.summarize(request).await;
            match &summary {
                Ok(_) => self.activity.summarized(),
                Err(error) => eprintln!(
                    "dotori: the conversation could not be summarized: {}",
                    error.detail
                ),
            }
            summary
        })
    }

    fn room(&self) -> Room {
        self.model.room()
    }
}

/// The main session's tools: memory, the owner's instructions, routines and linked sites, then
/// the shared ones.
pub(crate) struct MainTools {
    pub(crate) turn: Arc<OwnerTurn>,
    pub(crate) memory: Arc<Memory>,
    pub(crate) store: SqliteStore,
    pub(crate) settings: PathBuf,
    pub(crate) routines: Arc<Routines>,
    pub(crate) sites: Option<Arc<LinkedSites>>,
    pub(crate) shared: Arc<dyn Toolbox>,
}

impl MainTools {
    async fn add_memory(&self, input: &Value) -> Result<String, String> {
        let spoke = self.turn.spoke()?;
        let (text, about) = told(input)?;
        let record = self
            .store
            .heard(&spoke.channel, &spoke.message)
            .await
            .map_err(|error| error.to_string())?
            .ok_or("the owner's message is not in the record yet; try again in a moment")?;
        let id = self
            .memory
            .add_fact(NewFact {
                text,
                valid_from_ms: spoke.at_ms,
                source: FactSource::Told,
                about,
                mentions: Vec::new(),
                evidence: vec![record],
            })
            .await?;
        Ok(format!("Kept as fact {id}."))
    }
}

fn told(input: &Value) -> Result<(String, Vec<EntityName>), String> {
    let text = input
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .ok_or("`text` is required")?;
    if text.chars().count() > MAX_LENGTH {
        return Err(format!("a fact is at most {MAX_LENGTH} characters"));
    }
    let about = input
        .get("about")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if about.len() > MAX_ABOUT {
        return Err(format!("a fact is about at most {MAX_ABOUT} things"));
    }
    let about = about
        .iter()
        .map(|entity| {
            let field = |key: &str| entity.get(key).and_then(Value::as_str).map(str::trim);
            match (field("kind"), field("name")) {
                (Some(kind), Some(name))
                    if KINDS.contains(&kind)
                        && !name.is_empty()
                        && name.chars().count() <= MAX_NAME =>
                {
                    Ok(EntityName {
                        kind: kind.to_owned(),
                        name: name.to_owned(),
                    })
                }
                _ => Err(format!(
                    "each of `about` is a `kind` of {} and a `name` of at most {MAX_NAME} \
                     characters",
                    KINDS.join(", ")
                )),
            }
        })
        .collect::<Result<_, _>>()?;
    Ok((text.to_owned(), about))
}

impl Toolbox for MainTools {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = vec![
            ToolSpec {
                name: String::from(ADD_MEMORY),
                description: String::from(
                    "Keeps a fact the owner just told you, such as a birthday, a preference, or \
                     who someone is. Use it right away when the owner asks you to remember \
                     something. Write the fact as one sentence that reads alone, and name who or \
                     what it is about. A rule for how you should answer is an instruction, not a \
                     fact.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "text": { "type": "string", "maxLength": MAX_LENGTH },
                        "about": {
                            "type": "array",
                            "maxItems": MAX_ABOUT,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "kind": { "enum": KINDS },
                                    "name": { "type": "string", "maxLength": MAX_NAME }
                                },
                                "required": ["kind", "name"]
                            }
                        }
                    },
                    "required": ["text"]
                })
                .to_string(),
            },
            ToolSpec {
                name: String::from(ADD_INSTRUCTION),
                description: String::from(
                    "Keeps a rule the owner wants you to follow in every reply from now on, such \
                     as how to talk or what to call them. Use it right away when the owner asks \
                     for a lasting change in how you answer. Write it as one short line in the \
                     owner's words.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "text": { "type": "string", "maxLength": instructions::MAX_LENGTH }
                    },
                    "required": ["text"]
                })
                .to_string(),
            },
            ToolSpec {
                name: String::from(REMOVE_INSTRUCTION),
                description: String::from(
                    "Removes one of the owner's instructions when the owner asks to drop it. Give \
                     its text exactly as the owner's instructions list it. To change a rule, \
                     remove it and add the new one.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "text": { "type": "string", "maxLength": instructions::MAX_LENGTH }
                    },
                    "required": ["text"]
                })
                .to_string(),
            },
            ToolSpec {
                name: String::from(READ_ROUTINES),
                description: String::from(
                    "Lists the routines the owner set up, with their numbers, times and tasks.",
                ),
                input_schema: json!({ "type": "object", "properties": {} }).to_string(),
            },
            ToolSpec {
                name: String::from(READ_SITES),
                description: String::from(
                    "Lists the sites the owner linked, with the id of each account. Their \
                     passwords stay in the vault, and you never see them.",
                ),
                input_schema: json!({ "type": "object", "properties": {} }).to_string(),
            },
        ];
        specs.extend(routine_specs());
        specs.extend(
            self.shared
                .specs()
                .into_iter()
                .filter(|spec| !OWN_TOOLS.contains(&spec.name.as_str())),
        );
        specs
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        !OWN_TOOLS.contains(&call.name.as_str()) && self.shared.waits_for_owner(call)
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<String, ToolError>> {
        if !OWN_TOOLS.contains(&call.name.as_str()) {
            return self.shared.run(call);
        }
        Box::pin(async move {
            let input: Value = serde_json::from_str(&call.input).map_err(|error| ToolError {
                detail: format!("the input is not JSON: {error}"),
            })?;
            let done = if call.name == ADD_MEMORY {
                self.add_memory(&input).await
            } else {
                let turn = Arc::clone(&self.turn);
                let routines = Arc::clone(&self.routines);
                let sites = self.sites.clone();
                let settings = self.settings.clone();
                tokio::task::spawn_blocking(move || match call.name.as_str() {
                    ADD_INSTRUCTION => turn
                        .spoke()
                        .and_then(|_| instructions::add_told(&settings, &input)),
                    REMOVE_INSTRUCTION => turn
                        .spoke()
                        .and_then(|_| instructions::remove_told(&settings, &input)),
                    READ_ROUTINES => Ok(routines.listed()),
                    READ_SITES => Ok(sites.map_or_else(
                        || String::from("No sites are linked."),
                        |sites| sites.listed(),
                    )),
                    routines::ADD => turn
                        .spoke()
                        .and_then(|_| routines.add(&input, ms(SystemTime::now()))),
                    _ => turn.spoke().and_then(|_| {
                        let id = input
                            .get("id")
                            .and_then(Value::as_i64)
                            .ok_or("`id` is required")?;
                        routines.remove(id, ms(SystemTime::now()))
                    }),
                })
                .await
                .map_err(|error| error.to_string())
                .and_then(|done| done)
            };
            done.map_err(|detail| ToolError { detail })
        })
    }
}

fn routine_specs() -> [ToolSpec; 2] {
    [
        ToolSpec {
            name: String::from(routines::ADD),
            description: String::from(
                "Sets up a routine: at a set local time, `task` comes to you as a message on \
                 the `routine` channel, in a thread named after the routine. Do the task then and \
                 say the result in that thread, which the owner reads in the chat window. Use it \
                 right away when the owner asks for something to happen regularly or at a set \
                 time. Leave out `days` for every day, and give `date` for a routine that happens \
                 once.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "maxLength": 60, "description": "A short name, such as \"아침 브리핑\"." },
                    "time": { "type": "string", "pattern": "^[0-2][0-9]:[0-5][0-9]$", "description": "Local time, HH:MM in 24 hours." },
                    "days": { "type": "array", "items": { "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] } },
                    "date": { "type": "string", "description": "YYYY-MM-DD, for once." },
                    "task": { "type": "string", "maxLength": 1000, "description": "What to do, in the owner's words." }
                },
                "required": ["name", "time", "task"]
            })
            .to_string(),
        },
        ToolSpec {
            name: String::from(routines::REMOVE),
            description: String::from(
                "Removes a routine by the number read_routines shows, when the owner asks.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": { "id": { "type": "integer" } },
                "required": ["id"]
            })
            .to_string(),
        },
    ]
}

#[cfg(test)]
#[path = "main_tools.test.rs"]
mod tests;
