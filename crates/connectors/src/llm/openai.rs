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
use crate::llm::capacity::Capacity;
use crate::llm::files;
use crate::llm::files::Files;
use crate::llm::files::Picture;
use crate::llm::http;
use crate::llm::http::Retry;
use crate::llm::listing;
use crate::llm::reply;
use crate::llm::reply::Trace;
use crate::llm::reply::Use;
use crate::llm::reply::cache_line;
use crate::llm::sight::Sight;
use crate::llm::transcript;
use crate::llm::transcript::Part;
use crate::llm::transcript::Turn;

const PROVIDER: &str = "openai";

const CACHE_KEY: &str = "dotori";
const TASK_CACHE_KEY: &str = "dotori:task";

const CACHE: Duration = Duration::from_secs(30 * 60);
pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

/// Settings for the OpenAI API, which dotori speaks through its Responses API.
#[derive(Clone, Debug)]
pub struct OpenAiConfig {
    pub api_key: Secret<String>,
    pub model: String,
    /// Up to and including the version path, such as [`DEFAULT_BASE_URL`].
    pub base_url: String,
    /// `None` leaves the reply length to OpenAI.
    pub max_tokens: Option<u32>,
    /// The model's context window in tokens. `None` carries the default amount of conversation.
    pub context_window: Option<u32>,
    /// How hard the model thinks, such as `none`, `low`, or `high`. `None` leaves the API default.
    pub effort: Option<String>,
    pub system: String,
    /// Where the tokens of each answered call are counted. `None` counts nothing.
    pub meter: Option<Arc<dyn Meter>>,
}

impl OpenAiConfig {
    pub fn new(api_key: impl Into<Secret<String>>, model: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            base_url: String::from(DEFAULT_BASE_URL),
            max_tokens: None,
            context_window: None,
            effort: None,
            system: String::from(DEFAULT_SYSTEM),
            meter: None,
        }
    }
}

/// The main session's model on the OpenAI API. Nothing is stored at OpenAI: each request
/// carries the conversation, with the model's encrypted reasoning sent back as it came.
#[derive(Debug)]
pub struct OpenAi {
    config: OpenAiConfig,
    client: Client,
    retry: Retry,
    capacity: Capacity,
    sight: Sight,
}

impl OpenAi {
    pub fn new(config: OpenAiConfig) -> Result<Self, ConnectorError> {
        let client = http::client().map_err(|detail| ConnectorError { detail })?;
        Ok(Self {
            capacity: Capacity::new(config.context_window),
            sight: Sight::of(&config.model),
            config,
            client,
            retry: http::RETRY,
        })
    }

    /// The models this key may use, sorted by name.
    pub async fn models(&self) -> Result<Vec<String>, CheckError> {
        let ids =
            listing::model_ids(&http::fetch(self.listing()).await?).ok_or(CheckError::NoAnswer)?;
        Ok(ids
            .into_iter()
            .filter(|id| listing::writes_text(id))
            .collect())
    }

    fn listing(&self) -> reqwest::RequestBuilder {
        let url = format!("{}/models", self.config.base_url.trim_end_matches('/'));
        self.client
            .get(url)
            .bearer_auth(self.config.api_key.expose())
    }

    async fn call(&self, request: ModelRequest) -> Result<ModelReply, ModelError> {
        let files = files::look(&request, self.room()).await;
        let mut showing = self.sight.showing(&files);
        let answer = loop {
            let answer = self
                .post_sized(Work::Reply, |room| {
                    body(&self.config, &request, &showing.files, room)
                })
                .await;
            if !showing.again(&answer) {
                break answer?;
            }
        };
        parse(&answer)
    }

