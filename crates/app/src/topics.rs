//! Conversation topics: per-topic storage in `topics.sqlite3`, LWW peer sync across linked PCs,
//! window topic action handling, cross-topic delivery (`TopicChannel`), and the main session's
//! topic tools (`list_topics`, `read_topic`, `say_to_topic`, `add_topic`, `remove_topic`).

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use dotori_connectors::attachment::Named;
use dotori_connectors::attachment::result_file;
use dotori_connectors::channel::ANSWERED;
use dotori_connectors::channel::TOPIC as TOPIC_CHANNEL;
use dotori_connectors::channel::app::APP;
use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::TopicAction;
use dotori_connectors::channel::app::TopicMeta;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::record::sqlite::Numbered;
use dotori_connectors::record::sqlite::Past;
use dotori_connectors::versioned;
use dotori_core::BoxFuture;
use dotori_core::carried::every_file_mut;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::clock::now_ms;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::lock::locked;
use dotori_core::message::Attachment;
use dotori_core::message::Audience;
use dotori_core::message::Content;
use dotori_core::message::Incoming;
use dotori_core::message::Place;
use dotori_core::tool::Told;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::origin;
use dotori_core::tool::topic as current_topic;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::params;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use tokio::sync::Notify;
use tokio::sync::mpsc;

use crate::home::Home;
use crate::identity;
use crate::instructions;
use crate::instructions::Refused;
use crate::main_tools::OwnerTurn;
use crate::pc_tools::PcTools;
use crate::places;
use crate::routines::Routines;

pub(crate) const TOPIC: &str = TOPIC_CHANNEL;
pub(crate) const LIST: &str = "list_topics";
pub(crate) const READ: &str = "read_topic";
pub(crate) const SAY: &str = "say_to_topic";
pub(crate) const ADD: &str = "add_topic";
pub(crate) const REMOVE: &str = "remove_topic";
pub(crate) const TOOLS: [&str; 5] = [LIST, READ, SAY, ADD, REMOVE];
pub(crate) const MAX_NAME_CHARS: usize = 60;
pub(crate) const MAX_TOPIC_HOPS: u8 = 4;

const LIST_NAME: ToolName = ToolName::own(LIST);
const READ_NAME: ToolName = ToolName::own(READ);
const SAY_NAME: ToolName = ToolName::own(SAY);
const ADD_NAME: ToolName = ToolName::own(ADD);
const REMOVE_NAME: ToolName = ToolName::own(REMOVE);

pub(crate) const DEFAULT_PLACE: &str = "default";
const SENDER_PREFIX: &str = "topic:";
pub(crate) const MAX_SEND_CHARS: usize = 8_000;
const MAX_SEND_FILES: usize = 10;
const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 50;
const MESSAGE_CHARS: usize = 1500;
const PAGE_CHARS: usize = 12_000;
const PEER_KIND: &str = "topics";

const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS topics (\
    id TEXT PRIMARY KEY, name TEXT NOT NULL, created_ms INTEGER NOT NULL, \
    changed_ms INTEGER NOT NULL, removed INTEGER NOT NULL); \
    CREATE TABLE IF NOT EXISTS topic_places (id TEXT PRIMARY KEY, place INTEGER NOT NULL); \
    CREATE TABLE IF NOT EXISTS topic_instructions (\
    id TEXT PRIMARY KEY, instructions TEXT NOT NULL, changed_ms INTEGER NOT NULL); \
    CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)";

const UPGRADES: &[versioned::Upgrade<'static>] = &[&|_| Ok(()), &|_| Ok(())];

/// The latest format of the file of topics this dotori reads.
#[cfg(feature = "window")]
pub(crate) fn format() -> i64 {
    versioned::format(UPGRADES)
}

const ARRANGED_MS: &str = "arranged_ms";

/// One topic row as synced across linked PCs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TopicCopy {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) created_ms: i64,
    pub(crate) changed_ms: i64,
    pub(crate) removed: bool,
}

/// The order the owner put the topics in, as synced across linked PCs. The whole order moves as
/// one, so every PC ends up with one the owner arranged and never with a mix of two. A topic it
/// does not name was made since, and shows above the ones it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TopicOrder {
    pub(crate) ids: Vec<String>,
    pub(crate) changed_ms: i64,
}

/// What the owner told the assistant to keep in the topic `id`, as synced across linked PCs. It
/// has a time of its own, so a PC with an older dotori, which does not know it, never undoes it by
/// telling the topic's row again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TopicInstructions {
    pub(crate) id: String,
    pub(crate) instructions: String,
    pub(crate) changed_ms: i64,
}

/// All that linked PCs tell each other about topics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shared {
    pub(crate) topics: Vec<TopicCopy>,
    pub(crate) order: Option<TopicOrder>,
    pub(crate) instructions: Vec<TopicInstructions>,
}

impl Shared {
    fn told(&self) -> Value {
        let mut told = json!({ "kind": PEER_KIND, "topics": self.topics });
        if let Some(order) = &self.order {
            told["order"] = json!(order);
        }
        if !self.instructions.is_empty() {
            told["instructions"] = json!(self.instructions);
        }
        told
    }

    fn heard(message: &Value) -> Option<Self> {
        Some(Self {
            topics: Vec::deserialize(message.get("topics")?).ok()?,
            order: message
                .get("order")
                .and_then(|order| TopicOrder::deserialize(order).ok()),
            instructions: message
                .get("instructions")
                .and_then(|told| Vec::deserialize(told).ok())
                .unwrap_or_default(),
        })
    }
}

/// Persistent LWW store of named conversation topics.
#[derive(Debug)]
pub(crate) struct Topics {
    path: PathBuf,
    connection: Mutex<Option<Connection>>,
    changed: Notify,
}

