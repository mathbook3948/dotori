use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::llm::CheckError;
use dotori_core::llm::Failure;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::ModelTrace;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;
use dotori_secret::Secret;
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use serde_json::value::RawValue;

use crate::llm::ConnectorError;
use crate::llm::DEFAULT_SYSTEM;
use crate::llm::SUMMARY_SYSTEM;
use crate::llm::http;
use crate::llm::http::Retry;
use crate::llm::reply;
use crate::llm::reply::Trace;
use crate::llm::reply::Use;
use crate::llm::transcript;
use crate::llm::transcript::Part;
use crate::llm::transcript::Turn;

const PROVIDER: &str = "openai";
const ASSUMED_MAX_TOKENS: u32 = 16_000;

/// The address of the OpenAI API, up to and including the version path.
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
    pub system: String,
}

impl OpenAiConfig {
    pub fn new(api_key: impl Into<Secret<String>>, model: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            base_url: String::from(DEFAULT_BASE_URL),
            max_tokens: None,
            context_window: None,
            system: String::from(DEFAULT_SYSTEM),
        }
    }

    fn room(&self) -> Room {
        match self.context_window {
            Some(window) => Room::for_window(window, self.max_tokens.unwrap_or(ASSUMED_MAX_TOKENS)),
            None => Room::DEFAULT,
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
}

impl OpenAi {
    pub fn new(config: OpenAiConfig) -> Result<Self, ConnectorError> {
        let client = http::client().map_err(|detail| ConnectorError { detail })?;
        Ok(Self {
            config,
            client,
            retry: http::RETRY,
        })
    }

    /// The models this key may use, sorted by name.
    pub async fn models(&self) -> Result<Vec<String>, CheckError> {
        model_names(&http::fetch(self.listing()).await?).ok_or(CheckError::NoAnswer)
    }

    fn listing(&self) -> reqwest::RequestBuilder {
        let url = format!("{}/models", self.config.base_url.trim_end_matches('/'));
        self.client
            .get(url)
            .bearer_auth(self.config.api_key.expose())
    }

    async fn call(&self, request: ModelRequest) -> Result<ModelReply, ModelError> {
        parse(&self.post(body(&self.config, &request)?).await?)
    }

    async fn summary(&self, request: SummaryRequest) -> Result<String, ModelError> {
        parse_summary(&self.post(summary_body(&self.config, &request)).await?)
    }

    async fn task_answer(&self, request: TaskRequest) -> Result<String, ModelError> {
        parse_task(
            &self.post(task_body(&self.config, &request)?).await?,
            &request.tool.name,
        )
    }

    async fn post(&self, body: String) -> Result<String, ModelError> {
        let url = format!("{}/responses", self.config.base_url.trim_end_matches('/'));
        http::send(PROVIDER, self.retry, || {
            self.client
                .post(&url)
                .bearer_auth(self.config.api_key.expose())
                .header("content-type", "application/json")
                .body(body.clone())
        })
        .await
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
        self.config.room()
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

fn shared(config: &OpenAiConfig, instructions: &str, input: Vec<Value>) -> Value {
    let mut body = json!({
        "model": config.model,
        "instructions": instructions,
        "input": input,
        "store": false,
    });
    if let Some(max_tokens) = config.max_tokens {
        body["max_output_tokens"] = json!(max_tokens);
    }
    body
}

fn body(config: &OpenAiConfig, request: &ModelRequest) -> Result<String, ModelError> {
    let tools = reply::tools(&request.tools)
        .into_iter()
        .map(|spec| function(&spec.name, &spec.description, &spec.input_schema))
        .collect::<Result<Vec<_>, _>>()?;
    let mut input = Vec::new();
    for turn in transcript::build(
        &request.conversation,
        &request.attached,
        PROVIDER,
        &reply::zone(request.time_zone.as_deref()),
        config.room(),
    ) {
        input.extend(turn_items(turn));
    }
    let mut body = shared(
        config,
        &reply::system(&config.system, request.context.as_deref()),
        input,
    );
    body["tools"] = json!(tools);
    body["parallel_tool_calls"] = json!(true);
    body["include"] = json!(["reasoning.encrypted_content"]);
    Ok(body.to_string())
}

fn summary_body(config: &OpenAiConfig, request: &SummaryRequest) -> String {
    let input = transcript::summary_input(
        request.previous.as_deref(),
        &request.conversation,
        &reply::zone(request.time_zone.as_deref()),
    );
    shared(
        config,
        SUMMARY_SYSTEM,
        vec![json!({ "role": "user", "content": input })],
    )
    .to_string()
}

fn task_body(config: &OpenAiConfig, request: &TaskRequest) -> Result<String, ModelError> {
    let tool = &request.tool;
    let mut body = shared(
        config,
        &request.instructions,
        vec![json!({ "role": "user", "content": request.input })],
    );
    body["tools"] = json!([function(&tool.name, &tool.description, &tool.input_schema)?]);
    body["tool_choice"] = json!({ "type": "function", "name": tool.name });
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
                            format!("Error: {}", outcome.text)
                        } else {
                            outcome.text
                        };
                        items.push(json!({
                            "type": "function_call_output",
                            "call_id": outcome.id,
                            "output": output,
                        }));
                    }
                    Part::Note(text) => notes.push(text),
                }
            }
            if !notes.is_empty() {
                items.push(json!({ "role": "user", "content": notes.join("\n\n") }));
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
struct Listed {
    data: Vec<ListedModel>,
}

#[derive(Deserialize)]
struct ListedModel {
    id: String,
}

fn model_names(text: &str) -> Option<Vec<String>> {
    let listed: Listed = serde_json::from_str(text).ok()?;
    let mut names: Vec<String> = listed
        .data
        .into_iter()
        .map(|model| model.id)
        .filter(|id| !id.trim().is_empty())
        .collect();
    names.sort();
    names.dedup();
    Some(names)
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
        trace: Some(ModelTrace {
            provider: String::from(PROVIDER),
            data,
        }),
        unsent,
    })
}

#[cfg(test)]
#[path = "openai.test.rs"]
mod tests;