    async fn summary(&self, request: SummaryRequest) -> Result<String, ModelError> {
        let files = files::look_branch(&request, self.room()).await;
        let mut showing = self.sight.showing(&files);
        let answer = loop {
            let answer = self
                .post_sized(Work::Summary, |room| {
                    summary_body(&self.config, &request, &showing.files, room)
                })
                .await;
            if !showing.again(&answer) {
                break answer?;
            }
        };
        if request.branch.is_some()
            && let Some(tokens) = tokens(&answer)
        {
            eprintln!("dotori: {}", cache_line(PROVIDER, &tokens));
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
        self.capacity
            .post_sized(self.reply_tokens(), write, |body| self.post(work, body))
            .await
    }

    fn reply_tokens(&self) -> u32 {
        self.config.max_tokens.unwrap_or(DEFAULT_REPLY_TOKENS)
    }

    async fn post(&self, work: Work, body: String) -> Result<String, ModelError> {
        let url = format!("{}/responses", self.config.base_url.trim_end_matches('/'));
        let answer = http::send(PROVIDER, self.retry, || {
            self.client
                .post(&url)
                .bearer_auth(self.config.api_key.expose())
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

impl Model for OpenAi {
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
        self.capacity.room(self.reply_tokens())
    }

    fn cache(&self) -> Option<Duration> {
        Some(CACHE)
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        Box::pin(http::check(self.listing()))
    }
}

fn function(name: &str, description: &str, schema: &str) -> Result<Value, ModelError> {
    let schema = RawValue::from_string(schema.to_owned()).map_err(|error| {
        ModelError::other(format!(
            "tool `{name}` has an invalid input schema: {error}"
        ))
    })?;
    Ok(json!({
        "type": "function",
        "name": name,
        "description": description,
        "parameters": schema,
    }))
}

fn cache_key(topic: Option<&str>) -> String {
    match topic {
        Some(topic) => format!("{CACHE_KEY}:{topic}"),
        None => CACHE_KEY.to_owned(),
    }
}

fn shared(
    config: &OpenAiConfig,
    cache_key: &str,
    instructions: &str,
    mut input: Vec<Value>,
) -> Value {
    input.insert(0, json!({ "role": "developer", "content": instructions }));
    let mut body = json!({
        "model": config.model,
        "input": input,
        "prompt_cache_key": cache_key,
        "store": false,
    });
    if let Some(max_tokens) = config.max_tokens {
        body["max_output_tokens"] = json!(max_tokens);
    }
    body
}

fn body(
    config: &OpenAiConfig,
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
    config: &OpenAiConfig,
    request: &ModelRequest,
    turns: Vec<Turn>,
) -> Result<Value, ModelError> {
    let tools = reply::tools(&request.tools)
        .into_iter()
        .map(|spec| function(spec.name.as_str(), &spec.description, &spec.input_schema))
        .collect::<Result<Vec<_>, _>>()?;
    let input: Vec<Value> = turns.into_iter().flat_map(turn_items).collect();
    let mut body = shared(
        config,
        &cache_key(request.topic.as_deref()),
        &reply::system(&config.system, request.context.as_deref()),
        input,
    );
    body["tools"] = json!(tools);
    body["parallel_tool_calls"] = json!(true);
    body["include"] = json!(["reasoning.encrypted_content"]);
    if let Some(effort) = config
        .effort
        .as_deref()
        .map(str::trim)
        .filter(|effort| !effort.is_empty())
    {
        body["reasoning"] = json!({ "effort": effort });
    }
    Ok(body)
}

fn summary_body(
    config: &OpenAiConfig,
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
    Ok(shared(
        config,
        TASK_CACHE_KEY,
        SUMMARY_SYSTEM,
        vec![json!({ "role": "user", "content": input })],
    )
    .to_string())
}

fn task_body(config: &OpenAiConfig, request: &TaskRequest) -> Result<String, ModelError> {
    let tool = &request.tool;
    let mut body = shared(
        config,
        TASK_CACHE_KEY,
        &request.instructions,
        vec![json!({ "role": "user", "content": request.input })],
    );
    body["tools"] = json!([function(
        tool.name.as_str(),
        &tool.description,
        &tool.input_schema
    )?]);
    body["tool_choice"] = json!({ "type": "function", "name": tool.name.as_str() });
    Ok(body.to_string())
}

fn turn_items(turn: Turn) -> Vec<Value> {
    match turn {
        Turn::User(parts) => {
            let mut items = Vec::new();
            let mut notes = Vec::new();
            for part in parts {
                match part {
                    Part::Result(outcome) => {
                        let output = if outcome.failed {
                            format!("Error: {}", outcome.shown())
                        } else {
                            outcome.shown().into_owned()
                        };
                        items.push(json!({
                            "type": "function_call_output",
                            "call_id": outcome.id,
                            "output": output,
                        }));
                    }
                    Part::Note(text) => notes.push(Piece::Text(text)),
                    Part::Image(picture) => notes.push(Piece::Image(picture)),
                }
            }
            if let Some(content) = content(notes) {
                items.push(json!({ "role": "user", "content": content }));
            }
            items
        }
        Turn::Assistant(said) => match said
            .raw
            .and_then(|raw| serde_json::from_str::<Vec<Value>>(raw.get()).ok())
        {
            Some(output) => output,
            None => said
                .calls
                .into_iter()
                .map(|call| {
                    json!({
                        "type": "function_call",
                        "call_id": call.id,
                        "name": call.name,
                        "arguments": call.input,
                    })
                })
                .collect(),
        },
    }
}

#[derive(Deserialize)]
struct Response<'a> {
    status: Option<String>,
    incomplete_details: Option<Incomplete>,
    #[serde(borrow)]
    output: &'a RawValue,
}

#[derive(Deserialize)]
struct Incomplete {
    reason: Option<String>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: String,
    call_id: Option<String>,
    name: Option<String>,
    arguments: Option<String>,
    #[serde(default)]
    content: Vec<Content>,
}

#[derive(Deserialize)]
struct Content {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
    refusal: Option<String>,
}

impl Content {
    fn said(&self) -> Option<&str> {
        match self.kind.as_str() {
            "output_text" => self.text.as_deref(),
            "refusal" => self.refusal.as_deref(),
            _ => None,
        }
        .map(str::trim)
        .filter(|text| !text.is_empty())
    }
}

#[derive(Deserialize)]
struct Counted {
    usage: Usage,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    input_tokens_details: Option<InputDetails>,
    #[serde(default)]
    output_tokens: u64,
}

#[derive(Deserialize)]
struct InputDetails {
    #[serde(default)]
    cached_tokens: u64,
    #[serde(default)]
    cache_write_tokens: u64,
}

fn tokens(text: &str) -> Option<Tokens> {
    let usage = serde_json::from_str::<Counted>(text).ok()?.usage;
    let (read, written) = usage.input_tokens_details.map_or((0, 0), |details| {
        (details.cached_tokens, details.cache_write_tokens)
    });
    Some(Tokens {
        input: usage
            .input_tokens
            .saturating_sub(read.saturating_add(written)),
        cache_read: read,
        cache_write: written,
        output: usage.output_tokens,
    })
}

fn unreadable(error: serde_json::Error) -> ModelError {
    ModelError::other(format!("{PROVIDER} reply unreadable: {error}"))
}

fn read(text: &str) -> Result<(Response<'_>, Vec<Item>), ModelError> {
    let response: Response = serde_json::from_str(text).map_err(unreadable)?;
    match (
        response.status.as_deref(),
        response
            .incomplete_details
            .as_ref()
            .and_then(|details| details.reason.as_deref()),
    ) {
        (Some("incomplete"), Some("content_filter")) => {
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} declined the request"),
            });
        }
        (Some("incomplete"), _) => {
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} reply was cut off at the token limit"),
            });
        }
        (Some("failed"), _) => {
            return Err(ModelError {
                failure: Failure::Unfinished,
                detail: format!("{PROVIDER} could not finish the reply"),
            });
        }
        _ => {}
    }
    let items = serde_json::from_str(response.output.get()).map_err(unreadable)?;
    Ok((response, items))
}

