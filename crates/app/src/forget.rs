//! Erasing memory at the owner's request: facts and records, which the model finds with memory
//! search and names by number. The owner sees what they hold on a card and allows it. A fact
//! leaves the memory graph on every PC, and its records stay. Records leave the raw record, the
//! memory graph with the facts that rest on them alone, and the owner's other PCs.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use crate::words::words;
use dotori_connectors::peer::copies::Copies;
use dotori_connectors::record::sqlite::Described;
use dotori_connectors::record::sqlite::SqliteStore;
use dotori_core::BoxFuture;
use dotori_core::runtime::Forgets;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::Tool;
use dotori_mcp::ToolFuture;
use dotori_memory::Memory;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

/// The name of the tool that erases memory.
pub(crate) const FORGET: &str = "remove_memory";
/// The fields a card shows, as the keys the card turns into the owner's words.
pub(crate) const FACTS_SHOWN: &str = "facts_shown";
pub(crate) const RECORDS_SHOWN: &str = "records_shown";
pub(crate) const CARRIERS_SHOWN: &str = "carriers_shown";
/// What a card shows of an erase it has none of those fields for, as after dotori starts again
/// and shows the call as the model made it: how many it erases. What an erase took away is gone
/// for good, so nothing keeps its words to show them again.
pub(crate) const COUNTED: &str = "counted";
const MOST: usize = 50;
const SHOWN: usize = 300;

/// Erases memory for good.
pub(crate) struct Forget {
    pub(crate) store: SqliteStore,
    pub(crate) memory: Arc<Memory>,
    pub(crate) copies: Arc<OnceLock<Arc<Copies>>>,
    /// The agent running the main session here, if any, which drops what was erased.
    pub(crate) agent: Arc<Mutex<Option<Forgets>>>,
}

impl Tool for Forget {
    fn name(&self) -> ToolName {
        ToolName::own(FORGET)
    }

    fn description(&self) -> &str {
        "Erases memory for good, only when the owner asked you to forget or delete something. \
         Give `facts` and `records` by the numbers search_memory shows. A fact leaves memory \
         on every PC of the owner's, and the records it rests on stay. Records leave the \
         record, memory search and the owner's other PCs, and so does every record that \
         carries their numbers, such as a search result. A fact that rests only on erased \
         records leaves memory with them. Your own replies that repeated what they said carry \
         no number: search for those too and give their numbers. The owner sees what goes and \
         decides in the chat window."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "facts": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "The fact numbers search_memory shows."
                },
                "records": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "The record numbers search_memory shows, such as 019a…"
                }
            }
        })
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            let (ids, facts) = asked(&arguments)?;
            let mut said = Vec::new();
            let mut done = self.erase_facts(facts, &mut said).await;
            if done.is_ok() && !ids.is_empty() {
                done = self.erase_records(ids, &arguments, &mut said).await;
            }
            match done {
                Ok(()) => Ok(said.join(" ").into()),
                Err(error) if said.is_empty() => Err(error),
                Err(error) => {
                    said.push(format!("Then erasing stopped: {error}"));
                    Err(said.join(" "))
                }
            }
        })
    }
}

impl Forget {
    async fn erase_facts(&self, facts: Vec<String>, said: &mut Vec<String>) -> Result<(), String> {
        if facts.is_empty() {
            return Ok(());
        }
        let memory = Arc::clone(&self.memory);
        let (erased, failed) = tokio::task::spawn_blocking(move || {
            let mut erased = 0;
            for id in &facts {
                match memory.erase_fact(id) {
                    Ok(found) => erased += usize::from(found),
                    Err(error) => return (erased, Some(error)),
                }
            }
            (erased, None)
        })
        .await
        .map_err(|error| error.to_string())?;
        if erased > 0 || failed.is_none() {
            said.push(format!(
                "Erased {erased} fact(s) from memory on every PC. The records they rested on stay."
            ));
        }
        failed.map_or(Ok(()), Err)
    }

