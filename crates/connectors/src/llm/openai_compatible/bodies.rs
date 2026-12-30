use std::sync::Arc;

use dotori_core::carried::Room;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use serde_json::value::RawValue;

use crate::llm::SUMMARY_SYSTEM;
use crate::llm::files::Files;
use crate::llm::files::Picture;
use crate::llm::reply;
use crate::llm::transcript;
use crate::llm::transcript::Part;
use crate::llm::transcript::Turn;

use super::CACHE_CONTROL;
use super::EFFORT;
use super::Extras;
use super::OpenAiCompatibleConfig;
use super::PARALLEL;
use super::PROVIDER;
use super::REASONING;
use super::REASONING_CONTENT;
use super::REASONING_DETAILS;

pub(super) fn body(
    config: &OpenAiCompatibleConfig,
    request: &ModelRequest,
    files: &Files,
    extras: Extras,
    room: Room,
) -> Result<String, ModelError> {
    let turns = transcript::build(
        &request.conversation,
        &request.attached,
        files,
        PROVIDER,
        &reply::zone(request.time_zone.as_deref()),
        room,
    );
    Ok(body_of(config, request, turns, extras)?.to_string())
}

fn body_of(
    config: &OpenAiCompatibleConfig,
    request: &ModelRequest,
    turns: Vec<Turn>,
    extras: Extras,
) -> Result<Value, ModelError> {
    let mut tools = Vec::new();
    for spec in reply::tools(&request.tools) {
        let schema = RawValue::from_string(spec.input_schema).map_err(|error| {
            ModelError::other(format!(
                "tool `{}` has an invalid input schema: {error}",
                spec.name
            ))
        })?;
        tools.push(json!({
            "type": "function",
            "function": {
                "name": spec.name.as_str(),
                "description": spec.description,
                "parameters": schema,
            },
        }));
    }
    let mut messages = vec![
        json!({ "role": "system", "content": reply::system(&config.system, request.context.as_deref()) }),
    ];
    messages.extend(
        turns
            .into_iter()
            .flat_map(|turn| turn_messages(turn, extras.reasoning)),
    );
    let mut body = json!({
        "model": config.model,
        "messages": messages,
        "tools": tools,
    });
    if extras.parallel {
        body[PARALLEL] = json!(true);
    }
    if extras.cache_control {
        body[CACHE_CONTROL] = json!({ "type": "ephemeral" });
    }
    if let Some(max_tokens) = config.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if let Some(effort) = config
        .effort
        .as_deref()
        .map(str::trim)
        .filter(|effort| !effort.is_empty())
    {
        body[EFFORT] = json!(effort);
    }
    Ok(body)
}

pub(super) fn summary_body(
    config: &OpenAiCompatibleConfig,
    request: &SummaryRequest,
    files: &Files,
    extras: Extras,
    room: Room,
) -> Result<String, ModelError> {
    if let Some(branch) = &request.branch
        && let Some(turns) = transcript::branched(
            branch,
            files,
            PROVIDER,
            &reply::zone(branch.request.time_zone.as_deref()),
            room,
        )
    {
        return Ok(body_of(config, &branch.request, turns, extras)?.to_string());
    }
    let input = transcript::summary_input(
        request.previous.as_deref(),
        &request.conversation,
        &reply::zone(request.time_zone.as_deref()),
        room,
    );
    let mut body = json!({
        "model": config.model,
        "messages": [
            { "role": "system", "content": SUMMARY_SYSTEM },
            { "role": "user", "content": input },
        ],
    });
    if let Some(max_tokens) = config.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    Ok(body.to_string())
}

pub(super) fn task_body(
    config: &OpenAiCompatibleConfig,
    request: &TaskRequest,
) -> Result<String, ModelError> {
    let tool = &request.tool;
    let schema = RawValue::from_string(tool.input_schema.clone()).map_err(|error| {
        ModelError::other(format!(
            "tool `{}` has an invalid input schema: {error}",
            tool.name
        ))
    })?;
    let mut body = json!({
        "model": config.model,
        "messages": [
            { "role": "system", "content": request.instructions },
            { "role": "user", "content": request.input },
        ],
        "tools": [{
            "type": "function",
            "function": {
                "name": tool.name.as_str(),
                "description": tool.description,
                "parameters": schema,
            },
        }],
        "tool_choice": { "type": "function", "function": { "name": tool.name.as_str() } },
    });
    if let Some(max_tokens) = config.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    Ok(body.to_string())
}

