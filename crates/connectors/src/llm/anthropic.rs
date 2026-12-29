use std::sync::Arc;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::carried::DEFAULT_REPLY_TOKENS;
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
use crate::llm::capacity;
use crate::llm::capacity::Capacity;
use crate::llm::files;
use crate::llm::files::Files;
use crate::llm::http;
use crate::llm::http::Retry;
use crate::llm::reply;
use crate::llm::reply::Trace;
use crate::llm::reply::Use;
use crate::llm::transcript;
use crate::llm::transcript::Part;
use crate::llm::transcript::Turn;

const PROVIDER: &str = "anthropic";
const VERSION: &str = "2026-10-21";
const CACHE: Duration = Duration::from_secs(5 * 60);
const BETAS: &str = "server-side-fallback-2026-07-01,thinking-binding-controls-2026-08-01";
// ast-grep-ignore
// Anthropic's prompt price for Claude Haiku jumps 5x above 100,000 tokens.
const HAIKU_CONTEXT_WINDOW: u32 = 100_000;

/// The model a Claude API key thinks with when the settings name none.
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-6";
/// The model background work, such as summaries, thinks with when the settings name none. It is
/// quick and cheap, and its answers are read by dotori, not by the owner.
pub const DEFAULT_SUMMARY_MODEL: &str = "claude-haiku-5-5";
/// How many tokens a reply may have when the config names none.
pub const DEFAULT_MAX_TOKENS: u32 = DEFAULT_REPLY_TOKENS;

/// Settings for the Claude API. `new` fills in everything but the key.
#[derive(Clone, Debug)]
pub struct AnthropicConfig {
    pub api_key: Secret<String>,
    pub model: String,
    pub base_url: String,
    pub max_tokens: u32,
    /// The model's context window in tokens. `None` carries the default amount of conversation.
    pub context_window: Option<u32>,
    /// How hard the model thinks, such as `low` or `high`. `None` leaves the API default.
    pub effort: Option<String>,
    pub system: String,
    /// Where the tokens of each answered call are counted. `None` counts nothing.
    pub meter: Option<Arc<dyn Meter>>,
}

impl AnthropicConfig {
    pub fn new(api_key: impl Into<Secret<String>>) -> Self {
        Self {
            api_key: api_key.into(),
            model: String::from(DEFAULT_MODEL),
            base_url: String::from("https://api.anthropic.com"),
            max_tokens: DEFAULT_MAX_TOKENS,
            context_window: None,
            effort: None,
            system: String::from(DEFAULT_SYSTEM),
            meter: None,
        }
    }
}

/// The main session's model on the Claude API.
/// A request a model declines is re-run server-side on Anthropic's recommended fallback model,
/// except for a model that has none, such as Claude Haiku.
#[derive(Debug)]
pub struct Anthropic {
    config: AnthropicConfig,
    client: Client,
    retry: Retry,
    capacity: Capacity,
}

impl Anthropic {
    pub fn new(config: AnthropicConfig) -> Result<Self, ConnectorError> {
        let client = http::client().map_err(|detail| ConnectorError { detail })?;
        Ok(Self {
            capacity: Capacity::new(
                config
                    .context_window
                    .or_else(|| default_context_window(&config.model)),
            ),
            config,
            client,
            retry: http::RETRY,
        })
    }

    /// The models this key may use, as their ids and the names Anthropic shows, newest first.
    pub async fn models(&self) -> Result<Vec<(String, String)>, CheckError> {
        let url = format!(
            "{}/v1/models?limit=1000",
            self.config.base_url.trim_end_matches('/')
        );
        let request = self
            .client
            .get(url)
            .header("x-api-key", self.config.api_key.expose())
            .header("anthropic-version", VERSION);
        model_names(&http::fetch(request).await?).ok_or(CheckError::NoAnswer)
    }

    async fn call(&self, request: ModelRequest) -> Result<ModelReply, ModelError> {
        let files = files::look(&request.conversation).await;
        parse(
            &self
                .post_sized(Work::Reply, |room| {
                    body(&self.config, &request, &files, room)
                })
                .await?,
        )
    }

