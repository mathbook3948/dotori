use std::sync::Arc;

use dotori_core::clock::now_ms;
use dotori_core::message::Audience;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::origin;
use serde_json::Map;
use serde_json::Value;

use crate::instructions;
use crate::topics::DEFAULT_PLACE;

use super::MainTools;
use super::TOPIC;

const CHANNEL: &str = "channel";

impl MainTools {
    /// Changes the instructions that hold in every topic, or those of the one topic `call` names.
    /// After something from outside, the change waits on a card, which names that topic. The
    /// topic is settled before the card shows, so what the owner allows is what changes.
    pub(super) async fn edit_instructions(&self, call: ToolCall) -> Result<ToolOutput, ToolError> {
        let after_outside = self.after_outside(&call);
        if after_outside.is_none() {
            self.turn.spoke().map_err(ToolError::new)?;
        }
        let mut input: Map<String, Value> = serde_json::from_str(&call.input)
            .map_err(|error| ToolError::new(format!("the input is not a JSON object: {error}")))?;
        input.remove(CHANNEL);
        let named = match input.remove(TOPIC) {
            None | Some(Value::Null) => None,
            Some(Value::String(topic)) if topic.trim().is_empty() => None,
            Some(Value::String(topic)) => Some(topic),
            Some(_) => return Err(ToolError::new(String::from("`topic` must be a string"))),
        };
        let target = match named {
            None => None,
            Some(query) => Some(self.instructed(query).await.map_err(ToolError::new)?),
        };
        if let Some((asking, spoke)) = after_outside {
            let mut shown = Map::new();
            if let Some((id, name)) = target {
                let id = id.unwrap_or_else(|| String::from(DEFAULT_PLACE));
                shown.insert(String::from(CHANNEL), Value::from(name));
                shown.insert(String::from(TOPIC), Value::from(id));
            }
            shown.extend(input);
            let card = ToolCall {
                input: Value::Object(shown).to_string(),
                ..call
            };
            return self.run_after_outside(card, asking, spoke).await;
        }
        let input = Value::Object(input);
        let settings = self.settings.clone();
        let topics = self.topics.clone();
        tokio::task::spawn_blocking(move || match (target, topics) {
            (Some((id, name)), Some(tools)) => {
                let told = instructions::edit_topic_told(
                    &tools.topics,
                    id.as_deref(),
                    &name,
                    &input,
                    now_ms(),
                )?;
                tools.topics.sync_to(&tools.app);
                Ok(told)
            }
            _ => instructions::edit_told(&settings, &input),
        })
        .await
        .map_err(|error| error.to_string())
        .and_then(|done| done)
        .map(ToolOutput::from)
        .map_err(ToolError::new)
    }

    async fn instructed(&self, query: String) -> Result<(Option<String>, String), String> {
        let tools = self
            .topics
            .as_ref()
            .ok_or("channels cannot be reached here")?;
        let private = origin().is_some_and(|asked| asked.audience == Some(Audience::Owner));
        if !private && !self.turn.allowed_already() {
            return Err(String::from(
                "topics are private to the owner, so the instructions of one cannot be changed \
                 from a shared room",
            ));
        }
        let topics = Arc::clone(&tools.topics);
        tokio::task::spawn_blocking(move || topics.target(&query))
            .await
            .map_err(|error| error.to_string())?
    }
}