impl Topics {
    pub(crate) fn new(path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            path,
            connection: Mutex::new(None),
            changed: Notify::new(),
        })
    }

    pub(crate) fn of(home: &Home) -> Arc<Self> {
        Self::new(home.topics())
    }

    fn held<T>(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut held = locked(&self.connection);
        if held.is_none() {
            *held = Some(versioned::open(&self.path, "", SCHEMA, UPGRADES)?);
        }
        let opened = held.as_mut().ok_or_else(|| String::from("no connection"))?;
        let done = work(opened);
        if done.is_err() {
            *held = None;
        }
        done
    }

    /// Active (non-removed) topics: the ones the owner has not placed, newest first, then the
    /// others in the owner's order.
    pub(crate) fn list(&self) -> Result<Vec<TopicMeta>, String> {
        self.held(|connection| {
            let mut query = connection
                .prepare(
                    "SELECT id, name, created_ms, place, COALESCE(instructions, '') FROM topics \
                     LEFT JOIN topic_places USING (id) LEFT JOIN topic_instructions USING (id) \
                     WHERE removed = 0 ORDER BY place, created_ms DESC, id",
                )
                .map_err(|error| error.to_string())?;
            let rows = query
                .query_map([], |row| {
                    Ok(TopicMeta {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        created_ms: row.get(2)?,
                        place: row.get(3)?,
                        instructions: row.get(4)?,
                    })
                })
                .map_err(|error| error.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())
        })
    }

    /// All rows, including soft-deleted tombstones.
    pub(crate) fn all(&self) -> Result<Vec<TopicCopy>, String> {
        self.held(|connection| copies(connection).map_err(|error| error.to_string()))
    }

    /// All rows, the owner's order and the instructions, for LWW peer sync.
    pub(crate) fn shared(&self) -> Result<Shared, String> {
        self.held(|connection| {
            let read = || {
                Ok(Shared {
                    topics: copies(connection)?,
                    order: order(connection)?,
                    instructions: all_instructions(connection)?,
                })
            };
            read().map_err(|error: rusqlite::Error| error.to_string())
        })
    }

    /// Creates a new topic with `name` and notifies listeners.
    pub(crate) fn add(&self, name: &str, now: i64) -> Result<TopicMeta, String> {
        let name = clean_name(name)?;
        let id = uuid::Uuid::now_v7().to_string();
        let meta = TopicMeta {
            id: id.clone(),
            name: name.clone(),
            created_ms: now,
            place: None,
            instructions: String::new(),
        };
        self.held(|connection| {
            connection
                .execute(
                    "INSERT INTO topics (id, name, created_ms, changed_ms, removed) \
                     VALUES (?1, ?2, ?3, ?4, 0)",
                    params![id, name, now, now],
                )
                .map_err(|error| error.to_string())?;
            let _ = versioned::bump(connection);
            Ok(())
        })?;
        self.changed.notify_one();
        Ok(meta)
    }

    /// Soft-deletes a topic by `id`. Returns `true` if an active topic was removed.
    pub(crate) fn remove(&self, id: &str, now: i64) -> Result<bool, String> {
        let removed = self.held(|connection| {
            let existing: Option<(i64, i64)> = connection
                .query_row(
                    "SELECT changed_ms, removed FROM topics WHERE id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            let Some((prev_changed, prev_removed)) = existing else {
                return Ok(false);
            };
            if prev_removed != 0 {
                return Ok(false);
            }
            let changed_ms = now.max(prev_changed.saturating_add(1));
            connection
                .execute(
                    "UPDATE topics SET removed = 1, changed_ms = ?1 WHERE id = ?2",
                    params![changed_ms, id],
                )
                .map_err(|error| error.to_string())?;
            forget_instructions(connection, id).map_err(|error| error.to_string())?;
            let _ = versioned::bump(connection);
            Ok(true)
        })?;
        if removed {
            self.changed.notify_one();
        }
        Ok(removed)
    }

    /// Puts the active topics in the order of `ids`. Returns whether the order changed.
    pub(crate) fn arrange(&self, ids: &[String], now: i64) -> Result<bool, String> {
        let active: Vec<String> = self.list()?.into_iter().map(|topic| topic.id).collect();
        let mut wanted: Vec<String> = Vec::new();
        for id in ids {
            if active.contains(id) && !wanted.contains(id) {
                wanted.push(id.clone());
            }
        }
        let arranged = self.held(|connection| {
            versioned::immediate(connection, |connection| {
                let kept = order(connection)?;
                if wanted.is_empty() || kept.as_ref().is_some_and(|kept| kept.ids == wanted) {
                    return Ok(false);
                }
                let changed_ms = kept.map_or(now, |kept| now.max(kept.changed_ms + 1));
                keep_order(
                    connection,
                    &TopicOrder {
                        ids: wanted,
                        changed_ms,
                    },
                )?;
                versioned::bump(connection)?;
                Ok(true)
            })
            .map_err(|error| error.to_string())
        })?;
        if arranged {
            self.changed.notify_one();
        }
        Ok(arranged)
    }

    /// Keeps `text`, which the owner wrote over `base`, as what the assistant keeps in the active
    /// topic `here` alone (`None` is the default conversation), or nothing when it is empty. What
    /// changed there since `base` stays. Without a `base`, `text` replaces all. Returns whether
    /// the instructions changed.
    pub(crate) fn instruct(
        &self,
        here: Option<&str>,
        base: Option<&str>,
        text: &str,
        now: i64,
    ) -> Result<bool, String> {
        let done = self.change_instructions(here, now, |kept| {
            instructions::rewritten(base.unwrap_or(kept), kept, text)
        });
        match done {
            Err(Refused::NoTopic) => Ok(false),
            done => done.map_err(|refused| refused.worded()),
        }
    }

    /// Changes what the assistant keeps in the active topic `here` alone to what `work` makes of
    /// it. Returns whether that changed.
    pub(crate) fn change_instructions(
        &self,
        here: Option<&str>,
        now: i64,
        work: impl FnOnce(&str) -> Result<String, Refused>,
    ) -> Result<bool, Refused> {
        let id = here.unwrap_or(DEFAULT_PLACE);
        let changed = self
            .held(|connection| {
                versioned::immediate(connection, |connection| {
                    if !takes_instructions(connection, id)? {
                        return Ok(Err(Refused::NoTopic));
                    }
                    let kept = instructions_of(connection, id)?;
                    let before = kept.as_ref().map_or("", |kept| kept.instructions.as_str());
                    let instructions = match work(before) {
                        Ok(next) if next == before => return Ok(Ok(false)),
                        Ok(next) => next,
                        Err(refused) => return Ok(Err(refused)),
                    };
                    let changed_ms = kept.map_or(now, |kept| now.max(kept.changed_ms + 1));
                    keep_instructions(
                        connection,
                        &TopicInstructions {
                            id: id.to_owned(),
                            instructions,
                            changed_ms,
                        },
                    )?;
                    versioned::bump(connection)?;
                    Ok(Ok(true))
                })
                .map_err(|error| error.to_string())
            })
            .map_err(Refused::Unsaved)??;
        if changed {
            self.changed.notify_one();
        }
        Ok(changed)
    }

    /// What the owner told the assistant to keep in the topic `here` alone, or empty.
    pub(crate) fn instructions(&self, here: Option<&str>) -> Result<String, String> {
        let id = here.unwrap_or(DEFAULT_PLACE);
        self.held(|connection| instructions_of(connection, id).map_err(|error| error.to_string()))
            .map(|kept| kept.map(|kept| kept.instructions).unwrap_or_default())
    }

    /// Finds an active topic by exact id or exact name (case-insensitive fallback if unique).
    pub(crate) fn find(&self, query: &str) -> Result<Option<TopicMeta>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(None);
        }
        let list = self.list()?;
        if let Some(exact_id) = list.iter().find(|topic| topic.id == query) {
            return Ok(Some(exact_id.clone()));
        }
        let exact = list.iter().any(|topic| topic.name == query);
        let lowered = query.to_lowercase();
        let mut matches = list.into_iter().filter(|topic| {
            if exact {
                topic.name == query
            } else {
                topic.name.to_lowercase() == lowered
            }
        });
        let first = matches.next();
        if matches.next().is_some() {
            return Err(format!(
                "more than one topic is called `{query}`; pass its `id` from `list_topics`"
            ));
        }
        Ok(first)
    }

    /// The active topic `query` means, by its id or name, and what the owner knows it as. The
    /// default conversation has no id, and goes by `default` or the assistant's name.
    pub(crate) fn target(&self, query: &str) -> Result<(Option<String>, String), String> {
        let query = query.trim();
        let assistant = identity::name();
        if query == DEFAULT_PLACE {
            return Ok((None, assistant));
        }
        match self.find(query)? {
            Some(meta) => Ok((Some(meta.id), meta.name)),
            None if query.eq_ignore_ascii_case(&assistant) => Ok((None, assistant)),
            None => Err(format!("there is no topic `{query}`")),
        }
    }

    /// What the model answering in `here` is told of the owner's topics after its system prompt,
    /// or `None` while the owner has none or they cannot be read.
    pub(crate) fn context(&self, here: Option<&str>) -> Option<String> {
        match self.list() {
            Ok(list) => told(&list, here),
            Err(error) => {
                eprintln!("dotori: topics could not be read: {error}");
                None
            }
        }
    }

    /// Whether `id` names an active (non-removed) topic.
    pub(crate) fn has_active(&self, id: &str) -> Result<bool, String> {
        self.held(|connection| is_active(connection, id).map_err(|error| error.to_string()))
    }

    /// Merges the topics received from a linked PC using LWW (`changed_ms`), each row and each
    /// topic's instructions on their own and the order as one. Two orders, or two instructions of
    /// one topic, changed in the same millisecond settle on the same one on every PC.
    pub(crate) fn take(&self, shared: Shared) -> Result<bool, String> {
        let changed = self.held(|connection| {
            let tx = connection
                .transaction()
                .map_err(|error| error.to_string())?;
            let mut changed = false;
            for copy in shared.topics {
                if copy.id.trim().is_empty()
                    || copy.id == "main"
                    || copy.id == DEFAULT_PLACE
                    || copy.id.contains(':')
                    || copy.name.trim().is_empty()
                {
                    continue;
                }
                let existing: Option<(i64, i64)> = tx
                    .query_row(
                        "SELECT changed_ms, removed FROM topics WHERE id = ?1",
                        [&copy.id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()
                    .map_err(|error| error.to_string())?;
                let wins = match existing {
                    None => true,
                    Some((local_changed, local_removed)) => {
                        copy.changed_ms > local_changed
                            || (copy.changed_ms == local_changed
                                && copy.removed
                                && local_removed == 0)
                    }
                };
                if wins {
                    tx.execute(
                        "INSERT INTO topics (id, name, created_ms, changed_ms, removed) \
                         VALUES (?1, ?2, ?3, ?4, ?5) \
                         ON CONFLICT(id) DO UPDATE SET \
                             name = excluded.name, \
                             created_ms = excluded.created_ms, \
                             changed_ms = excluded.changed_ms, \
                             removed = excluded.removed",
                        params![
                            copy.id,
                            copy.name,
                            copy.created_ms,
                            copy.changed_ms,
                            i64::from(copy.removed)
                        ],
                    )
                    .map_err(|error| error.to_string())?;
                    if copy.removed {
                        forget_instructions(&tx, &copy.id).map_err(|error| error.to_string())?;
                    }
                    changed = true;
                }
            }
            for theirs in &shared.instructions {
                changed |= take_instructions(&tx, theirs).map_err(|error| error.to_string())?;
            }
            if let Some(theirs) = shared.order {
                let ours = order(&tx).map_err(|error| error.to_string())?;
                let wins = ours.is_none_or(|ours| {
                    (theirs.changed_ms, &theirs.ids) > (ours.changed_ms, &ours.ids)
                });
                if wins {
                    keep_order(&tx, &theirs).map_err(|error| error.to_string())?;
                    changed = true;
                }
            }
            if changed {
                let _ = versioned::bump(&tx);
            }
            tx.commit().map_err(|error| error.to_string())?;
            Ok(changed)
        })?;
        if changed {
            self.changed.notify_one();
        }
        Ok(changed)
    }

    /// Resolves once a topic was changed or merged here.
    pub(crate) async fn wake(&self) {
        self.changed.notified().await;
    }

    /// Pushes the active topic list and the default conversation's instructions to `app`.
    pub(crate) fn sync_to(&self, app: &AppChannel) {
        match self.instructions(None) {
            Ok(instructions) => app.set_default_instructions(instructions),
            Err(error) => {
                eprintln!("dotori: the main channel's instructions could not be read: {error}");
            }
        }
        match self.list() {
            Ok(list) => app.set_topics(list),
            Err(error) => eprintln!("dotori: topics could not be read: {error}"),
        }
    }
}

fn copies(connection: &Connection) -> rusqlite::Result<Vec<TopicCopy>> {
    connection
        .prepare("SELECT id, name, created_ms, changed_ms, removed FROM topics ORDER BY id")?
        .query_map([], |row| {
            Ok(TopicCopy {
                id: row.get(0)?,
                name: row.get(1)?,
                created_ms: row.get(2)?,
                changed_ms: row.get(3)?,
                removed: row.get::<_, i64>(4)? != 0,
            })
        })?
        .collect()
}

fn is_active(connection: &Connection, id: &str) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM topics WHERE id = ?1 AND removed = 0)",
        [id],
        |row| row.get(0),
    )
}

