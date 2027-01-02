//! The main session's own tools: memory the owner asks for, the owner's instructions, routines,
//! and linked sites. Only the main session has them, and what changes memory or instructions, or
//! pauses or removes a routine, runs at once only in the owner's turn, while nothing from outside
//! dotori has come back in it. What dotori itself says of its own memory, routines and cards is
//! not from outside, so one request of the owner's may take many steps. After something from
//! outside or from another topic, the judge, which sees only the owner's words and the calls, decides whether the owner
//! asked for a change to memory. A routine set up or changed always waits for the owner on a card
//! that shows all of it. A card opens at any point of the owner's turn, since the owner answers
//! it themselves.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::BoxFuture;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::lock::locked;
use dotori_core::message::Attachment;
use dotori_core::message::Message;
use dotori_core::message::OwnerSaid;
use dotori_core::message::Role;
use dotori_core::sub_session::SAY_TO_JOB;
use dotori_core::sub_session::STOP_JOB;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_core::tool::topic as current_topic;
use dotori_memory::EntityName;
use dotori_memory::FactSource;
use dotori_memory::Memory;
use dotori_memory::NewFact;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::time;

use crate::accounts::VaultListing;
use crate::check_tools::CheckToolbox;
use crate::confirm;
use crate::confirm::Asking;
use crate::confirm::By;
use crate::fact_style;
use crate::fact_style::owner_unnamed;
use crate::fact_style::reads_alone;
use crate::forget::FORGET;
use crate::forms;
use crate::grants;
use crate::grants::Leave;
use crate::greeting::GREETING;
use crate::instructions;
use crate::judge;
use crate::judge::Verdict;
use crate::language;
use crate::language::Language;
use crate::on_demand;
use crate::room_reading;
use crate::room_reading::RoomReading;
use crate::routines;
use crate::routines::Routines;
use crate::topics;
use crate::topics::TopicTools;
use dotori_mcp::routine::Web;

pub(crate) const ADD_FACT: &str = "add_fact";
pub(crate) const EDIT_INSTRUCTIONS: &str = "edit_instructions";
/// The field of [`EDIT_INSTRUCTIONS`] that names the one topic whose instructions change.
pub(crate) const TOPIC: &str = "topic";
const WRITTEN_WAIT: Duration = Duration::from_secs(30);
const LIST_ROUTINES: &str = "list_routines";
pub(crate) const LIST_VAULT: &str = "list_vault";
const OWN_TOOLS: [&str; 10] = [
    READ_MEMORY,
    EDIT_MEMORY,
    ADD_FACT,
    EDIT_INSTRUCTIONS,
    LIST_ROUTINES,
    LIST_VAULT,
    routines::SAVE,
    routines::ADD,
    routines::EDIT,
    routines::REMOVE,
];
const OWNER_TURN_TOOLS: [&str; 1] = [forms::ADD];
const SAYS_ONLY_ITS_OWN: [&str; 5] = [
    FORGET,
    STOP_JOB,
    SAY_TO_JOB,
    on_demand::READ,
    on_demand::CALL,
];
const JUDGED_AFTER_OUTSIDE: [&str; 2] = [ADD_FACT, EDIT_MEMORY];
const OWN_TOPIC_TOOLS: [&str; 4] = [topics::LIST, topics::SAY, topics::ADD, topics::REMOVE];
const OWN_CONNECTOR_TOOLS: [&str; 6] = connector_changes::TOOLS;
const CHANGES: [&str; 11] = [
    EDIT_MEMORY,
    ADD_FACT,
    EDIT_INSTRUCTIONS,
    routines::ADD,
    routines::EDIT,
    routines::REMOVE,
    topics::ADD,
    topics::REMOVE,
    connector_changes::ADD,
    connector_changes::EDIT,
    connector_changes::REMOVE,
];
const SAID_PASSED_ON: usize = 3;
const SAID_EACH: usize = 4_000;
const ALLOWED_ON_A_CARD: [&str; 2] = [ADD_FACT, EDIT_INSTRUCTIONS];
pub(crate) const MAX_LENGTH: usize = 500;
pub(crate) const MAX_NAME: usize = 100;
pub(crate) const MAX_ABOUT: usize = 5;
pub(crate) const KINDS: [&str; 4] = ["person", "organization", "place", "thing"];
/// What each of [`KINDS`] holds, for the model that picks one.
pub(crate) const KIND_MEANING: &str =
    "organization is a company, school, team, club or other body of people";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Spoke {
    channel: String,
    message: String,
    #[serde(skip)]
    said: String,
    at_ms: i64,
}