    async fn erase_records(
        &self,
        ids: Vec<String>,
        arguments: &Value,
        said: &mut Vec<String>,
    ) -> Result<(), String> {
        let carriers: Vec<String> = arguments
            .get("carriers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let forgotten = self
            .store
            .forget(ids, carriers)
            .await
            .map_err(|error| error.to_string())?;
        let running = self.agent.lock().expect("unpoisoned").clone();
        if let Some(agent) = running {
            agent.forget(forgotten.entries).await;
        }
        let memory = Arc::clone(&self.memory);
        let dropped = tokio::task::spawn_blocking(move || memory.drop_forgotten())
            .await
            .map_err(|error| error.to_string())
            .and_then(|dropped| dropped);
        if let Some(copies) = self.copies.get() {
            copies.forget(&forgotten.list);
        }
        said.push(format!(
            "Erased {} record(s). They are gone from the record and from memory search, and \
             the owner's other PCs forget them when they are linked. Do not repeat what they \
             held.",
            forgotten.list.len()
        ));
        if let Err(error) = dropped {
            said.push(format!(
                "Memory lets go of them on the next search: {error}"
            ));
        }
        Ok(())
    }
}

/// Shows the owner what an erase call would remove before it waits for their OK, by adding what
/// the facts and records say to the call. A number that is not there fails at once.
pub(crate) struct Previewed {
    pub(crate) inner: Arc<dyn Toolbox>,
    pub(crate) store: SqliteStore,
    pub(crate) memory: Arc<Memory>,
}

impl Toolbox for Previewed {
    fn specs(&self) -> Vec<ToolSpec> {
        self.inner.specs()
    }

    fn waits_for_owner(&self, call: &ToolCall) -> bool {
        self.inner.waits_for_owner(call)
    }

    fn holds_words(&self, call: &ToolCall) -> bool {
        self.inner.holds_words(call)
    }