    async fn summary(&self, request: SummaryRequest) -> Result<String, ModelError> {
        let files = files::look_branch(&request).await;
        let answer = self
            .post_sized(Work::Summary, |room| {
                summary_body(&self.config, &request, &files, room)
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

    async fn post_sized(
        &self,
        work: Work,
        write: impl Fn(Room) -> Result<String, ModelError>,
    ) -> Result<String, ModelError> {
        let mut resizing = self.capacity.resizing();
        let mut body = write(self.room())?;
        loop {
            match self.post(work, body.clone()).await {
                Err(error) => match resizing.smaller(&error, &body, || write(self.room())) {
                    Some(smaller) => body = smaller,
                    None => return Err(error),
                },
                answer => return answer,
            }
        }
    }

    fn room(&self) -> Room {
        self.capacity.room(self.config.max_tokens)
    }

    async fn post(&self, work: Work, body: String) -> Result<String, ModelError> {
        let url = format!("{}/v1/messages", self.config.base_url.trim_end_matches('/'));
        let answer = http::send(PROVIDER, self.retry, || {
            self.client
                .post(&url)
                .header("x-api-key", self.config.api_key.expose())
                .header("anthropic-version", VERSION)
                .header("anthropic-beta", BETAS)
                .header("content-type", "application/json")
                .body(body.clone())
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

impl Model for Anthropic {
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
        Anthropic::room(self)
    }

    fn measure(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let url = format!(
                "{}/v1/models/{}",
                self.config.base_url.trim_end_matches('/'),
                self.config.model
            );
            let request = self
                .client
                .get(url)
                .header("x-api-key", self.config.api_key.expose())
                .header("anthropic-version", VERSION);
            if let Some(tokens) = http::fetch(request)
                .await
                .ok()
                .and_then(|body| capacity::described(&body))
            {
                self.capacity.hold(tokens);
            }
        })
    }

    fn cache(&self) -> Option<Duration> {
        Some(CACHE)
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        let url = format!(
            "{}/v1/models?limit=1",
            self.config.base_url.trim_end_matches('/')
        );
        let request = self
            .client
            .get(url)
            .header("x-api-key", self.config.api_key.expose())
            .header("anthropic-version", VERSION);
        Box::pin(http::check(request))
    }
}

fn body(
    config: &AnthropicConfig,
    request: &ModelRequest,
    files: &Files,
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
    Ok(body_of(config, request, turns)?.to_string())
}

fn body_of(
    config: &AnthropicConfig,
    request: &ModelRequest,
    turns: Vec<Turn>,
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
            "name": spec.name.as_str(),
            "description": spec.description,
            "input_schema": schema,
        }));
    }
    let mut messages: Vec<Value> = turns.into_iter().map(message).collect();
    mark_for_cache(&mut messages);
    let body = json!({
        "model": config.model,
        "max_tokens": config.max_tokens,
        "system": system_blocks(&config.system, request.context.as_deref()),
        "messages": messages,
        "tools": tools,
        "tool_choice": { "type": "auto" },
        "thinking": {
            "type": "adaptive",
            "block_binding": { "prefix_mismatch_behavior": "drop_block" },
        },
    });
    let mut body = with_fallbacks(body, &config.model);
    if let Some(effort) = config
        .effort
        .as_deref()
        .map(str::trim)
        .filter(|effort| !effort.is_empty())
    {
        body["output_config"] = json!({ "effort": effort });
    }
    Ok(body)
}

fn summary_body(
    config: &AnthropicConfig,
    request: &SummaryRequest,
    files: &Files,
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
        return Ok(body_of(config, &branch.request, turns)?.to_string());
    }
    let input = transcript::summary_input(
        request.previous.as_deref(),
        &request.conversation,
        &reply::zone(request.time_zone.as_deref()),
        room,
    );
    let body = json!({
        "model": config.model,
        "max_tokens": config.max_tokens,
        "system": [{ "type": "text", "text": SUMMARY_SYSTEM }],
        "messages": [{ "role": "user", "content": input }],
    });
    Ok(with_fallbacks(body, &config.model).to_string())
}

