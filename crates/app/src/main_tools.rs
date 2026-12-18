//! The main session's own tools: memory the owner asks for, the owner's instructions, routines,
//! and linked sites. Only the main session has them, and what changes memory, instructions or
//! routines runs only right after the owner spoke. A card that asks the owner to add something
//! opens at any point of the owner's turn, since the owner answers it themselves.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::llm::Branch;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::message::Message;
use dotori_core::message::Role;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_memory::EntityName;
use dotori_memory::FactSource;
use dotori_memory::Memory;
use dotori_memory::NewFact;
use serde_json::Value;
use serde_json::json;

use crate::accounts::VaultListing;
use crate::check_tools::CheckToolbox;
use crate::check_tools::Mode;
use crate::confirm;
use crate::confirm::Asking;
use crate::desktop::Heed;
use crate::extraction::Activity;
use crate::fact_style;
use crate::fact_style::owner_unnamed;
use crate::fleet::Fleet;
use crate::forms;
use crate::grants;
use crate::grants::Leave;
use crate::grants::Opening;
use crate::grants::Uses;
use crate::instructions;
use crate::instructions::Attach;
use crate::language;
use crate::language::Language;
use crate::recall::Recall;
use crate::room_reading;
use crate::room_reading::RoomReading;
use crate::routines;
use crate::routines::Routines;
use crate::skills::Skills;
use dotori_mcp::routine::NoSecrets;
use dotori_mcp::routine::Web;

pub(crate) const ADD_FACT: &str = "add_fact";
pub(crate) const EDIT_INSTRUCTIONS: &str = "edit_instructions";
const LIST_ROUTINES: &str = "list_routines";
const LIST_VAULT: &str = "list_vault";
const OWN_TOOLS: [&str; 7] = [
    ADD_FACT,
    EDIT_INSTRUCTIONS,
    LIST_ROUTINES,
    LIST_VAULT,
    routines::ADD,
    routines::EDIT,
    routines::REMOVE,
];
const OWNER_TURN_TOOLS: [&str; 1] = [forms::ADD];
const CHANGES: [&str; 5] = [
    ADD_FACT,
    EDIT_INSTRUCTIONS,
    routines::ADD,
    routines::EDIT,
    routines::REMOVE,
];
const ALLOWED_ON_A_CARD: [&str; 2] = [ADD_FACT, EDIT_INSTRUCTIONS];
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct Turn {
    spoke: Spoke,
    outside: bool,
}

/// Whether the owner spoke last, as the main session's model last read the conversation.
#[derive(Debug, Default)]
pub(crate) struct OwnerTurn(Mutex<Option<Turn>>);

impl OwnerTurn {
    fn allowed(spoke: Spoke) -> Self {
        Self(Mutex::new(Some(Turn {
            spoke,
            outside: false,
        })))
    }

    fn heard(&self, conversation: &[Entry]) {
        let mut held = self.held();
        let before = held.take();
        *held = owner_turn(conversation).map(|(message, outside)| {
            let channel = message.address.channel.as_str().to_owned();
            let id = message.id.as_str().to_owned();
            let spoke = match before {
                Some(same) if same.spoke.channel == channel && same.spoke.message == id => {
                    same.spoke
                }
                _ => Spoke {
                    channel,
                    message: id,
                    at_ms: ms(message.at.unwrap_or_else(SystemTime::now)),
                },
            };
            Turn { spoke, outside }
        });
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Option<Turn>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn after_outside(&self) -> Option<Spoke> {
        self.held()
            .clone()
            .filter(|turn| turn.outside)
            .map(|turn| turn.spoke)
    }

    fn spoke(&self) -> Result<Spoke, String> {
        self.held()
            .clone()
            .filter(|turn| !turn.outside)
            .map(|turn| turn.spoke)
            .ok_or_else(|| {
                String::from(
                    "only the owner can change memory, instructions and routines, right after \
                     they ask and before any tool or sub-session result",
                )
            })
    }

    fn owners(&self) -> Result<(), String> {
        self.held().as_ref().map(drop).ok_or_else(|| {
            String::from(
                "this card opens only in the owner's turn, not on a routine's run or after \
                 someone else spoke",
            )
        })
    }
}

fn owner_turn(conversation: &[Entry]) -> Option<(&Message, bool)> {
    let last = conversation.iter().rposition(|entry| match entry {
        Entry::Heard { message, .. } => message.address.channel.as_str() != confirm::DECISION,
        _ => false,
    })?;
    let Entry::Heard { message, .. } = &conversation[last] else {
        return None;
    };
    let channel = message.address.channel.as_str();
    if message.sender.role != Role::Owner || channel == routines::ROUTINE {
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
            Action::UseTool(call)
                if (OWN_TOOLS.contains(&call.name.as_str())
                    || OWNER_TURN_TOOLS.contains(&call.name.as_str()))
                    && !brings_the_web(call) =>
            {
                Some(call.id.as_str())
            }
            _ => None,
        })
        .collect();
    let outside = !since.iter().all(|entry| match entry {
        Entry::ToolReturned { call, .. } => own.contains(&call.as_str()),
        Entry::SubSessionReturned { .. } | Entry::Heard { .. } => false,
        _ => true,
    });
    Some((message, outside))
}