    fn run(&self, mut call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if call.name != FORGET {
            return self.inner.run(call);
        }
        Box::pin(async move {
            call.input = worded(&self.store, &self.memory, &call.input, None)
                .await
                .map_err(ToolError::new)?;
            self.inner.run(call).await
        })
    }
}

/// `call` without what its card shows of the memory it would erase, as the record keeps it.
pub(crate) fn without_words(mut call: ToolCall) -> ToolCall {
    if call.name == FORGET
        && let Ok(Value::Object(mut input)) = serde_json::from_str(&call.input)
    {
        for shown in [FACTS_SHOWN, RECORDS_SHOWN, CARRIERS_SHOWN] {
            input.remove(shown);
        }
        call.input = Value::Object(input).to_string();
    }
    call
}

/// `call` with what its card shows of the memory it would erase, as it reads now, for a call the
/// record gave back. What is not there any more stays out.
pub(crate) async fn with_words(
    store: &SqliteStore,
    memory: &Arc<Memory>,
    mut call: ToolCall,
) -> ToolCall {
    if call.name == FORGET {
        let kept = serde_json::from_str::<Value>(&call.input)
            .ok()
            .and_then(|input| input.get("carriers").cloned());
        if let Ok(input) = worded(store, memory, &call.input, kept).await {
            call.input = input;
        }
    }
    call
}

async fn worded(
    store: &SqliteStore,
    memory: &Arc<Memory>,
    input: &str,
    carriers: Option<Value>,
) -> Result<String, String> {
    let arguments: Value =
        serde_json::from_str(input).map_err(|error| format!("the input is not JSON: {error}"))?;
    let (ids, facts) = asked(&arguments)?;
    let mut worded = json!({ "records": ids, "facts": facts });
    let mut facts_shown: Vec<String> = Vec::new();
    if !facts.is_empty() {
        let memory = Arc::clone(memory);
        let wanted = facts.clone();
        let found = tokio::task::spawn_blocking(move || memory.facts(&wanted))
            .await
            .map_err(|error| error.to_string())??;
        if let Some(missing) = facts
            .iter()
            .find(|id| !found.iter().any(|fact| &fact.id == *id))
        {
            return Err(format!(
                "there is no fact {missing}; find the fact numbers with search_memory \
                         first"
            ));
        }
        facts_shown.extend(found.iter().map(|fact| fact.text.replace('\n', " ")));
    }
    if !ids.is_empty() {
        let found = store.described(ids.clone()).await.map_err(|error| {
            format!("{error}; find the record numbers with search_memory first")
        })?;
        let carrying = store
            .carrying(ids.clone())
            .await
            .map_err(|error| format!("the records that carry them cannot be read: {error}"))?;
        let zone = TimeZone::system();
        let shown: Vec<String> = found.iter().map(|record| line(record, &zone)).collect();
        let carriers: Vec<&str> = carrying.iter().map(|record| record.id.as_str()).collect();
        worded["carriers"] = json!(carriers);
        worded[RECORDS_SHOWN] = json!(shown.join("\n"));
        if !carrying.is_empty() {
            let also: Vec<String> = carrying.iter().map(|record| line(record, &zone)).collect();
            worded[CARRIERS_SHOWN] = json!(also.join("\n"));
        }
        let memory = Arc::clone(memory);
        let erased: Vec<String> = ids
            .iter()
            .cloned()
            .chain(carriers.iter().map(|id| (*id).to_owned()))
            .collect();
        let along = tokio::task::spawn_blocking(move || memory.facts_resting_only_on(&erased))
            .await
            .map_err(|error| error.to_string())??;
        facts_shown.extend(
            along
                .iter()
                .filter(|fact| !facts.contains(&fact.id))
                .map(|fact| fact.text.replace('\n', " ")),
        );
    }
    if !facts_shown.is_empty() {
        worded[FACTS_SHOWN] = json!(facts_shown.join("\n"));
    }
    if let Some(carriers) = carriers {
        worded["carriers"] = carriers;
    }
    Ok(worded.to_string())
}

fn asked(arguments: &Value) -> Result<(Vec<String>, Vec<String>), String> {
    let listed = |key: &str| -> Result<Vec<String>, String> {
        arguments
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|id| id.as_str().map(|id| id.trim().to_owned()))
            .collect::<Option<Vec<String>>>()
            .map(|mut ids| {
                let mut seen = std::collections::HashSet::new();
                ids.retain(|id| seen.insert(id.clone()));
                ids
            })
            .ok_or_else(|| format!("each of `{key}` is a number as a string"))
    };
    let (ids, facts) = (listed("records")?, listed("facts")?);
    if ids.is_empty() && facts.is_empty() {
        return Err(String::from(
            "give `facts` or `records`, the numbers of what to erase",
        ));
    }
    if ids.len() + facts.len() > MOST {
        return Err(format!("erase at most {MOST} at a time"));
    }
    Ok((ids, facts))
}

/// One record as the forget card shows it.
pub(crate) fn line(record: &Described, zone: &TimeZone) -> String {
    let when = Timestamp::from_millisecond(record.at_ms)
        .map(|at| at.to_zoned_datetime(zone.clone()))
        .map(|at| at.strftime("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let chat = &words().chat;
    let who = match (&record.sender, record.kind.as_str()) {
        (Some(sender), _) => sender.clone(),
        (None, "acted") => String::from(chat.record_assistant),
        (None, "tool_returned") => String::from(chat.record_tool),
        (None, "sub_task_returned") => String::from(chat.record_sub_session),
        (None, kind) => kind.to_owned(),
    };
    let text = record
        .text
        .as_deref()
        .unwrap_or(chat.record_elsewhere)
        .replace('\n', " ");
    let mut cut: String = text.chars().take(SHOWN).collect();
    if cut.len() < text.len() {
        cut.push('…');
    }
    format!("{when} {who}: {cut}")
}

#[cfg(test)]
#[path = "forget.test.rs"]
mod tests;