fn task_body(config: &AnthropicConfig, request: &TaskRequest) -> Result<String, ModelError> {
    let tool = &request.tool;
    let schema = RawValue::from_string(tool.input_schema.clone()).map_err(|error| {
        ModelError::other(format!(
            "tool `{}` has an invalid input schema: {error}",
            tool.name
        ))
    })?;
    let body = json!({
        "model": config.model,
        "max_tokens": config.max_tokens,
        "system": [{ "type": "text", "text": request.instructions }],
        "messages": [{ "role": "user", "content": request.input }],
        "tools": [{
            "name": tool.name.as_str(),
            "description": tool.description,
            "input_schema": schema,
        }],
        "tool_choice": { "type": "auto" },
    });
    Ok(with_fallbacks(body, &config.model).to_string())
}

fn is_haiku(model: &str) -> bool {
    model.starts_with("claude-haiku-")
}

/// The context window `model` defaults to when none is configured, if it differs from the general
/// default.
pub fn default_context_window(model: &str) -> Option<u32> {
    is_haiku(model).then_some(HAIKU_CONTEXT_WINDOW)
}

// ast-grep-ignore
// Claude Haiku has no server-side fallback, and Anthropic asks that its requests leave the field out.
fn with_fallbacks(mut body: Value, model: &str) -> Value {
    if !is_haiku(model) {
        body["fallbacks"] = json!("default");
    }
    body
}

fn cached_text(text: &str) -> Value {
    json!({
        "type": "text",
        "text": text,
        "cache_control": { "type": "ephemeral" },
    })
}

fn system_blocks(base: &str, context: Option<&str>) -> Vec<Value> {
    let mut blocks = vec![cached_text(base)];
    if let Some(context) = context.filter(|context| !context.trim().is_empty()) {
        blocks.push(cached_text(context));
    }
    blocks
}

fn mark_for_cache(messages: &mut [Value]) {
    for message in messages
        .iter_mut()
        .rev()
        .filter(|message| message["role"] == "user")
        .take(2)
    {
        if let Some(last) = message["content"]
            .as_array_mut()
            .and_then(|content| content.last_mut())
        {
            last["cache_control"] = json!({ "type": "ephemeral" });
        }
    }
}

fn message(turn: Turn) -> Value {
    match turn {
        Turn::User(parts) => {
            let content: Vec<Value> = parts
                .into_iter()
                .map(|part| match part {
                    Part::Result(outcome) => json!({
                        "type": "tool_result",
                        "tool_use_id": id_claude_accepts(&outcome.id),
                        "content": outcome.shown(),
                        "is_error": outcome.failed,
                    }),
                    Part::Note(text) => json!({ "type": "text", "text": text }),
                    Part::Image(picture) => json!({
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": picture.media_type,
                            "data": picture.data,
                        },
                    }),
                })
                .collect();
            json!({ "role": "user", "content": content })
        }
        Turn::Assistant(said) => match said.raw {
            Some(raw) => json!({ "role": "assistant", "content": raw }),
            None => {
                let content: Vec<Value> = said.calls.into_iter().map(tool_use).collect();
                json!({ "role": "assistant", "content": content })
            }
        },
    }
}

fn tool_use(call: Use) -> Value {
    let input = serde_json::from_str::<Value>(&call.input)
        .ok()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    json!({
        "type": "tool_use",
        "id": id_claude_accepts(&call.id),
        "name": call.name,
        "input": input,
    })
}

fn id_claude_accepts(id: &str) -> String {
    id.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[derive(Deserialize)]
struct Response<'a> {
    #[serde(borrow)]
    content: &'a RawValue,
    stop_reason: Option<String>,
    stop_details: Option<StopDetails>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
}

#[derive(Deserialize)]
struct Counted {
    usage: Usage,
}

