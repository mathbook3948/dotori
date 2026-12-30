//! `search_memory`, which every session and coding agent shares. The daemon keeps memory and
//! answers on its channel, and this server forwards.

use dotori_core::tool::ToolName;
use serde_json::Value;
use serde_json::json;

use crate::Tool;
use crate::ToolFuture;
use crate::daemon_channel::Ask;
use crate::daemon_channel::Search;
use crate::daemon_channel::ask;
use dotori_link::door::Door;

/// How many hits a search shows when it does not say.
pub const DEFAULT_LIMIT: u64 = 10;
/// The most hits a search can ask for.
pub const MAX_LIMIT: u64 = 50;

pub(crate) fn limit_error() -> String {
    format!("`limit` must be from 1 to {MAX_LIMIT}")
}

/// `search_memory`: finds the facts the owner told and the earlier messages and answers, through
/// the daemon's channel.
#[derive(Debug)]
pub struct MemorySearch {
    channel: Door,
}

impl MemorySearch {
    pub fn new(channel: Door) -> Self {
        Self { channel }
    }
}

impl Tool for MemorySearch {
    fn name(&self) -> ToolName {
        ToolName::own("search_memory")
    }

    fn description(&self) -> &str {
        "Searches memory for these words, and for their meaning when that is set up, best \
         matches first. Facts the owner told you come first, and one with no subject is about \
         the owner: each shows its fact number, since when it is true, when it ended if a newer \
         fact replaced it, and the records it rests on. Then come the records of everything you \
         have heard and said: each shows its record number, time, place, and who said it, and \
         of a long one only the parts that match, with … where the rest is left out. Hits can \
         hold the owner's private messages: pass them on only to the owner."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "Words to look for." },
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT }
            },
            "required": ["query"]
        })
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            let query = arguments
                .get("query")
                .and_then(Value::as_str)
                .ok_or("`query` is required")?
                .to_owned();
            let limit = match arguments.get("limit") {
                None => DEFAULT_LIMIT,
                Some(limit) => limit
                    .as_u64()
                    .filter(|limit| (1..=MAX_LIMIT).contains(limit))
                    .ok_or_else(limit_error)?,
            };
            ask(
                &self.channel,
                "memory search",
                Ask::Search(Search { query, limit }),
            )
            .await
        })
    }
}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
