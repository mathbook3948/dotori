use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::llm::CheckError;
use dotori_core::llm::Failure;
use dotori_core::llm::Meter;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::ModelTrace;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;
use dotori_core::llm::Tokens;
use dotori_core::llm::Work;
use dotori_secret::Secret;
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use serde_json::value::RawValue;

use crate::llm::ConnectorError;
use crate::llm::DEFAULT_SYSTEM;
use crate::llm::SUMMARY_SYSTEM;
use crate::llm::files;
use crate::llm::files::Files;
use crate::llm::files::Picture;
use crate::llm::http;
use crate::llm::http::Retry;
use crate::llm::listing;
use crate::llm::reply;
use crate::llm::reply::Trace;
use crate::llm::reply::Use;
use crate::llm::transcript;
use crate::llm::transcript::Part;
use crate::llm::transcript::Turn;

const PROVIDER: &str = "openai-compatible";
const ASSUMED_MAX_TOKENS: u32 = 16_000;
const PARALLEL: &str = "parallel_tool_calls";
const CACHE_CONTROL: &str = "cache_control";
const CACHE: Duration = Duration::from_secs(5 * 60);

/// Settings for any server that speaks the OpenAI chat completions API.
/// The user always picks the address and the model.
#[derive(Clone, Debug)]
pub struct OpenAiCompatibleConfig {
    /// Up to and including the version path, such as `https://api.openai.com/v1`.
    pub base_url: String,
    pub model: String,
    /// Sent as a bearer token. Local servers often need none.
    pub api_key: Option<Secret<String>>,
    /// `None` leaves the reply length to the server.
    pub max_tokens: Option<u32>,
    /// The model's context window in tokens. `None` carries the default amount of conversation.
    pub context_window: Option<u32>,
    pub system: String,
    /// Where the tokens of each answered call are counted. `None` counts nothing.
    pub meter: Option<Arc<dyn Meter>>,
}

impl OpenAiCompatibleConfig {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            api_key: None,
            max_tokens: None,
            context_window: None,
            system: String::from(DEFAULT_SYSTEM),
            meter: None,
        }
    }
}

impl OpenAiCompatibleConfig {
    fn room(&self) -> Room {
        match self.context_window {
            Some(window) => Room::for_window(window, self.max_tokens.unwrap_or(ASSUMED_MAX_TOKENS)),
            None => Room::DEFAULT,
        }
    }
}

/// The main session's model on an OpenAI-compatible server.
#[derive(Debug)]
pub struct OpenAiCompatible {
    config: OpenAiCompatibleConfig,
    client: Client,
    retry: Retry,
    parallel: AtomicBool,
    cache_control: AtomicBool,
    caches: AtomicBool,
}

#[derive(Clone, Copy)]
struct Extras {
    parallel: bool,
    cache_control: bool,
}

impl Extras {
    fn without_refused(self, error: &ModelError) -> Option<Extras> {
        let refused = |field: &str| error.failure == Failure::Other && error.detail.contains(field);
        let left = Extras {
            parallel: self.parallel && !refused(PARALLEL),
            cache_control: self.cache_control && !refused(CACHE_CONTROL),
        };
        (left.parallel != self.parallel || left.cache_control != self.cache_control).then_some(left)
    }
}

impl OpenAiCompatible {
    pub fn new(config: OpenAiCompatibleConfig) -> Result<Self, ConnectorError> {
        let client = http::client().map_err(|detail| ConnectorError { detail })?;
        Ok(Self {
            config,
            client,
            retry: http::RETRY,
            parallel: AtomicBool::new(true),
            cache_control: AtomicBool::new(true),
            caches: AtomicBool::new(false),
        })
    }

    /// The models the server lists at `/models`, sorted by name.
    pub async fn models(&self) -> Result<Vec<String>, CheckError> {
        let url = format!("{}/models", self.config.base_url.trim_end_matches('/'));
        let request = self.client.get(url);
        let request = match &self.config.api_key {
            Some(key) => request.bearer_auth(key.expose()),
            None => request,
        };
        listing::model_ids(&http::fetch(request).await?).ok_or(CheckError::NoAnswer)
    }

    fn extras(&self) -> Extras {
        Extras {
            parallel: self.parallel.load(Ordering::Relaxed),
            cache_control: self.cache_control.load(Ordering::Relaxed),
        }
    }

    async fn post_with(
        &self,
        work: Work,
        write: impl Fn(Extras) -> Result<String, ModelError>,
    ) -> Result<String, ModelError> {
        let mut extras = self.extras();
        loop {
            let answer = self.post(work, write(extras)?).await;
            if let Ok(text) = &answer
                && shows_a_cache(text)
            {
                self.caches.store(true, Ordering::Relaxed);
            }
            match answer {
                Err(error) => match extras.without_refused(&error) {
                    Some(left) => {
                        self.parallel.store(left.parallel, Ordering::Relaxed);
                        self.cache_control
                            .store(left.cache_control, Ordering::Relaxed);
                        extras = left;
                    }
                    None => return Err(error),
                },
                answer => return answer,
            }
        }
    }