fn brings_the_web(call: &ToolCall) -> bool {
    [routines::ADD, routines::EDIT].contains(&call.name.as_str())
        && serde_json::from_str::<Value>(&call.input).is_ok_and(|input| {
            input
                .get("check")
                .and_then(Value::as_str)
                .is_some_and(|check| !check.trim().is_empty())
        })
}

fn joined(instructions: Option<String>, skills: Option<String>) -> Option<String> {
    match (instructions, skills) {
        (Some(instructions), Some(skills)) => Some(format!("{instructions}\n\n{skills}")),
        (instructions, skills) => instructions.or(skills),
    }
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
    pub(crate) skills: Arc<Skills>,
    pub(crate) recall: Arc<Recall>,
    pub(crate) routines: Arc<Routines>,
    pub(crate) activity: Arc<Activity>,
    pub(crate) fleet: Arc<Fleet>,
    pub(crate) heed: Arc<Heed>,
}

impl MainModel {
    async fn dressed(&self, mut request: ModelRequest) -> ModelRequest {
        request.context = joined(self.instructions.context(), self.skills.index());
        let zone = self.routines.zone();
        request.time_zone = zone.iana_name().map(str::to_owned);
        request.attached = self.recall.attach(&request.conversation, &zone).await;
        request
    }
}