fn takes_instructions(connection: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(id == DEFAULT_PLACE || is_active(connection, id)?)
}

fn told_instructions(row: &rusqlite::Row<'_>) -> rusqlite::Result<TopicInstructions> {
    Ok(TopicInstructions {
        id: row.get(0)?,
        instructions: row.get(1)?,
        changed_ms: row.get(2)?,
    })
}

fn all_instructions(connection: &Connection) -> rusqlite::Result<Vec<TopicInstructions>> {
    connection
        .prepare("SELECT id, instructions, changed_ms FROM topic_instructions ORDER BY id")?
        .query_map([], told_instructions)?
        .collect()
}

fn instructions_of(
    connection: &Connection,
    id: &str,
) -> rusqlite::Result<Option<TopicInstructions>> {
    connection
        .query_row(
            "SELECT id, instructions, changed_ms FROM topic_instructions WHERE id = ?1",
            [id],
            told_instructions,
        )
        .optional()
}

fn keep_instructions(connection: &Connection, kept: &TopicInstructions) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO topic_instructions (id, instructions, changed_ms) VALUES (?1, ?2, ?3) \
         ON CONFLICT (id) DO UPDATE SET \
             instructions = excluded.instructions, changed_ms = excluded.changed_ms",
        params![kept.id, kept.instructions, kept.changed_ms],
    )?;
    Ok(())
}