    async fn call(&self, request: ModelRequest) -> Result<ModelReply, ModelError> {
        let files = files::look(&request.conversation).await;
        parse(
            &self
                .post_with(Work::Reply, |extras| {
                    body(&self.config, &request, &files, extras)
                })
                .await?,
        )
    }

    async fn summary(&self, request: SummaryRequest) -> Result<String, ModelError> {
        let files = files::look_branch(&request).await;
        let answer = self
            .post_with(Work::Summary, |extras| {
                summary_body(&self.config, &request, &files, extras)
            })
            .await?;
        if request.branch.is_some()
            && let Some(line) = cache_line(&answer)
        {
            eprintln!("dotori: {line}");
        }
        parse_summary(&answer)
    }

    async fn task_answer(&self, request: TaskRequest) -> Result<String, ModelError> {
        parse_task(
            &self
                .post(Work::Task, task_body(&self.config, &request)?)
                .await?,
            request.tool.name.as_str(),
        )
    }

    async fn post(&self, work: Work, body: String) -> Result<String, ModelError> {
        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        let answer = http::send(PROVIDER, self.retry, || {
            let builder = self
                .client
                .post(&url)
                .header("content-type", "application/json")
                .body(body.clone());
            match &self.config.api_key {
                Some(key) => builder.bearer_auth(key.expose()),
                None => builder,
            }
        })
        .await?;
        if let Some(meter) = &self.config.meter
            && let Some(tokens) = tokens(&answer)
        {
            meter.count(&self.config.model, work, tokens);
        }
        Ok(answer)
    }
}

impl Model for OpenAiCompatible {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(self.call(request))
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(self.summary(request))
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(self.task_answer(request))
    }

    fn room(&self) -> Room {
        self.config.room()
    }

    fn cache(&self) -> Option<Duration> {
        self.caches.load(Ordering::Relaxed).then_some(CACHE)
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        let url = format!("{}/models", self.config.base_url.trim_end_matches('/'));
        let request = self.client.get(url);
        let request = match &self.config.api_key {
            Some(key) => request.bearer_auth(key.expose()),
            None => request,
        };
        Box::pin(http::check(request))
    }
}

fn body(
    config: &OpenAiCompatibleConfig,
    request: &ModelRequest,
    files: &Files,
    extras: Extras,
) -> Result<String, ModelError> {
    let turns = transcript::build(
        &request.conversation,
        &request.attached,
        files,
        PROVIDER,
        &reply::zone(request.time_zone.as_deref()),
        config.room(),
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
    messages.extend(turns.into_iter().flat_map(turn_messages));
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
    Ok(body)
}

fn summary_body(
    config: &OpenAiCompatibleConfig,
    request: &SummaryRequest,
    files: &Files,
    extras: Extras,
) -> Result<String, ModelError> {
    if let Some(branch) = &request.branch
        && let Some(turns) = transcript::branched(
            branch,
            files,
            PROVIDER,
            &reply::zone(branch.request.time_zone.as_deref()),
            config.room(),
        )
    {
        return Ok(body_of(config, &branch.request, turns, extras)?.to_string());
    }
    let input = transcript::summary_input(
        request.previous.as_deref(),
        &request.conversation,
        &reply::zone(request.time_zone.as_deref()),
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

fn task_body(config: &OpenAiCompatibleConfig, request: &TaskRequest) -> Result<String, ModelError> {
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
}

fn turn_messages(turn: Turn) -> Vec<Value> {
    match turn {
        Turn::User(parts) => {
            let mut messages = Vec::new();
            let mut notes = Vec::new();
            for part in parts {
                match part {
                    Part::Result(outcome) => {
                        let content = if outcome.failed {
                            format!("Error: {}", outcome.text)
                        } else {
                            outcome.text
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
                Some(echo) => {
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

fn shows_a_cache(text: &str) -> bool {
    serde_json::from_str::<Counted>(text)
        .ok()
        .and_then(|counted| counted.usage.prompt_tokens_details)
        .is_some_and(|details| details.cached_tokens > 0 || details.cache_write_tokens > 0)
}

fn tokens(text: &str) -> Option<Tokens> {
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

fn cache_line(text: &str) -> Option<String> {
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

fn parse_summary(text: &str) -> Result<String, ModelError> {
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

fn parse_task(text: &str, tool: &str) -> Result<String, ModelError> {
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

fn parse(text: &str) -> Result<ModelReply, ModelError> {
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
        trace: Some(ModelTrace {
            provider: String::from(PROVIDER),
            data,
        }),
        unsent,
    })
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

#[cfg(test)]
#[path = "openai_compatible.test.rs"]
mod tests;