#[derive(Deserialize)]
struct Echo {
    content: Option<Value>,
    refusal: Option<Value>,
    tool_calls: Option<Value>,
    reasoning_details: Option<Value>,
    reasoning_content: Option<Value>,
    reasoning: Option<Value>,
}

impl Echo {
    fn take_reasoning(&mut self) -> Option<(&'static str, Value)> {
        [
            (REASONING_DETAILS, self.reasoning_details.take()),
            (REASONING_CONTENT, self.reasoning_content.take()),
            (REASONING, self.reasoning.take()),
        ]
        .into_iter()
        .find_map(|(name, value)| Some((name, value.filter(|value| !is_empty(value))?)))
    }
}

fn is_empty(value: &Value) -> bool {
    value.as_str().is_some_and(str::is_empty) || value.as_array().is_some_and(Vec::is_empty)
}

fn turn_messages(turn: Turn, reasoning: bool) -> Vec<Value> {
    match turn {
        Turn::User(parts) => {
            let mut messages = Vec::new();
            let mut notes = Vec::new();
            for part in parts {
                match part {
                    Part::Result(outcome) => {
                        let content = if outcome.failed {
                            format!("Error: {}", outcome.shown())
                        } else {
                            outcome.shown().into_owned()
                        };
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": outcome.id,
                            "content": content,
                        }));
                    }
                    Part::Note(text) => notes.push(Piece::Text(text)),
                    Part::Image(picture) => notes.push(Piece::Image(picture)),
                }
            }
            if let Some(content) = content(notes) {
                messages.push(json!({ "role": "user", "content": content }));
            }
            messages
        }
        Turn::Assistant(said) => {
            let echo = said
                .raw
                .and_then(|raw| serde_json::from_str::<Echo>(raw.get()).ok());
            let mut message = json!({ "role": "assistant", "content": Value::Null });
            match echo {
                Some(mut echo) => {
                    if reasoning && let Some((name, thought)) = echo.take_reasoning() {
                        message[name] = thought;
                    }
                    let tool_calls = echo
                        .tool_calls
                        .filter(|calls| !calls.as_array().is_some_and(Vec::is_empty));
                    let content = echo
                        .content
                        .or_else(|| echo.refusal.filter(Value::is_string));
                    match (content, tool_calls) {
                        (Some(content), Some(tool_calls)) => {
                            message["content"] = content;
                            message["tool_calls"] = tool_calls;
                        }
                        (Some(content), None) => message["content"] = content,
                        (None, Some(tool_calls)) => message["tool_calls"] = tool_calls,
                        (None, None) => message["content"] = json!(""),
                    }
                }
                None if !said.calls.is_empty() => {
                    let calls: Vec<Value> = said
                        .calls
                        .into_iter()
                        .map(|call| {
                            json!({
                                "id": call.id,
                                "type": "function",
                                "function": { "name": call.name, "arguments": call.input },
                            })
                        })
                        .collect();
                    message["tool_calls"] = json!(calls);
                }
                None => {}
            }
            vec![message]
        }
    }
}

enum Piece {
    Text(String),
    Image(Arc<Picture>),
}

fn content(pieces: Vec<Piece>) -> Option<Value> {
    if pieces.is_empty() {
        return None;
    }
    if pieces.iter().all(|piece| matches!(piece, Piece::Text(_))) {
        let texts: Vec<String> = pieces
            .into_iter()
            .filter_map(|piece| match piece {
                Piece::Text(text) => Some(text),
                Piece::Image(_) => None,
            })
            .collect();
        return Some(Value::String(texts.join("\n\n")));
    }
    let mut parts: Vec<Value> = Vec::new();
    let mut text: Option<String> = None;
    for piece in pieces {
        match piece {
            Piece::Text(more) => match &mut text {
                Some(text) => {
                    text.push_str("\n\n");
                    text.push_str(&more);
                }
                None => text = Some(more),
            },
            Piece::Image(picture) => {
                if let Some(text) = text.take() {
                    parts.push(json!({ "type": "text", "text": text }));
                }
                parts.push(
                    json!({ "type": "image_url", "image_url": { "url": picture.data_url() } }),
                );
            }
        }
    }
    if let Some(text) = text {
        parts.push(json!({ "type": "text", "text": text }));
    }
    Some(Value::Array(parts))
}
