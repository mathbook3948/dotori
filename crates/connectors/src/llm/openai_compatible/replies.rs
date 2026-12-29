use dotori_core::llm::Failure;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelTrace;
use dotori_core::llm::Tokens;
use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;

use crate::llm::reply;
use crate::llm::reply::Trace;
use crate::llm::reply::Use;

use super::PROVIDER;

#[derive(Deserialize)]
struct Response {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Box<RawValue>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<Value>,
    refusal: Option<Value>,
    tool_calls: Option<Vec<Call>>,
}

#[derive(Deserialize)]
struct Written {
    content: Option<String>,
    tool_calls: Option<Value>,
}

#[derive(Deserialize)]
struct Call {
    id: String,
    function: Function,
}

#[derive(Deserialize)]
struct Function {
    name: String,
    arguments: Option<Value>,
}

fn unreadable(error: serde_json::Error) -> ModelError {
    ModelError::other(format!("{PROVIDER} reply unreadable: {error}"))
}

#[derive(Deserialize)]
struct Counted {
    usage: Usage,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    prompt_tokens: u64,
    prompt_tokens_details: Option<PromptDetails>,
    #[serde(default)]
    completion_tokens: u64,
}

#[derive(Deserialize)]
struct PromptDetails {
    #[serde(default)]
    cached_tokens: u64,
    #[serde(default)]
    cache_write_tokens: u64,
}

pub(super) fn shows_a_cache(text: &str) -> bool {
    serde_json::from_str::<Counted>(text)
        .ok()
        .and_then(|counted| counted.usage.prompt_tokens_details)
        .is_some_and(|details| details.cached_tokens > 0 || details.cache_write_tokens > 0)
}

pub(super) fn tokens(text: &str) -> Option<Tokens> {
    let usage = serde_json::from_str::<Counted>(text).ok()?.usage;
    let (cache_read, cache_write) = usage.prompt_tokens_details.map_or((0, 0), |details| {
        (details.cached_tokens, details.cache_write_tokens)
    });
    Some(Tokens {
        input: usage
            .prompt_tokens
            .saturating_sub(cache_read)
            .saturating_sub(cache_write),
        cache_read,
        cache_write,
        output: usage.completion_tokens,
    })
}

pub(super) fn cache_line(text: &str) -> Option<String> {
    let tokens = tokens(text)?;
    Some(format!(
        "{PROVIDER} summary read {} of {} input tokens from the cache",
        tokens.cache_read,
        tokens.input + tokens.cache_read + tokens.cache_write
    ))
}

fn choice(text: &str) -> Result<Choice, ModelError> {
    let response: Response = serde_json::from_str(text).map_err(unreadable)?;
    let Some(choice) = response.choices.into_iter().next() else {
        return Err(ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} reply has no choices"),
        });
    };
    match choice.finish_reason.as_deref() {
        Some("length") => {
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} reply was cut off at the token limit"),
            });
        }
        Some("content_filter") => {
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} declined the request"),
            });
        }
        _ => {}
    }
    Ok(choice)
}

pub(super) fn parse_summary(text: &str) -> Result<String, ModelError> {
    let written: Written = serde_json::from_str(choice(text)?.message.get()).map_err(unreadable)?;
    if written
        .tool_calls
        .as_ref()
        .is_some_and(|calls| !calls.as_array().is_some_and(Vec::is_empty))
    {
        return Err(ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} called a tool instead of writing the summary"),
        });
    }
    let summary = written.content.unwrap_or_default();
    let summary = summary.trim();
    if summary.is_empty() {
        return Err(ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} wrote an empty summary"),
        });
    }
    Ok(summary.to_owned())
}

pub(super) fn parse_task(text: &str, tool: &str) -> Result<String, ModelError> {
    let message: Message = serde_json::from_str(choice(text)?.message.get()).map_err(unreadable)?;
    message
        .tool_calls
        .unwrap_or_default()
        .into_iter()
        .find(|call| call.function.name == tool)
        .map(|call| match call.function.arguments {
            Some(Value::String(text)) => text,
            Some(other) => other.to_string(),
            None => String::from("{}"),
        })
        .ok_or_else(|| ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} did not call `{tool}`"),
        })
}

fn wrote(message: &Message) -> Option<String> {
    let mut wrote: Vec<&str> = match &message.content {
        Some(Value::Array(parts)) => parts.iter().filter_map(part_said).collect(),
        content => said(content.as_ref()).into_iter().collect(),
    };
    wrote.extend(said(message.refusal.as_ref()));
    (!wrote.is_empty()).then(|| wrote.join("\n\n"))
}

fn part_said(part: &Value) -> Option<&str> {
    match part.get("type").and_then(Value::as_str) {
        Some("text" | "output_text") => said(part.get("text")),
        Some("refusal") => said(part.get("refusal")),
        _ => None,
    }
}

fn said(text: Option<&Value>) -> Option<&str> {
    text.and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

pub(super) fn parse(text: &str) -> Result<ModelReply, ModelError> {
    let choice = choice(text)?;
    let message: Message = serde_json::from_str(choice.message.get()).map_err(unreadable)?;
    let wrote = wrote(&message);
    let uses: Vec<Use> = message
        .tool_calls
        .unwrap_or_default()
        .into_iter()
        .map(|call| Use {
            id: call.id,
            name: call.function.name,
            input: match call.function.arguments {
                Some(Value::String(text)) if !text.trim().is_empty() => text,
                Some(Value::String(_)) | Some(Value::Null) | None => String::from("{}"),
                Some(other) => other.to_string(),
            },
        })
        .collect();
    let unsent = wrote.filter(|_| uses.is_empty());
    let decided = reply::decide(uses);
    let trace = Trace {
        raw: choice.message,
        ids: decided.ids,
        rejected: decided.rejected,
    };
    let data = serde_json::to_string(&trace).map_err(|error| {
        ModelError::other(format!("{PROVIDER} reply could not be kept: {error}"))
    })?;
    Ok(ModelReply {
        actions: decided.actions,
        more: decided.more,
        trace: Some(ModelTrace {
            provider: String::from(PROVIDER),
            data,
        }),
        unsent,
    })
}