impl Spoke {
    fn by(&self) -> By {
        By::Spoken(serde_json::to_string(self).unwrap_or_default())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Since {
    OtherTopic,
    Outside,
    OnlyOwn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Turn {
    spoke: Spoke,
    since: Since,
    beyond_cards: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TopicTurn {
    owner: Option<Turn>,
    topic_hop: u8,
    owner_said: Vec<OwnerSaid>,
    files: Vec<Attachment>,
    allowed: bool,
}

/// Whether the owner spoke last in each topic, as the main session's model last read it.
#[derive(Debug, Default)]
pub(crate) struct OwnerTurn(Mutex<HashMap<Option<String>, TopicTurn>>);

impl OwnerTurn {
    fn allowed(topic: Option<String>, spoke: Spoke) -> Self {
        let mut map = HashMap::new();
        map.insert(
            topic,
            TopicTurn {
                owner: Some(Turn {
                    spoke,
                    since: Since::OnlyOwn,
                    beyond_cards: false,
                }),
                topic_hop: 0,
                owner_said: Vec::new(),
                files: Vec::new(),
                allowed: true,
            },
        );
        Self(Mutex::new(map))
    }

    pub(crate) fn heard(&self, topic: Option<&str>, conversation: &[Entry]) {
        let key = topic.map(str::to_owned);
        let mut held = self.held();
        let before = held.remove(&key).and_then(|turn| turn.owner);
        let hop = topic_hop(conversation);
        let owner = owner_turn(conversation).map(|(message, came)| {
            let channel = message.address.channel.as_str().to_owned();
            let id = message.id.as_str().to_owned();
            let spoke = match before {
                Some(same) if same.spoke.channel == channel && same.spoke.message == id => {
                    same.spoke
                }
                _ => Spoke {
                    channel,
                    message: id,
                    said: message.content.as_str().to_owned(),
                    at_ms: ms(message.at.unwrap_or_else(SystemTime::now)),
                },
            };
            Turn {
                spoke,
                since: came.since,
                beyond_cards: came.beyond_cards,
            }
        });
        if owner.is_some() || hop.is_some() {
            held.insert(
                key,
                TopicTurn {
                    owner,
                    topic_hop: hop.unwrap_or(0),
                    owner_said: owner_said(conversation),
                    files: files(conversation),
                    allowed: false,
                },
            );
        }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, HashMap<Option<String>, TopicTurn>> {
        locked(&self.0)
    }

    fn current(&self) -> Option<Turn> {
        self.held()
            .get(&current_topic())
            .and_then(|turn| turn.owner.clone())
    }

    pub(crate) fn topic_hop(&self) -> u8 {
        self.held()
            .get(&current_topic())
            .map_or(0, |turn| turn.topic_hop)
    }

    fn allowed_already(&self) -> bool {
        self.held()
            .get(&current_topic())
            .is_some_and(|turn| turn.allowed)
    }

    fn said(&self) -> Result<String, String> {
        self.owners()?;
        Ok(self
            .current()
            .map(|turn| turn.spoke.said)
            .unwrap_or_default())
    }

    /// The owner's own words behind the current turn, which go along when it is passed on to
    /// another topic.
    pub(crate) fn owner_said(&self) -> Vec<OwnerSaid> {
        self.held()
            .get(&current_topic())
            .map(|turn| turn.owner_said.clone())
            .unwrap_or_default()
    }

    /// The files the current conversation holds, oldest first, each with the PC it is on.
    pub(crate) fn files(&self) -> Vec<Attachment> {
        self.held()
            .get(&current_topic())
            .map(|turn| turn.files.clone())
            .unwrap_or_default()
    }

    fn spoke(&self) -> Result<Spoke, String> {
        self.current()
            .filter(|turn| turn.since == Since::OnlyOwn)
            .map(|turn| turn.spoke)
            .ok_or_else(|| {
                String::from(
                    "only the owner can change memory, instructions and routines, in their own \
                     turn and before anything from outside dotori comes back in it",
                )
            })
    }

    pub(crate) fn direct_owner(&self) -> Result<(), String> {
        self.current()
            .filter(|turn| turn.since == Since::OnlyOwn)
            .map(drop)
            .ok_or_else(|| {
                String::from(
                    "only the owner can add or remove topics, right after they ask and before \
                     any tool or sub-session result",
                )
            })
    }

    /// The id of the owner's message being answered and when they said it, with nothing come
    /// back since but the list of cards.
    pub(crate) fn answers_cards(&self) -> Result<(String, i64), String> {
        self.current()
            .filter(|turn| !turn.beyond_cards)
            .map(|turn| (turn.spoke.message, turn.spoke.at_ms))
            .ok_or_else(|| {
                String::from(
                    "a card is answered only right after the owner says so, before any other tool \
                     or sub-session result",
                )
            })
    }

    pub(crate) fn owners(&self) -> Result<(), String> {
        self.current()
            .filter(|turn| turn.since != Since::OtherTopic)
            .map(drop)
            .ok_or_else(|| {
                String::from(
                    "this card opens only in the owner's turn, not on a routine's run or after \
                     someone else spoke",
                )
            })
    }
}

/// Whether `message` tells what the owner decided on a card.
pub(crate) fn is_decision(message: &Message) -> bool {
    message.address.channel.as_str() == confirm::DECISION
}

fn last_heard(conversation: &[Entry]) -> Option<&Message> {
    conversation.iter().rev().find_map(|entry| match entry {
        Entry::Heard { message, .. } if !is_decision(message) => Some(message),
        _ => None,
    })
}

fn clipped(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn owner_said(conversation: &[Entry]) -> Vec<OwnerSaid> {
    match last_heard(conversation) {
        Some(last) if matches!(last.sender.role, Role::Routine | Role::CheckIn) => {
            return Vec::new();
        }
        Some(last)
            if last.sender.role == Role::Dotori
                && !topics::is_reply_place(last.address.place.as_str()) =>
        {
            return last.content.owner_said().to_vec();
        }
        _ => {}
    }
    let mut said: Vec<OwnerSaid> = conversation
        .iter()
        .rev()
        .filter_map(|entry| match entry {
            Entry::Heard { message, .. }
                if message.sender.role == Role::Owner
                    && ![confirm::DECISION, GREETING]
                        .contains(&message.address.channel.as_str()) =>
            {
                Some(OwnerSaid {
                    channel: message.address.channel.clone(),
                    message: message.id.clone(),
                    text: clipped(message.content.as_str(), SAID_EACH),
                    at: message.at,
                })
            }
            _ => None,
        })
        .take(SAID_PASSED_ON)
        .collect();
    said.reverse();
    said
}

fn files(conversation: &[Entry]) -> Vec<Attachment> {
    conversation
        .iter()
        .flat_map(|entry| match entry {
            Entry::Heard { message, .. } => message.content.attachments(),
            Entry::ToolReturned {
                result: Ok(output), ..
            } => &output.attachments,
            _ => &[],
        })
        .cloned()
        .collect()
}

fn topic_hop(conversation: &[Entry]) -> Option<u8> {
    let message = last_heard(conversation)
        .filter(|message| message.address.channel.as_str() == topics::TOPIC)?;
    Some(topics::hop_of(&message.id).unwrap_or(1))
}

fn still_at_work(since: &[Entry]) -> bool {
    since
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::Acted { actions, .. } => Some(
                actions
                    .iter()
                    .any(|action| matches!(action, Action::UseTool(_) | Action::Delegate(_))),
            ),
            Entry::ModelFailed { .. } => Some(false),
            _ => None,
        })
        .unwrap_or(true)
}

fn topics_asked(since: &[Entry]) -> usize {
    since
        .iter()
        .filter_map(|entry| match entry {
            Entry::Acted { actions, .. } => Some(actions),
            _ => None,
        })
        .flatten()
        .filter(|action| matches!(action, Action::UseTool(call) if call.name == topics::SAY))
        .count()
}

struct CameBack {
    since: Since,
    beyond_cards: bool,
}

fn owner_turn(conversation: &[Entry]) -> Option<(&Message, CameBack)> {
    let last = conversation.iter().rposition(|entry| match entry {
        Entry::Heard { message, .. } => {
            ![confirm::DECISION, topics::TOPIC].contains(&message.address.channel.as_str())
        }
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
    let from_topics: Vec<usize> = since
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            matches!(entry, Entry::Heard { message, .. }
                if message.address.channel.as_str() == topics::TOPIC)
        })
        .map(|(at, _)| at)
        .collect();
    let goes_on = from_topics
        .iter()
        .zip(1..)
        .all(|(at, heard)| still_at_work(&since[..*at]) || topics_asked(&since[..*at]) >= heard);
    if !goes_on {
        return None;
    }
    if !from_topics.is_empty() {
        return Some((
            message,
            CameBack {
                since: Since::OtherTopic,
                beyond_cards: true,
            },
        ));
    }
    let (mut own, mut listed) = (Vec::new(), Vec::new());
    let calls = conversation
        .iter()
        .filter_map(|entry| match entry {
            Entry::Acted { actions, .. } => Some(actions),
            _ => None,
        })
        .flatten();
    for action in calls {
        match action {
            Action::UseTool(call) if call.name.as_str() == card_answers::LIST => {
                listed.push(call.id.as_str());
            }
            Action::UseTool(call) if tells_only_its_own(&call.name) => {
                own.push(call.id.as_str());
            }
            _ => {}
        }
    }
    let only = |calls: &[&str]| {
        since.iter().all(|entry| match entry {
            Entry::ToolReturned { call, .. } => calls.contains(&call.as_str()),
            Entry::Heard { message, .. } => matches!(
                confirm::told_about(&message.id),
                Some((_, Some(call))) if calls.contains(&call.as_str())
            ),
            Entry::SubSessionReturned { .. } => false,
            _ => true,
        })
    };
    let since = if only(&own) {
        Since::OnlyOwn
    } else {
        Since::Outside
    };
    own.append(&mut listed);
    let beyond_cards = !only(&own);
    Some((
        message,
        CameBack {
            since,
            beyond_cards,
        },
    ))
}

/// Whether the results of the tool `name` hold only what dotori itself says.
pub(crate) fn tells_only_its_own(name: &str) -> bool {
    name == card_answers::ANSWER
        || OWN_TOOLS.contains(&name)
        || SAYS_ONLY_ITS_OWN.contains(&name)
        || OWNER_TURN_TOOLS.contains(&name)
        || OWN_TOPIC_TOOLS.contains(&name)
        || connector_changes::MUTATING.contains(&name)
}

pub(crate) fn ms(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// The main session's tools: memory, the owner's instructions, routines and linked sites, then
/// the shared ones.
#[derive(Clone)]
pub(crate) struct MainTools {
    pub(crate) turn: Arc<OwnerTurn>,
    /// What the model carries that bears on what it may send to the web.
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
    /// The conversation topic tools (`list_topics`, `read_topic`, `say_to_topic`, `add_topic`,
    /// `remove_topic`).
    pub(crate) topics: Option<Arc<TopicTools>>,
    /// The tools for a card the owner answers in words (`list_cards`, `answer_card`).
    pub(crate) cards: Option<Arc<CardAnswers>>,
    /// The connector management tools (`list_connectors`, `read_connector`,
    /// `save_connector`, `remove_connector`).
    pub(crate) connectors: Option<Arc<ConnectorTools>>,
    pub(crate) shared: Arc<dyn Toolbox>,
}

impl MainTools {
    fn after_outside(&self, call: &ToolCall) -> Option<(Arc<Asking>, Spoke)> {
        let name = call.name.as_str();
        let turn = self.turn.current()?;
        let goes_on = match turn.since {
            Since::OnlyOwn => false,
            Since::Outside => {
                ALLOWED_ON_A_CARD.contains(&name) || JUDGED_AFTER_OUTSIDE.contains(&name)
            }
            Since::OtherTopic => JUDGED_AFTER_OUTSIDE.contains(&name),
        };
        if !goes_on {
            return None;
        }
        Some((Arc::clone(&self.leave.as_ref()?.asking), turn.spoke))
    }

    async fn run_after_outside(
        &self,
        call: ToolCall,
        asking: Arc<Asking>,
        spoke: Spoke,
    ) -> Result<ToolOutput, ToolError> {
        let name = call.name.as_str();
        let by = spoke.by();
        let allowed = self.as_spoken(current_topic(), spoke);
        if JUDGED_AFTER_OUTSIDE.contains(&name) {
            let described = self
                .specs()
                .into_iter()
                .find(|spec| spec.name.as_str() == name)
                .map(|spec| spec.description);
            match asking.judged(&call, described.as_deref()).await {
                Verdict::Runs => return allowed.run(call).await,
                Verdict::Stopped(why) => return Err(judge::told(&why)),
                Verdict::Fails(why) => return Err(ToolError::new(why)),
                Verdict::Asks => {}
            }
        }
        if ALLOWED_ON_A_CARD.contains(&name) {
            return asking.ask(call, Arc::new(allowed), by).await;
        }
        Err(ToolError::new(String::from(
            "whether the owner asked for this could not be checked just now, so nothing changed",
        )))
    }

    async fn read_memory(&self, input: &Value) -> Result<String, String> {
        let known = self.memory.known(belonging::called(input)?).await?;
        known
            .map(|known| belonging::told_known(&known))
            .map_err(belonging::refused)
    }

    async fn memory_written_here(&self) -> Result<(), String> {
        time::timeout(WRITTEN_WAIT, self.memory.led())
            .await
            .map_err(|_| String::from("memory cannot be written on this PC yet; nothing changed"))
    }

    fn as_spoken(&self, topic: Option<String>, spoke: Spoke) -> Self {
        Self {
            turn: Arc::new(OwnerTurn::allowed(topic, spoke)),
            ..self.clone()
        }
    }

    /// The tools that run a call the owner allowed in the conversation `topic`, for a card an
    /// earlier main session showed. A message that is no longer in the record allows nothing.
    pub(crate) async fn allowed(&self, by: &By, topic: Option<&str>) -> Option<Arc<dyn Toolbox>> {
        match by {
            By::Spoken(message) => {
                let spoke: Spoke = serde_json::from_str(message).ok()?;
                self.store
                    .heard(&spoke.channel, &spoke.message)
                    .await
                    .ok()??;
                Some(Arc::new(self.as_spoken(topic.map(str::to_owned), spoke)))
            }
            By::Connectors => self.connectors.as_ref().map(|tools| tools.allowed()),
            By::Routines => Some(self.allowed_routine()),
            By::Tools | By::Form | By::Screen => None,
        }
    }

    async fn edit_memory(&self, input: &Value) -> Result<String, String> {
        self.turn.spoke()?;
        let change = belonging::asked(input)?;
        self.memory_written_here().await?;
        let named = match change {
            Change::Belongs {
                member,
                of,
                belongs,
            } => {
                let tie = self.memory.belong(member, of, belongs).await?;
                return tie
                    .map(|tie| belonging::told(&tie, belongs))
                    .map_err(belonging::refused);
            }
            Change::Join { thing, of } => self.memory.join(thing, of).await?,
            Change::Rename { thing, name } => self.memory.rename(thing, name).await?,
        };
        named.map(belonging::told_name).map_err(belonging::refused)
    }

    async fn add_fact(&self, input: &Value) -> Result<String, String> {
        let spoke = self.turn.spoke()?;
        let (text, about) = told(input)?;
        let record = time::timeout(
            WRITTEN_WAIT,
            self.store.once_heard(&spoke.channel, &spoke.message),
        )
        .await
        .map_err(|_| "the owner's message could not be written to the record; nothing was kept")?
        .map_err(|error| error.to_string())?;
        self.memory_written_here().await?;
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
             the fact in {language} as one sentence, and name who or what else it is about. ",
            reads_alone!(),
            " Keep one thing in each fact, and call it again for another, so each can \
             change on its own. ",
            owner_unnamed!(),
            " A rule for how you should answer is an instruction, not a fact."
        ),
        language = language.english_name()
    )
}

fn edit_instructions_description(language: Language) -> String {
    format!(
        "Changes the owner's instructions when the owner asks for a lasting change in how you \
         answer or work, such as which channel a kind of work goes to or that a sub-session does it, or to drop something they \
         told you to keep. Leave `topic` out for what holds in every channel, and give it only \
         when the owner means one channel alone, such as \"in this channel\". Give the exact part to change as `from` and what it becomes as `to`. \
         Write `to` in {language}; keep a name or a phrase the owner asked for exactly as they \
         gave it. Leave `to` empty to remove that part, with its line break when a whole line \
         goes. Leave `from` empty to add `to` after what is already there.",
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
                                    "kind": { "enum": KINDS, "description": KIND_MEANING },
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
                        "to": { "type": "string", "maxLength": instructions::MAX_LENGTH },
                        TOPIC: {
                            "type": "string",
                            "description": "That channel's name or id, or `default` for the default conversation."
                        }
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
                     the hosts each may be sent to and its account's id. Passwords and values stay in the vault, and \
                     you never see them.",
                ),
                input_schema: json!({ "type": "object", "properties": {} }).to_string(),
            },
        ];
        specs.extend(belonging::specs());
        specs.extend(routine_specs());
        if self.rooms.is_some() {
            specs.extend(RoomReading::specs());
        }
        if self.topics.is_some() {
            specs.extend(TopicTools::specs());
        }
        if self.cards.is_some() {
            specs.extend(CardAnswers::specs());
        }
        if self.connectors.is_some() {
            specs.extend(ConnectorTools::specs());
        }
        specs.extend(self.shared.specs().into_iter().filter(|spec| {
            !OWN_TOOLS.contains(&spec.name.as_str())
                && !room_reading::TOOLS.contains(&spec.name.as_str())
                && !topics::TOOLS.contains(&spec.name.as_str())
                && !card_answers::TOOLS.contains(&spec.name.as_str())
                && !OWN_CONNECTOR_TOOLS.contains(&spec.name.as_str())
        }));
        specs
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        if OWN_TOOLS.contains(&call.name.as_str()) {
            return !JUDGED_AFTER_OUTSIDE.contains(&call.name.as_str())
                && self.after_outside(call).is_some();
        }
        if OWN_CONNECTOR_TOOLS.contains(&call.name.as_str()) {
            return self.connectors.is_some()
                && connector_changes::MUTATING.contains(&call.name.as_str());
        }
        !room_reading::TOOLS.contains(&call.name.as_str())
            && !topics::TOOLS.contains(&call.name.as_str())
            && !card_answers::TOOLS.contains(&call.name.as_str())
            && self.shared.waits_for_owner(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        CHANGES.contains(&call.name.as_str())
            || (!OWN_TOOLS.contains(&call.name.as_str())
                && !room_reading::TOOLS.contains(&call.name.as_str())
                && !topics::TOOLS.contains(&call.name.as_str())
                && !card_answers::TOOLS.contains(&call.name.as_str())
                && !OWN_CONNECTOR_TOOLS.contains(&call.name.as_str())
                && self.shared.holds_words(call))
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if call.name == EDIT_INSTRUCTIONS {
            return Box::pin(self.edit_instructions(call));
        }
        if let Some((asking, spoke)) = self.after_outside(&call) {
            return Box::pin(self.run_after_outside(call, asking, spoke));
        }
        if [routines::ADD, routines::EDIT].contains(&call.name.as_str()) {
            return Box::pin(self.routine(call));
        }
        if OWNER_TURN_TOOLS.contains(&call.name.as_str()) {
            if let Err(detail) = self.turn.owners() {
                return Box::pin(async { Err(ToolError::new(detail)) });
            }
            return self.shared.run(call);
        }
        if OWN_CONNECTOR_TOOLS.contains(&call.name.as_str())
            && let Some(connector_tools) = self.connectors.clone()
        {
            let turn = Arc::clone(&self.turn);
            return Box::pin(async move { connector_tools.run(&turn, call).await });
        }
        if room_reading::TOOLS.contains(&call.name.as_str())
            && let Some(rooms) = self.rooms.clone()
        {
            return Box::pin(async move {
                let input: Value = serde_json::from_str(&call.input)
                    .map_err(|error| ToolError::new(format!("the input is not JSON: {error}")))?;
                rooms
                    .run(&call.name, &input)
                    .await
                    .map(ToolOutput::from)
                    .map_err(ToolError::new)
            });
        }
        if topics::TOOLS.contains(&call.name.as_str())
            && let Some(topic_tools) = self.topics.clone()
        {
            return Box::pin(async move {
                let input: Value = serde_json::from_str(&call.input)
                    .map_err(|error| ToolError::new(format!("the input is not JSON: {error}")))?;
                topic_tools
                    .run(&call.name, &input)
                    .await
                    .map(ToolOutput::from)
                    .map_err(ToolError::new)
            });
        }
        if card_answers::TOOLS.contains(&call.name.as_str())
            && let Some(cards) = self.cards.clone()
        {
            return Box::pin(async move {
                let input: Value = serde_json::from_str(&call.input)
                    .map_err(|error| ToolError::new(format!("the input is not JSON: {error}")))?;
                cards
                    .run(&call, &input)
                    .await
                    .map(ToolOutput::from)
                    .map_err(ToolError::from)
            });
        }
        if !OWN_TOOLS.contains(&call.name.as_str()) {
            return self.shared.run(call);
        }
        Box::pin(async move {
            let input: Value = serde_json::from_str(&call.input)
                .map_err(|error| ToolError::new(format!("the input is not JSON: {error}")))?;
            let done = match call.name.as_str() {
                ADD_FACT => self.add_fact(&input).await.map(Told::happened),
                EDIT_MEMORY => self.edit_memory(&input).await.map(Told::happened),
                READ_MEMORY => self.read_memory(&input).await.map(Told::happened),
                _ => {
                    let turn = Arc::clone(&self.turn);
                    let routines = Arc::clone(&self.routines);
                    let sites = self.sites.clone();
                    let vault = self.leave.as_ref().map(|leave| Arc::clone(&leave.vault));
                    tokio::task::spawn_blocking(move || match call.name.as_str() {
                        LIST_ROUTINES => Ok(Told::happened(routines.listed())),
                        LIST_VAULT => Ok(sites.map_or_else(
                            || Told::happened("The vault cannot be read here."),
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
                            Ok(Told::happened(removed))
                        }),
                    })
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|done| done)
                }
            };
            done.map(ToolOutput::from).map_err(ToolError::new)
        })
    }
}

mod belonging;
pub(crate) mod card_answers;
pub(crate) mod connector_changes;
mod instructing;
mod model;
mod routine_changes;

use belonging::Change;
use belonging::EDIT_MEMORY;
use belonging::READ_MEMORY;
pub(crate) use card_answers::CardAnswers;
pub(crate) use connector_changes::ConnectorTools;
pub(crate) use connector_changes::shown as connector_shown;
pub(crate) use model::MainModel;
use routine_changes::routine_specs;
pub(crate) use routine_changes::shown as routine_shown;

#[cfg(test)]
#[path = "main_tools.test.rs"]
mod tests;