impl Model for MainModel {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.activity.moved();
        self.turn.heard(&request.conversation);
        self.heed.asked(&request.conversation);
        Box::pin(async move {
            let request = self.dressed(request).await;
            let mut reply = self.model.complete(request).await;
            self.activity.moved();
            if let Ok(reply) = &mut reply {
                for action in &mut reply.actions {
                    if let Action::Delegate(spec) = action {
                        spec.pc = self.fleet.runs_on(spec.provider.as_deref());
                    }
                }
            }
            reply
        })
    }

    fn summarize(&self, mut request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        request.time_zone = self.routines.zone().iana_name().map(str::to_owned);
        Box::pin(async move {
            if let Some(branch) = request.branch.take() {
                request.branch = Some(Branch {
                    request: self.dressed(branch.request).await,
                    kept: branch.kept,
                });
            }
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

    fn cache(&self) -> Option<Duration> {
        self.model.cache()
    }
}

/// The main session's tools: memory, the owner's instructions, routines and linked sites, then
/// the shared ones.
#[derive(Clone)]
pub(crate) struct MainTools {
    pub(crate) turn: Arc<OwnerTurn>,
    pub(crate) memory: Arc<Memory>,
    pub(crate) store: SqliteStore,
    pub(crate) settings: PathBuf,
    pub(crate) routines: Arc<Routines>,
    pub(crate) web: Arc<dyn Web>,
    pub(crate) sites: Option<Arc<VaultListing>>,
    pub(crate) leave: Option<Arc<Leave>>,
    /// The tools a routine's check may list and call.
    pub(crate) checks: Arc<dyn CheckToolbox>,
    /// The chat rooms the model can read back, where chat channels run.
    pub(crate) rooms: Option<Arc<RoomReading>>,
    pub(crate) shared: Arc<dyn Toolbox>,
}

impl MainTools {
    fn asks_after_outside(&self, call: &ToolCall) -> Option<(Arc<Asking>, Spoke)> {
        if !ALLOWED_ON_A_CARD.contains(&call.name.as_str()) {
            return None;
        }
        let asking = Arc::clone(&self.leave.as_ref()?.asking);
        Some((asking, self.turn.after_outside()?))
    }

    async fn add_fact(&self, input: &Value) -> Result<String, String> {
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
                style: fact_style::STYLE,
            })
            .await?;
        Ok(format!("Kept as fact {id}."))
    }

    fn listable(&self, listed: &[String]) -> Result<(), String> {
        let listable = self.checks.listable();
        let Some(unlisted) = listed.iter().find(|tool| !listable.contains(tool)) else {
            return Ok(());
        };
        let may = if listable.is_empty() {
            String::from("this PC has no tool a check may call")
        } else {
            format!("a check may call only {}", listable.join(", "))
        };
        Err(format!(
            "`{unlisted}` cannot be listed in `tools`: {may}. Tools that reach the owner (except fill_login) \
             or wait for the owner's OK are the model's alone; nothing was saved"
        ))
    }

    async fn change_routine(&self, name: &str, input: Value) -> Result<String, String> {
        self.turn.spoke()?;
        let routines = Arc::clone(&self.routines);
        let adding = name == routines::ADD;
        let lists_tools = adding || input.get("tools").is_some();
        let now = ms(SystemTime::now());
        let draft = {
            let routines = Arc::clone(&routines);
            tokio::task::spawn_blocking(move || {
                if adding {
                    routines.draft_add(&input, now)
                } else {
                    routines.draft_edit(&input, now)
                }
            })
            .await
            .map_err(|error| error.to_string())??
        };
        if lists_tools {
            self.listable(&draft.meta.tool_names)?;
        }
        let uses = Uses::of(&draft.meta);
        let opening = if uses.is_empty() {
            Opening::Allowed(Box::new(NoSecrets))
        } else {
            let vault = self
                .leave
                .as_ref()
                .map(|leave| Arc::clone(&leave.vault))
                .ok_or("a routine here cannot ask the owner for leave; leave out `secrets` and `tools`")?;
            let source = draft.source.clone();
            tokio::task::spawn_blocking(move || grants::opening(&vault, &uses, &source))
                .await
                .map_err(|error| error.to_string())??
        };
        let tried = match (draft.check(), &opening) {
            (Some(source), Opening::Allowed(secrets)) => {
                let tools = self
                    .checks
                    .tools_for(&draft.meta.tool_names, Mode::Try)
                    .map_err(|error| format!("{error}; nothing was saved"))?;
                Some(
                    routines::try_check(
                        source,
                        self.web.as_ref(),
                        secrets.as_ref(),
                        tools.as_ref(),
                    )
                    .await
                    .map_err(|error| format!("{error}; nothing was saved"))?,
                )
            }
            _ => None,
        };
        let saved = draft.clone();
        let kept_routines = Arc::clone(&routines);
        let vault = self.leave.as_ref().map(|leave| Arc::clone(&leave.vault));
        tokio::task::spawn_blocking(move || {
            kept_routines.save(&saved, ms(SystemTime::now()))?;
            if let Some(vault) = vault {
                grants::keep_only(&vault, &grants::in_use(&kept_routines)?)?;
            }
            Ok::<(), String>(())
        })
        .await
        .map_err(|error| error.to_string())??;
        let mut said = if adding {
            format!(
                "Set up the routine \"{}\": {}.",
                draft.meta.name,
                draft.meta.schedule.said()
            )
        } else {
            format!(
                "Changed the routine \"{}\": {}.",
                draft.meta.name,
                draft.meta.schedule.said()
            )
        };
        if let Some(tried) = tried {
            said.push('\n');
            said.push_str(&tried);
        }
        if let (Opening::Asks(lending), Some(leave)) = (opening, &self.leave) {
            leave.ask(
                name,
                draft.clone(),
                lending,
                Arc::clone(&self.web),
                routines,
            );
            said.push_str(&format!(
                "\nIts check wants to {}, so the owner sees a card to allow it, and the check \
                 runs only once they do. You hear what came of it, with a trial of the check, \
                 when they answer.",
                Uses::of(&draft.meta).said()
            ));
        }
        Ok(said)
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

fn add_fact_description(language: Language) -> String {
    format!(
        concat!(
            "Keeps a fact the owner just told you, such as a birthday, a preference, or who \
             someone is. Use it right away when the owner asks you to remember something. Write \
             the fact in {language} as one sentence that reads alone, and name who or what else \
             it is about. ",
            owner_unnamed!(),
            " A rule for how you should answer is an instruction, not a fact."
        ),
        language = language.english_name()
    )
}

fn edit_instructions_description(language: Language) -> String {
    format!(
        "Changes the owner's instructions when the owner asks for a lasting change in how you \
         answer, or to drop something they told you to keep. Give the exact part to change as \
         `from` and what it becomes as `to`. Write `to` in {language}; keep a name or a phrase the \
         owner asked for exactly as they gave it. Leave `to` empty to remove that part, with its line break when a whole \
         line goes. Leave `from` empty to add `to` after what is already there.",
        language = language.english_name()
    )
}

impl Toolbox for MainTools {
    fn specs(&self) -> Vec<ToolSpec> {
        let language = language::current();
        let mut specs = vec![
            ToolSpec {
                name: ToolName::own(ADD_FACT),
                description: add_fact_description(language),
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
                name: ToolName::own(EDIT_INSTRUCTIONS),
                description: edit_instructions_description(language),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "from": { "type": "string", "maxLength": instructions::MAX_LENGTH },
                        "to": { "type": "string", "maxLength": instructions::MAX_LENGTH }
                    },
                    "required": ["to"]
                })
                .to_string(),
            },
            ToolSpec {
                name: ToolName::own(LIST_ROUTINES),
                description: String::from(
                    "Lists the routines the owner set up, with their schedules, tasks, where their \
                     results go and whether a check runs first.",
                ),
                input_schema: json!({ "type": "object", "properties": {} }).to_string(),
            },
            ToolSpec {
                name: ToolName::own(LIST_VAULT),
                description: String::from(
                    "Lists what the owner gave dotori to keep in the vault: the sites they \
                     linked, with the id of each account, and the secrets they gave by name, with \
                     the hosts each may be sent to. Passwords and values stay in the vault, and \
                     you never see them.",
                ),
                input_schema: json!({ "type": "object", "properties": {} }).to_string(),
            },
        ];
        specs.extend(routine_specs());
        if self.rooms.is_some() {
            specs.extend(RoomReading::specs());
        }
        specs.extend(self.shared.specs().into_iter().filter(|spec| {
            !OWN_TOOLS.contains(&spec.name.as_str())
                && !room_reading::TOOLS.contains(&spec.name.as_str())
        }));
        specs
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        if OWN_TOOLS.contains(&call.name.as_str()) {
            return self.asks_after_outside(call).is_some();
        }
        !room_reading::TOOLS.contains(&call.name.as_str()) && self.shared.waits_for_owner(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        CHANGES.contains(&call.name.as_str())
            || (!OWN_TOOLS.contains(&call.name.as_str())
                && !room_reading::TOOLS.contains(&call.name.as_str())
                && self.shared.holds_words(call))
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if let Some((asking, spoke)) = self.asks_after_outside(&call) {
            let allowed = Self {
                turn: Arc::new(OwnerTurn::allowed(spoke)),
                ..self.clone()
            };
            return Box::pin(async move { asking.ask(call, Arc::new(allowed)).await });
        }
        if OWNER_TURN_TOOLS.contains(&call.name.as_str()) {
            if let Err(detail) = self.turn.owners() {
                return Box::pin(async { Err(ToolError { detail }) });
            }
            return self.shared.run(call);
        }
        if room_reading::TOOLS.contains(&call.name.as_str())
            && let Some(rooms) = self.rooms.clone()
        {
            return Box::pin(async move {
                let input: Value =
                    serde_json::from_str(&call.input).map_err(|error| ToolError {
                        detail: format!("the input is not JSON: {error}"),
                    })?;
                rooms
                    .run(&call.name, &input)
                    .await
                    .map(ToolOutput::from)
                    .map_err(|detail| ToolError { detail })
            });
        }
        if !OWN_TOOLS.contains(&call.name.as_str()) {
            return self.shared.run(call);
        }
        Box::pin(async move {
            let input: Value = serde_json::from_str(&call.input).map_err(|error| ToolError {
                detail: format!("the input is not JSON: {error}"),
            })?;
            let done = match call.name.as_str() {
                ADD_FACT => self.add_fact(&input).await,
                routines::ADD | routines::EDIT => self.change_routine(&call.name, input).await,
                _ => {
                    let turn = Arc::clone(&self.turn);
                    let routines = Arc::clone(&self.routines);
                    let sites = self.sites.clone();
                    let settings = self.settings.clone();
                    let vault = self.leave.as_ref().map(|leave| Arc::clone(&leave.vault));
                    tokio::task::spawn_blocking(move || match call.name.as_str() {
                        EDIT_INSTRUCTIONS => turn
                            .spoke()
                            .and_then(|_| instructions::edit_told(&settings, &input)),
                        LIST_ROUTINES => Ok(routines.listed()),
                        LIST_VAULT => Ok(sites.map_or_else(
                            || String::from("The vault cannot be read here."),
                            |sites| sites.listed(),
                        )),
                        _ => turn.spoke().and_then(|_| {
                            let name = input
                                .get("name")
                                .and_then(Value::as_str)
                                .ok_or("`name` is required")?;
                            let removed = routines.remove(name, ms(SystemTime::now()))?;
                            if let Some(vault) = vault {
                                grants::keep_only(&vault, &grants::in_use(&routines)?)?;
                            }
                            Ok(removed)
                        }),
                    })
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|done| done)
                }
            };
            done.map(ToolOutput::from)
                .map_err(|detail| ToolError { detail })
        })
    }
}