fn forget_instructions(connection: &Connection, id: &str) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM topic_instructions WHERE id = ?1", [id])?;
    Ok(())
}

fn take_instructions(
    connection: &Connection,
    theirs: &TopicInstructions,
) -> rusqlite::Result<bool> {
    let wins = instructions_of(connection, &theirs.id)?.is_none_or(|ours| {
        (theirs.changed_ms, &theirs.instructions) > (ours.changed_ms, &ours.instructions)
    });
    let fits = instructions::checked(&theirs.instructions).is_ok();
    if !wins || !fits || !takes_instructions(connection, &theirs.id)? {
        return Ok(false);
    }
    keep_instructions(connection, theirs)?;
    Ok(true)
}

fn order(connection: &Connection) -> rusqlite::Result<Option<TopicOrder>> {
    let changed_ms: Option<i64> = connection
        .query_row(
            "SELECT value FROM meta WHERE key = ?1",
            [ARRANGED_MS],
            |row| row.get(0),
        )
        .optional()?;
    let Some(changed_ms) = changed_ms else {
        return Ok(None);
    };
    let ids = connection
        .prepare("SELECT id FROM topic_places ORDER BY place")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(TopicOrder { ids, changed_ms }))
}

fn keep_order(connection: &Connection, order: &TopicOrder) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM topic_places", [])?;
    let mut place =
        connection.prepare("INSERT OR IGNORE INTO topic_places (id, place) VALUES (?1, ?2)")?;
    for (n, id) in order.ids.iter().enumerate() {
        place.execute(params![id, i64::try_from(n).unwrap_or(i64::MAX)])?;
    }
    connection.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![ARRANGED_MS, order.changed_ms],
    )?;
    Ok(())
}

const BEFORE_CARDS: &str = "\n\
     - Before a call that asks the owner for something on a card, say in the same reply, in one or \
     two short sentences, what you did so far and why you need them now. The owner may read only \
     these words and the card, in the default conversation. Do not say that what the call does is \
     done.";

const CARDS_HERE: &str = "\n\
     - The cards of every channel show here too. When the owner answers one in words, use \
     list_cards and answer_card. If you cannot tell which card they mean, ask.";

fn told(topics: &[TopicMeta], here: Option<&str>) -> Option<String> {
    if topics.is_empty() {
        return None;
    }
    let names: Vec<String> = topics
        .iter()
        .map(|topic| json!(topic.name).to_string())
        .collect();
    let (current, for_here) = match here {
        None => (
            String::from(" You are answering in the default conversation."),
            CARDS_HERE,
        ),
        Some(id) => (
            topics
                .iter()
                .find(|topic| topic.id == id)
                .map(|topic| format!(" You are answering in the channel {}.", json!(topic.name)))
                .unwrap_or_default(),
            BEFORE_CARDS,
        ),
    };
    Some(format!(
        "The owner's channels in dotori, each a conversation of its own: {}.{current}\n\
         - When the owner asks here for a job that belongs to another of these channels, pass it \
         there with say_to_topic before you do any of it. Do not do it or delegate it here, even \
         when it follows on from work done here.\n\
         - A job belongs to a channel when the owner said, now or earlier, that such work goes \
         there, or when it is plainly the work the channel is named after.\n\
         - Pass a job on in this same turn, unless it needs an answer that is still to come back \
         here. Nothing else you put off is passed on later by itself, so never tell the owner you \
         will do it next turn. If it cannot be passed on, say that it was not and what the owner \
         can do about it.\n\
         - What you can answer right away without doing any work, answer here.\n\
         - A request that another channel passed here and a routine's task stay in this \
         conversation. Do not pass them on to another channel. Handing the work to a sub-session \
         is not passing it on.\n\
         - In a room that others can read, you cannot pass a job on. Do it there as usual, and do \
         not name the owner's channels.\n\
         - When the owner says which channel a kind of work goes to, or how such work is to be \
         done, such as by a sub-session, no other channel hears it. Keep it with \
         edit_instructions without `topic`, so it holds in every channel.{for_here}",
        names.join(", ")
    ))
}

fn clean_name(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(String::from("`name` is empty"));
    }
    if trimmed.contains(['\n', '\r']) {
        return Err(String::from("`name` must be a single line"));
    }
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(format!(
            "`name` is too long (at most {MAX_NAME_CHARS} characters)"
        ));
    }
    Ok(trimmed.to_owned())
}

/// Takes topic sync messages from another PC. Returns whether the message was handled exclusively.
pub(crate) fn hear(
    topics: &Arc<Topics>,
    app: &Arc<AppChannel>,
    hub: &Arc<Hub>,
    heard: &Heard,
) -> bool {
    match heard.message.get("kind").and_then(Value::as_str) {
        Some("linked") => {
            let (topics, hub, key) = (
                Arc::clone(topics),
                Arc::clone(hub),
                heard.public_key.clone(),
            );
            tokio::task::spawn_blocking(move || {
                if let Ok(shared) = topics.shared() {
                    hub.send(&key, shared.told());
                }
            });
            false
        }
        Some(PEER_KIND) => {
            if let Some(shared) = Shared::heard(&heard.message) {
                let (topics, app, device) =
                    (Arc::clone(topics), Arc::clone(app), heard.device.clone());
                tokio::task::spawn_blocking(move || match topics.take(shared) {
                    Ok(true) => topics.sync_to(&app),
                    Ok(false) => {}
                    Err(error) => {
                        eprintln!("dotori: topics from {device} were not kept: {error}");
                    }
                });
            }
            true
        }
        _ => false,
    }
}