fn wrote(items: &[Item]) -> Option<String> {
    let wrote: Vec<&str> = items
        .iter()
        .filter(|item| item.kind == "message")
        .flat_map(|item| item.content.iter().filter_map(Content::said))
        .collect();
    (!wrote.is_empty()).then(|| wrote.join("\n\n"))
}

fn parse_summary(text: &str) -> Result<String, ModelError> {
    let (_, items) = read(text)?;
    if items.iter().any(|item| item.kind == "function_call") {
        return Err(ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} called a tool instead of writing the summary"),
        });
    }
    wrote(&items).ok_or_else(|| ModelError {
        failure: Failure::Unfinished,
        detail: format!("{PROVIDER} wrote an empty summary"),
    })
}

fn parse_task(text: &str, tool: &str) -> Result<String, ModelError> {
    let (_, items) = read(text)?;
    items
        .into_iter()
        .find(|item| item.kind == "function_call" && item.name.as_deref() == Some(tool))
        .map(|item| item.arguments.unwrap_or_else(|| String::from("{}")))
        .ok_or_else(|| ModelError {
            failure: Failure::Unfinished,
            detail: format!("{PROVIDER} did not call `{tool}`"),
        })
}

fn parse(text: &str) -> Result<ModelReply, ModelError> {
    let (response, items) = read(text)?;
    let wrote = wrote(&items);
    let mut uses = Vec::new();
    for item in items {
        if item.kind != "function_call" {
            continue;
        }
        let (Some(id), Some(name)) = (item.call_id, item.name) else {
            return Err(ModelError::other(format!(
                "{PROVIDER} function call without an id or name"
            )));
        };
        let input = item
            .arguments
            .filter(|arguments| !arguments.trim().is_empty())
            .unwrap_or_else(|| String::from("{}"));
        uses.push(Use { id, name, input });
    }
    let unsent = wrote.filter(|_| uses.is_empty());
    let decided = reply::decide(uses);
    let trace = Trace {
        raw: response.output.to_owned(),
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
                    parts.push(json!({ "type": "input_text", "text": text }));
                }
                parts.push(json!({ "type": "input_image", "image_url": picture.data_url() }));
            }
        }
    }
    if let Some(text) = text {
        parts.push(json!({ "type": "input_text", "text": text }));
    }
    Some(Value::Array(parts))
}

#[cfg(test)]
#[path = "openai.test.rs"]
mod tests;