fn tokens(text: &str) -> Option<Tokens> {
    let usage = serde_json::from_str::<Counted>(text).ok()?.usage;
    Some(Tokens {
        input: usage.input_tokens,
        cache_read: usage.cache_read_input_tokens,
        cache_write: usage.cache_creation_input_tokens,
        output: usage.output_tokens,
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

#[derive(Deserialize)]
struct StopDetails {
    category: Option<String>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    id: Option<String>,
    name: Option<String>,
    input: Option<Box<RawValue>>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct Listed {
    data: Vec<ListedModel>,
}

#[derive(Deserialize)]
struct ListedModel {
    id: String,
    #[serde(default)]
    display_name: Option<String>,
}

fn model_names(text: &str) -> Option<Vec<(String, String)>> {
    let listed: Listed = serde_json::from_str(text).ok()?;
    Some(
        listed
            .data
            .into_iter()
            .filter(|model| !model.id.trim().is_empty())
            .map(|model| {
                let name = model
                    .display_name
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| model.id.clone());
                (model.id, name)
            })
            .collect(),
    )
}

fn read(text: &str) -> Result<Response<'_>, ModelError> {
    let response: Response = serde_json::from_str(text)
        .map_err(|error| ModelError::other(format!("{PROVIDER} reply unreadable: {error}")))?;
    match response.stop_reason.as_deref() {
        Some("refusal") => {
            let category = response
                .stop_details
                .and_then(|details| details.category)
                .unwrap_or_else(|| String::from("unspecified"));
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} declined the request ({category})"),
            });
        }
        Some("max_tokens") => {
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} reply was cut off at the token limit"),
            });
        }
        Some("model_context_window_exceeded") => {
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} conversation no longer fits the context window"),
            });
        }
        _ => {}
    }
    Ok(response)
}

fn parse_summary(text: &str) -> Result<String, ModelError> {
    let blocks = blocks(&read(text)?)?;
    if blocks.iter().any(|block| block.kind == "tool_use") {
        return Err(ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} called a tool instead of writing the summary"),
        });
    }
    let summary: String = blocks
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.text.as_deref())
        .collect();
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
    blocks(&read(text)?)?
        .into_iter()
        .find(|block| block.kind == "tool_use" && block.name.as_deref() == Some(tool))
        .and_then(|block| block.input)
        .map(|input| input.get().to_owned())
        .ok_or_else(|| ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} did not call `{tool}`"),
        })
}

fn blocks(response: &Response) -> Result<Vec<Block>, ModelError> {
    serde_json::from_str(response.content.get())
        .map_err(|error| ModelError::other(format!("{PROVIDER} reply content unreadable: {error}")))
}

fn parse(text: &str) -> Result<ModelReply, ModelError> {
    let response = read(text)?;
    let blocks = blocks(&response)?;
    let blocks_empty = blocks.is_empty();
    let wrote: Vec<&str> = blocks
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.text.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .collect();
    let wrote = (!wrote.is_empty()).then(|| wrote.join("\n\n"));
    let blank_text = blocks.iter().any(|block| {
        block.kind == "text"
            && block
                .text
                .as_deref()
                .is_some_and(|text| text.trim().is_empty())
    });
    let mut uses = Vec::new();
    for block in blocks {
        if block.kind != "tool_use" {
            continue;
        }
        let (Some(id), Some(name)) = (block.id, block.name) else {
            return Err(ModelError::other(format!(
                "{PROVIDER} tool use without an id or name"
            )));
        };
        let input = block
            .input
            .map(|input| input.get().to_owned())
            .unwrap_or_else(|| String::from("{}"));
        uses.push(Use { id, name, input });
    }
    let unsent = wrote.filter(|_| uses.is_empty());
    let decided = reply::decide(uses);
    if blocks_empty || blank_text {
        return Ok(ModelReply {
            actions: decided.actions,
            more: decided.more,
            trace: None,
            unsent: None,
        });
    }
    let trace = Trace {
        raw: response.content.to_owned(),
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

#[cfg(test)]
#[path = "anthropic.test.rs"]
mod tests;