/// Broadcasts topic updates to linked PCs whenever local topics change.
pub(crate) async fn share(topics: Arc<Topics>, hub: Arc<Hub>) {
    let mut sent = tokio::task::spawn_blocking({
        let topics = Arc::clone(&topics);
        move || topics.shared().ok()
    })
    .await
    .ok()
    .flatten();
    loop {
        topics.wake().await;
        let shared = tokio::task::spawn_blocking({
            let topics = Arc::clone(&topics);
            move || topics.shared().ok()
        })
        .await
        .ok()
        .flatten();
        if let Some(shared) = shared
            && sent.as_ref() != Some(&shared)
        {
            hub.broadcast(&shared.told());
            sent = Some(shared);
        }
    }
}

/// Handles what connected windows ask to change about topics.
pub(crate) async fn handle_actions(
    mut actions: mpsc::UnboundedReceiver<TopicAction>,
    topics: Arc<Topics>,
    app: Arc<AppChannel>,
) {
    while let Some(action) = actions.recv().await {
        let topics = Arc::clone(&topics);
        let app = Arc::clone(&app);
        let _ = tokio::task::spawn_blocking(move || match action {
            TopicAction::Add { window, name } => match topics.add(&name, now_ms()) {
                Ok(meta) => {
                    topics.sync_to(&app);
                    app.open_topic_for(window, Some(meta.id));
                }
                Err(error) => eprintln!("dotori: could not add topic: {error}"),
            },
            TopicAction::Remove { id } => match topics.remove(&id, now_ms()) {
                Ok(true) => topics.sync_to(&app),
                Ok(false) => {}
                Err(error) => eprintln!("dotori: could not remove topic: {error}"),
            },
            TopicAction::Arrange { ids } => match topics.arrange(&ids, now_ms()) {
                Ok(true) => topics.sync_to(&app),
                Ok(false) => {}
                Err(error) => eprintln!("dotori: could not arrange topics: {error}"),
            },
            TopicAction::Instruct {
                id,
                before,
                instructions,
            } => match topics.instruct(id.as_deref(), before.as_deref(), &instructions, now_ms()) {
                Ok(true) => topics.sync_to(&app),
                Ok(false) => {}
                Err(error) => {
                    eprintln!("dotori: a topic's instructions were not kept: {error}");
                }
            },
        })
        .await;
    }
}

/// What a `channel = "topic"` place identifies: either an outgoing request from one topic to
/// another (whose `say` replies forward back automatically), or a reply returned to the requester.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TopicPlace {
    Request {
        from: Option<String>,
        to: Option<String>,
        hop: u8,
    },
    Reply {
        from: Option<String>,
    },
}

impl TopicPlace {
    pub(crate) fn encode(&self) -> String {
        match self {
            Self::Request { from, to, hop } => {
                format!(
                    "req:{}:{}:{hop}",
                    from.as_deref().unwrap_or(DEFAULT_PLACE),
                    to.as_deref().unwrap_or(DEFAULT_PLACE),
                )
            }
            Self::Reply { from } => {
                format!("{ANSWERED}{}", from.as_deref().unwrap_or(DEFAULT_PLACE))
            }
        }
    }

    pub(crate) fn parse(raw: &str) -> Option<Self> {
        if let Some(rest) = raw.strip_prefix("req:") {
            let mut parts = rest.split(':');
            let from = parts.next()?;
            let to = parts.next()?;
            let hop = parts.next()?;
            if parts.next().is_some() || from.is_empty() || to.is_empty() {
                return None;
            }
            return Some(Self::Request {
                from: decode_place_key(from),
                to: decode_place_key(to),
                hop: hop.parse().ok()?,
            });
        }
        let from = raw.strip_prefix(ANSWERED)?;
        if from.is_empty() || from.contains(':') {
            return None;
        }
        Some(Self::Reply {
            from: decode_place_key(from),
        })
    }

    /// The other topic involved in this cross-topic message (`None` for the default conversation).
    pub(crate) fn peer(&self) -> Option<&str> {
        match self {
            Self::Request { from, .. } | Self::Reply { from } => from.as_deref(),
        }
    }
}

fn decode_place_key(raw: &str) -> Option<String> {
    (raw != DEFAULT_PLACE).then(|| raw.to_owned())
}

/// Whether `place` on the `topic` channel carries a reply returned to a requesting topic.
pub(crate) fn is_reply_place(place: &str) -> bool {
    matches!(TopicPlace::parse(place), Some(TopicPlace::Reply { .. }))
}

/// The place of what the topic `id` answers in another conversation.
pub(crate) fn reply_place(id: &str) -> String {
    TopicPlace::Reply {
        from: Some(id.to_owned()),
    }
    .encode()
}

/// The display label carried in a `topic` channel sender name, stripping the `topic:` tag.
pub(crate) fn sender_label(who: &str) -> Option<&str> {
    who.strip_prefix(SENDER_PREFIX)
        .filter(|label| !label.is_empty())
}

/// How deep the topic that hears this message is in requests passed on from topic to topic. A
/// reply takes the asker back to where it was when it asked, so asking again and again does not
/// count as going deeper.
pub(crate) fn hop_of(id: &ExternalMessageId) -> Option<u8> {
    id.as_str()
        .strip_prefix("topic-")?
        .rsplit_once("-h")?
        .1
        .parse()
        .ok()
}

fn tagged_sender(label: &str) -> String {
    format!("{SENDER_PREFIX}{label}")
}

fn topic_message_id(hop: u8) -> ExternalMessageId {
    ExternalMessageId::new(format!("topic-{}-h{hop}", uuid::Uuid::now_v7()))
}

/// Internal channel that delivers `say_to_topic` requests and automatically returns each
/// target topic's `say` replies back to the requesting topic.
pub(crate) struct TopicChannel {
    id: ChannelId,
    topics: Arc<Topics>,
    tx: mpsc::UnboundedSender<Incoming>,
    rx: tokio::sync::Mutex<mpsc::UnboundedReceiver<Incoming>>,
}

impl TopicChannel {
    pub(crate) fn new(topics: Arc<Topics>) -> (Arc<Self>, mpsc::UnboundedSender<Incoming>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let channel = Arc::new(Self {
            id: ChannelId::parse(TOPIC).expect("a valid channel id"),
            topics,
            tx: tx.clone(),
            rx: tokio::sync::Mutex::new(rx),
        });
        (channel, tx)
    }
}