fn routine_specs() -> [ToolSpec; 3] {
    let schedule = json!({
        "type": "object",
        "description": "When it runs, in the owner's time zone. Once: {\"date\": \"2026-12-24\", \"at\": \"14:00\"}. On days: {\"at\": [\"08:00\", \"20:00\"]} with one of `days` ([\"mon\", \"fri\"], every day when left out), `month_days` ([1, 15, -1], -1 is the last day) or `month_weekday` ({\"nth\": -1, \"day\": \"fri\"}, nth 1 to 5 or -1 for the last), and `every_weeks` (2 for every other week). Repeating: {\"every_minutes\": 5, \"between\": [\"09:00\", \"15:30\"], \"days\": [\"mon\", \"tue\", \"wed\", \"thu\", \"fri\"]}. Any of them but once can have `from` and `until` dates.",
        "properties": {
            "date": { "type": "string" },
            "at": { "type": ["string", "array"], "items": { "type": "string" } },
            "days": { "type": "array", "items": { "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] } },
            "month_days": { "type": "array", "items": { "type": "integer" } },
            "month_weekday": { "type": "object", "properties": { "nth": { "type": "integer" }, "day": { "type": "string" } } },
            "every_weeks": { "type": "integer", "minimum": 1, "maximum": 4 },
            "every_minutes": { "type": "integer", "minimum": 1, "maximum": 720 },
            "between": { "type": "array", "items": { "type": "string" } },
            "from": { "type": "string" },
            "until": { "type": "string" }
        }
    });
    let deliver = json!({
        "enum": ["chat", "telegram", "discord", "slack"],
        "description": "Where the result also goes, as a direct message to the owner. The chat window always shows it. Leave it out for the chat window only."
    });
    let check = json!({
        "type": "string",
        "description": "JavaScript with `async function check({ fetch, state, now, vault, tools })`, run before the routine to see whether you are needed. Return a value, such as the price that crossed a line, to run the routine with it; return nothing to skip this time without waking you. `fetch(url, { method, headers, body })` reaches public addresses and gives `{ status, ok, headers, text(), json(), secret(path) }`; an object `body` is sent as JSON. `state.get(key)` and `state.set(key, value)` keep values from one run to the next, such as whether it already told the owner. `now` is a Date. `vault(name)` opens a secret `secrets` lists: `.secret()` gives a placeholder text that dotori swaps for the value only in a fetch over https to the secret's hosts, so put it in a header or body as it is, as in `headers: { Authorization: 'Bearer ' + vault('todoist').secret() }`. A linked site's login opens by its host, as `vault('www.example.com')`, and also has `.id`; `vault(host, id)` picks one of several. `vault.base64(text)` encodes text with placeholders, as for Basic auth. `res.secret('access_token')` takes a token from a JSON answer as a placeholder for that host, before `text()` or `json()`. Cookies a server sets go back to it on their own. `tools.<name>(input)` calls a tool `tools` lists, by the name and with the input you would give it, and gives `{ text, files, json() }`, or throws the tool's error; a call that would wait for the owner's OK fails, and a placeholder from the vault is refused in its input. `tools.fill_login({ id, password, submit })` logs in in the check's own browser tab, after `tools.read_page({ url })`, and never asks the owner: it fills only when the vault keeps one trusted account for that page (or one kept id, on a page that asks for the id alone) and otherwise throws, so use it only for a site the owner already let you log in to without asking. A check that lists tools may run 5 minutes and call 30 times. The trial run before saving runs only tools that read, and stops, passing, before the first that changes things. Use it for anything a script can decide alone, so you are not woken for nothing."
    });
    let secrets = json!({
        "type": "array",
        "items": { "type": "string" },
        "maxItems": 8,
        "description": "The names in the vault the check opens with `vault(name)`, as list_vault lists them. The owner allows them on a card before the check runs, and again when the check changes."
    });
    let tools = json!({
        "type": "array",
        "items": { "type": "string" },
        "maxItems": 12,
        "description": "The names of the tools the check calls as `tools.<name>(input)`, such as read_desktop or a connector's read tool. Only tools that need nobody's OK are allowed: not the ones that reach the owner in the browser, change files or run commands, or that the owner set to ask. The one exception is fill_login, which in a check never asks the owner. The owner allows them on a card before the check runs, and again when the check changes."
    });
    [
        ToolSpec {
            name: ToolName::own(routines::ADD),
            description: String::from(
                "Sets up a routine when the owner asks for something to happen regularly, at a \
                 set time, or when something changes, such as a price going below a line. When \
                 it runs, `task` comes to you as a message on the `routine` channel, in a thread \
                 named after the routine, with what the check returned if it has one: do the \
                 task then and say the result in that thread. The message starts with \
                 `<routine_delivery>`, which names where that answer also goes. A routine \
                 that watches for a change has a `check`, which is tried once before it is \
                 saved, and runs every few minutes without you. A routine without a check runs \
                 at most every 30 minutes.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "maxLength": 60, "description": "A short name, such as \"아침 브리핑\"." },
                    "schedule": schedule,
                    "task": { "type": "string", "maxLength": 1000, "description": "What to do when it runs, in the owner's words." },
                    "deliver_to": deliver,
                    "description": { "type": "string", "maxLength": 200 },
                    "check": check,
                    "secrets": secrets,
                    "tools": tools
                },
                "required": ["name", "schedule", "task"]
            })
            .to_string(),
        },
        ToolSpec {
            name: ToolName::own(routines::EDIT),
            description: String::from(
                "Changes a routine when the owner asks: give its `name` now and only the fields \
                 that change. `new_name` renames it, `enabled` false pauses it and true starts \
                 it again, `check` replaces its check, and an empty `check` removes it.",
            ),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "new_name": { "type": "string", "maxLength": 60 },
                    "schedule": schedule,
                    "task": { "type": "string", "maxLength": 1000 },
                    "deliver_to": deliver,
                    "enabled": { "type": "boolean" },
                    "description": { "type": "string", "maxLength": 200 },
                    "check": check,
                    "secrets": secrets,
                    "tools": tools
                },
                "required": ["name"]
            })
            .to_string(),
        },
        ToolSpec {
            name: ToolName::own(routines::REMOVE),
            description: String::from("Removes a routine by its name, when the owner asks."),
            input_schema: json!({
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            })
            .to_string(),
        },
    ]
}

#[cfg(test)]
#[path = "main_tools.test.rs"]
mod tests;