impl Channel for TopicChannel {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            let mut rx = self.rx.lock().await;
            while let Some(incoming) = rx.recv().await {
                if inbox.push(incoming).await.is_err() {
                    eprintln!("dotori: a topic message could not reach the main session");
                    return Ok(());
                }
            }
            Ok(())
        })
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            let Some(TopicPlace::Request { from, to, hop }) = TopicPlace::parse(place.as_str())
            else {
                return Ok(());
            };
            if let Some(ref target_id) = from {
                let topics = Arc::clone(&self.topics);
                let id = target_id.clone();
                let active = tokio::task::spawn_blocking(move || topics.has_active(&id))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or(false);
                if !active {
                    return Ok(());
                }
            }
            let sender_display = match &to {
                None => identity::name(),
                Some(id) => {
                    let topics = Arc::clone(&self.topics);
                    let lookup = id.clone();
                    tokio::task::spawn_blocking(move || topics.find(&lookup))
                        .await
                        .ok()
                        .and_then(Result::ok)
                        .flatten()
                        .map_or_else(|| id.clone(), |meta| meta.name)
                }
            };
            let reply = Incoming {
                id: topic_message_id(hop.saturating_sub(1)),
                place: Place::new(TopicPlace::Reply { from: to }.encode()),
                sender_id: ExternalUserId::new(TOPIC),
                sender_name: tagged_sender(&sender_display),
                content,
                audience: Audience::Owner,
                at: None,
                pc: None,
                topic: from,
            };
            self.tx.send(reply).map_err(|_| ChannelError {
                detail: String::from("topic delivery is not running"),
            })
        })
    }

    fn deliver_before_card(
        &self,
        place: Place,
        content: Content,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        match TopicPlace::parse(place.as_str()) {
            Some(TopicPlace::Request { from: None, .. }) => Box::pin(async { Ok(()) }),
            _ => self.deliver(place, content),
        }
    }

    fn private_place(&self) -> Place {
        Place::new("owner")
    }
}

/// The main session's tools for reading, messaging and managing conversation topics.
pub(crate) struct TopicTools {
    pub(crate) topics: Arc<Topics>,
    pub(crate) app: Arc<AppChannel>,
    pub(crate) record_folder: PathBuf,
    pub(crate) routines: Arc<Routines>,
    pub(crate) turn: Arc<OwnerTurn>,
    pub(crate) deliver: mpsc::UnboundedSender<Incoming>,
    pub(crate) pcs: Arc<PcTools>,
}

impl TopicTools {
    async fn found(&self, file: Named, known: &[Attachment]) -> Result<Attachment, String> {
        let path = file.path.clone();
        let own = self.pcs.name();
        let on =
            |held: &Attachment, pc: &str| places::same_name(held.pc.as_deref().unwrap_or(own), pc);
        let same: Vec<&Attachment> = known
            .iter()
            .rev()
            .filter(|held| held.path == path)
            .collect();
        let pc = match (&file.pc, same.first()) {
            (None, Some(last)) => {
                let last = last.pc.as_deref().unwrap_or(own);
                let elsewhere = !places::same_name(last, own);
                let here = elsewhere && Path::new(&path).exists();
                if here || same.iter().any(|held| !on(held, last)) {
                    return Err(format!(
                        "more than one PC has a file {path}. Give the `pc` of the one you mean."
                    ));
                }
                Some(last.to_owned())
            }
            _ => file.pc,
        };
        let held = pc.as_deref().and_then(|pc| {
            let held = same.iter().find(|held| on(held, pc))?;
            (!places::same_name(pc, own)).then(|| (*held).clone())
        });
        match (self.pcs.look_at(Named { path, pc }).await, held) {
            (Ok(found), _) => Ok(found),
            (Err(_), Some(held)) => Ok(held),
            (Err(error), None) => Err(Told::from(error).text()),
        }
    }

    pub(crate) fn specs() -> [ToolSpec; 5] {
        [
            ToolSpec {
                name: LIST_NAME.clone(),
                description: String::from(
                    "Lists the owner's conversation channels in dotori (called `topics` in tool \
                     names and shown to the owner as channels / 채널), including the default \
                     conversation and any named channels, with the instructions each has of its own, \
                     and marks which one you are currently answering in. Use it before `say_to_topic` or `read_topic` when you need \
                     a channel's name or id.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                })
                .to_string(),
            },
            ToolSpec {
                name: READ_NAME.clone(),
                description: String::from(
                    "Reads recent messages from another conversation channel in dotori (or the \
                     default conversation when `topic` is omitted or `default`). Use it when the \
                     owner refers to something discussed in another channel. Only available when \
                     answering the owner privately. Pass `before` from the result to read older \
                     messages.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "topic": {
                            "type": "string",
                            "description": "Channel id or name from `list_topics`, or `default` for the default conversation."
                        },
                        "before": {
                            "type": "string",
                            "description": "Record id; read messages older than this id."
                        },
                        "limit": {
                            "type": "integer",
                            "minimum": 1,
                            "maximum": MAX_LIMIT,
                            "description": "How many messages to read (default 20)."
                        }
                    },
                    "additionalProperties": false
                })
                .to_string(),
            },
            ToolSpec {
                name: SAY_NAME.clone(),
                description: String::from(
                    "Sends a message, question or task to another conversation channel in dotori \
                     so that channel handles it in its own separate context. Pass a channel id or \
                     name from `list_topics`, or `default` for the default conversation. When \
                     the target channel replies on that thread, its answer is delivered back here \
                     automatically. Do not call this to answer an incoming `channel=\"topic\"` \
                     request (answer that thread with `say` instead). Only available when \
                     answering the owner privately.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "topic": {
                            "type": "string",
                            "description": "Target channel id or name from `list_topics`, or `default` for the default conversation."
                        },
                        "message": {
                            "type": "string",
                            "maxLength": MAX_SEND_CHARS,
                            "description": "The request, question or information to send to that channel. That channel does not see this conversation, so give everything it needs. It numbers its own threads, so name none of yours."
                        },
                        "files": {
                            "type": "array",
                            "maxItems": MAX_SEND_FILES,
                            "items": Named::schema(),
                            "description": "The files that channel needs for this, such as one the owner told you to show it. No file goes along unless you name it here."
                        }
                    },
                    "required": ["topic", "message"],
                    "additionalProperties": false
                })
                .to_string(),
            },
            ToolSpec {
                name: ADD_NAME.clone(),
                description: String::from(
                    "Creates a new named conversation channel when the owner asks to start or \
                     add a channel.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": {
                            "type": "string",
                            "maxLength": MAX_NAME_CHARS,
                            "description": "Short channel name."
                        }
                    },
                    "required": ["name"],
                    "additionalProperties": false
                })
                .to_string(),
            },
            ToolSpec {
                name: REMOVE_NAME.clone(),
                description: String::from(
                    "Removes a named conversation channel by its id or name when the owner asks \
                     to delete it.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "topic": {
                            "type": "string",
                            "description": "Channel id or name from `list_topics`."
                        }
                    },
                    "required": ["topic"],
                    "additionalProperties": false
                })
                .to_string(),
            },
        ]
    }

    pub(crate) async fn run(&self, tool: &str, input: &Value) -> Result<String, String> {
        let asked_from = origin();
        let owner_only = asked_from
            .as_ref()
            .is_some_and(|asked| asked.audience == Some(Audience::Owner));
        match tool {
            LIST => {
                if !owner_only {
                    return Err(String::from(
                        "topics are private to the owner and cannot be listed in a shared room",
                    ));
                }
                let here = current_topic();
                let topics = Arc::clone(&self.topics);
                let (list, own) = tokio::task::spawn_blocking(move || {
                    Ok::<_, String>((topics.list()?, topics.instructions(None)?))
                })
                .await
                .map_err(|error| error.to_string())??;
                let items: Vec<Value> = list
                    .into_iter()
                    .map(|topic| {
                        let mut item = json!({
                            "id": topic.id,
                            "name": topic.name,
                            "current": here.as_deref() == Some(topic.id.as_str()),
                        });
                        if !topic.instructions.is_empty() {
                            item["instructions"] = Value::from(topic.instructions);
                        }
                        item
                    })
                    .collect();
                let mut listed = json!({
                    "current": here,
                    "default_current": here.is_none(),
                    "topics": items,
                });
                if !own.is_empty() {
                    listed["default_instructions"] = Value::from(own);
                }
                Ok(listed.to_string())
            }
            READ => {
                if !owner_only {
                    return Err(String::from(
                        "topics are private to the owner and cannot be read in a shared room",
                    ));
                }
                let raw_topic = input
                    .get("topic")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let (target_id, target_name) = match raw_topic {
                    None | Some(DEFAULT_PLACE) => (None, String::from(DEFAULT_PLACE)),
                    Some(query) => resolve_target(&self.topics, query).await?,
                };
                let before = input
                    .get("before")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned);
                let limit = match input.get("limit") {
                    None | Some(Value::Null) => DEFAULT_LIMIT,
                    Some(value) => value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| (1..=MAX_LIMIT).contains(n))
                        .ok_or_else(|| {
                            format!("`limit` must be a whole number from 1 to {MAX_LIMIT}")
                        })?,
                };
                let folder = self.record_folder.clone();
                let routines = Arc::clone(&self.routines);
                let query_topic = target_id.clone();
                let pcs = Arc::clone(&self.pcs);
                let page = tokio::task::spawn_blocking(move || {
                    let past = Past::open(&folder).map_err(|error| error.detail)?;
                    let stretch = past
                        .topic_recent(query_topic.as_deref(), before.as_deref(), limit)
                        .map_err(|error| error.detail)?;
                    let zone = routines.zone();
                    Ok::<_, String>(topic_page(
                        &past,
                        &pcs,
                        query_topic.as_deref(),
                        &target_name,
                        stretch.records,
                        stretch.more,
                        &zone,
                    ))
                })
                .await
                .map_err(|error| error.to_string())??;
                Ok(page)
            }
            SAY => {
                if !owner_only {
                    return Err(String::from(
                        "topics are private to the owner and cannot be messaged from a shared room",
                    ));
                }
                let hop = self.turn.topic_hop();
                if hop >= MAX_TOPIC_HOPS {
                    return Err(String::from(
                        "this request already came through several channels, so it is yours to \
                         do here. Do it now and answer its thread with `say`.",
                    ));
                }
                let query = input
                    .get("topic")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or("`topic` is required")?;
                let (target_id, target_name) = resolve_target(&self.topics, query).await?;
                let here = current_topic();
                if here == target_id {
                    return Err(String::from(
                        "you are already in this topic; answer here instead of sending to yourself",
                    ));
                }
                let raw_message = input
                    .get("message")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or("`message` is required")?;
                if raw_message.chars().count() > MAX_SEND_CHARS {
                    return Err(format!(
                        "`message` must be at most {MAX_SEND_CHARS} characters"
                    ));
                }
                let named: Vec<Named> = match input.get("files") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(files) => serde_json::from_value(files.clone())
                        .map_err(|error| format!("`files` does not read: {error}"))?,
                };
                if named.len() > MAX_SEND_FILES {
                    return Err(format!("send at most {MAX_SEND_FILES} files at once"));
                }
                let known = self.turn.files();
                let mut files = Vec::new();
                for file in named {
                    files.push(self.found(file, &known).await?);
                }
                let content = Content::with_attachments(raw_message, files)
                    .map_err(|error| error.to_string())?
                    .passing_on(self.turn.owner_said());
                let source_display = match &here {
                    None => identity::name(),
                    Some(id) => {
                        let topics = Arc::clone(&self.topics);
                        let lookup = id.clone();
                        tokio::task::spawn_blocking(move || topics.find(&lookup))
                            .await
                            .map_err(|error| error.to_string())??
                            .map_or_else(|| id.clone(), |meta| meta.name)
                    }
                };
                let next_hop = hop.saturating_add(1);
                let incoming = Incoming {
                    id: topic_message_id(next_hop),
                    place: Place::new(
                        TopicPlace::Request {
                            from: here,
                            to: target_id.clone(),
                            hop: next_hop,
                        }
                        .encode(),
                    ),
                    sender_id: ExternalUserId::new(TOPIC),
                    sender_name: tagged_sender(&source_display),
                    content,
                    audience: Audience::Owner,
                    at: None,
                    pc: None,
                    topic: target_id.clone(),
                };
                self.deliver
                    .send(incoming)
                    .map_err(|_| String::from("topic delivery is not running"))?;
                Ok(json!({
                    "sent": true,
                    "to": target_id.as_deref().unwrap_or(DEFAULT_PLACE),
                    "name": target_name,
                })
                .to_string())
            }
            ADD => {
                if !owner_only {
                    return Err(String::from(
                        "topics are private to the owner and cannot be added in a shared room",
                    ));
                }
                self.turn.direct_owner()?;
                let name = input
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("`name` is required")?
                    .to_owned();
                let topics = Arc::clone(&self.topics);
                let app = Arc::clone(&self.app);
                let meta = tokio::task::spawn_blocking(move || {
                    let meta = topics.add(&name, now_ms())?;
                    topics.sync_to(&app);
                    Ok::<_, String>(meta)
                })
                .await
                .map_err(|error| error.to_string())??;
                Ok(json!({
                    "id": meta.id,
                    "name": meta.name,
                })
                .to_string())
            }
            REMOVE => {
                if !owner_only {
                    return Err(String::from(
                        "topics are private to the owner and cannot be removed in a shared room",
                    ));
                }
                self.turn.direct_owner()?;
                let query = input
                    .get("topic")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .ok_or("`topic` is required")?
                    .to_owned();
                let topics = Arc::clone(&self.topics);
                let app = Arc::clone(&self.app);
                let removed = tokio::task::spawn_blocking(move || {
                    let Some(meta) = topics.find(&query)? else {
                        return Err(format!("there is no topic `{query}`"));
                    };
                    topics.remove(&meta.id, now_ms())?;
                    topics.sync_to(&app);
                    Ok::<_, String>(meta)
                })
                .await
                .map_err(|error| error.to_string())??;
                Ok(json!({
                    "removed": true,
                    "id": removed.id,
                    "name": removed.name,
                })
                .to_string())
            }
            _ => Err(format!("unknown topic tool `{tool}`")),
        }
    }
}

async fn resolve_target(
    topics: &Arc<Topics>,
    query: &str,
) -> Result<(Option<String>, String), String> {
    let store = Arc::clone(topics);
    let owned = query.to_owned();
    tokio::task::spawn_blocking(move || store.target(&owned))
        .await
        .map_err(|error| error.to_string())?
}

fn topic_page(
    past: &Past,
    pcs: &PcTools,
    topic: Option<&str>,
    name: &str,
    rows: Vec<Numbered>,
    more: Option<String>,
    zone: &TimeZone,
) -> String {
    let mut kept = Vec::new();
    let mut spent = 0;
    let mut older = more.is_some();
    let mut app_threads = std::collections::HashMap::new();
    'rows: for Numbered { id, mut record } in rows.into_iter().rev() {
        let time = record
            .at
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|since| i64::try_from(since.as_millis()).ok())
            .and_then(|at| local_time(at, zone));
        if !every_file_mut(&mut record.entry).is_empty()
            && let Ok(Some(device)) = past.device(&id)
        {
            pcs.name_places(&mut record.entry, &device);
        }
        let items = record_messages(
            past,
            topic,
            &mut app_threads,
            &id,
            &record.entry,
            pcs.result_pc(),
            time.as_deref(),
        );
        for item in items.into_iter().rev() {
            let files = item.get("files").map_or(0, |files| files.to_string().len());
            let cost = files + item["text"].as_str().map_or(0, |text| text.chars().count());
            if spent + cost > PAGE_CHARS && !kept.is_empty() {
                older = true;
                break 'rows;
            }
            spent += cost;
            kept.push(item);
        }
    }
    kept.reverse();
    let mut out = json!({
        "topic": topic.unwrap_or("default"),
        "name": name,
        "messages": kept,
    });
    if older {
        let cursor = out["messages"][0]["id"]
            .as_str()
            .map(str::to_owned)
            .or(more);
        if let Some(cursor) = cursor {
            out["older_before"] = json!(cursor);
        }
    }
    out.to_string()
}

fn record_messages(
    past: &Past,
    topic: Option<&str>,
    app_threads: &mut std::collections::HashMap<dotori_core::conversation::ThreadRef, bool>,
    id: &str,
    entry: &Entry,
    pc: Option<&str>,
    time: Option<&str>,
) -> Vec<Value> {
    let mut out = Vec::new();
    match entry {
        Entry::Heard { message, .. } if message.address.channel.as_str() == APP => {
            let mut item = json!({
                "id": id,
                "role": message.sender.role.name(),
                "text": clipped(message.content.as_str()),
            });
            if let Some(time) = time {
                item["time"] = json!(time);
            }
            with_files(&mut item, message.content.attachments());
            out.push(item);
        }
        Entry::Heard { message, .. } if message.address.channel.as_str() == TOPIC => {
            let mut item = json!({
                "id": id,
                "role": "topic",
                "from": sender_label(&message.sender.name).unwrap_or(message.sender.name.as_str()),
                "text": clipped(message.content.as_str()),
            });
            if let Some(time) = time {
                item["time"] = json!(time);
            }
            with_files(&mut item, message.content.attachments());
            out.push(item);
        }
        Entry::Acted { actions, .. } => {
            for action in actions {
                if let Action::Say {
                    thread, content, ..
                } = action
                    && !(content.as_str().trim().is_empty() && content.attachments().is_empty())
                {
                    if topic.is_none() {
                        let is_own = *app_threads.entry(*thread).or_insert_with(|| {
                            past.address(*thread, id, None)
                                .ok()
                                .flatten()
                                .is_some_and(|address| {
                                    let channel = address.channel.as_str();
                                    channel == APP || channel == TOPIC
                                })
                        });
                        if !is_own {
                            continue;
                        }
                    }
                    let mut item = json!({
                        "id": id,
                        "role": "you",
                        "text": clipped(content.as_str()),
                    });
                    if let Some(time) = time {
                        item["time"] = json!(time);
                    }
                    with_files(&mut item, content.attachments());
                    out.push(item);
                }
            }
        }
        Entry::SubSessionReturned { spec, files, .. } if !files.kept.is_empty() => {
            let kept: Vec<Value> = files
                .kept
                .iter()
                .filter_map(|file| {
                    let path = result_file(&spec.id, &file.name)?;
                    Some(file_item(&path.to_string_lossy(), file.size, pc))
                })
                .collect();
            let mut item = json!({
                "id": id,
                "role": "sub_session",
                "title": spec.title,
                "files": kept,
            });
            if let Some(time) = time {
                item["time"] = json!(time);
            }
            out.push(item);
        }
        _ => {}
    }
    out
}

fn with_files(item: &mut Value, files: &[Attachment]) {
    if !files.is_empty() {
        item["files"] = files
            .iter()
            .map(|file| file_item(&file.path, file.size, file.pc.as_deref()))
            .collect();
    }
}

fn file_item(path: &str, size: u64, pc: Option<&str>) -> Value {
    let mut item = json!({ "path": path, "bytes": size });
    if let Some(pc) = pc {
        item["pc"] = json!(pc);
    }
    item
}

fn clipped(text: &str) -> String {
    if text.chars().count() <= MESSAGE_CHARS {
        return text.to_owned();
    }
    let mut kept: String = text.chars().take(MESSAGE_CHARS).collect();
    kept.push('…');
    kept
}

fn local_time(ms: i64, zone: &TimeZone) -> Option<String> {
    let time = Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned_datetime(zone.clone());
    Some(time.strftime("%Y-%m-%d %H:%M").to_string())
}

#[cfg(test)]
#[path = "topics.test.rs"]
mod tests;
