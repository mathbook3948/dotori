//! The tools of an MCP server over Streamable HTTP, as core's toolbox.

use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::Given;
use dotori_mcp::server::KEPT;
use dotori_secret::Secret;
use reqwest::Client;
use reqwest::header::ACCEPT;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;
use serde_json::json;

use crate::attachment;

const VERSION: &str = "2025-11-25";
const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";
const CALL_WAIT: Duration = Duration::from_secs(300);

/// An MCP server's tools. The list is read once when connecting.
#[derive(Debug)]
pub struct McpTools {
    client: Client,
    url: String,
    token: Secret<String>,
    session_id: Option<Secret<String>>,
    version: String,
    specs: Vec<ToolSpec>,
    next_id: AtomicU64,
    waits: fn(&str) -> Duration,
}

impl McpTools {
    /// Starts a session with the server at `url` and reads its tools.
    pub async fn connect(url: impl Into<String>, token: Secret<String>) -> Result<Self, String> {
        let client = dotori_http::client()
            .timeout(CALL_WAIT)
            .no_proxy()
            .build()
            .map_err(|error| error.to_string())?;
        let mut tools = Self {
            client,
            url: url.into(),
            token,
            session_id: None,
            version: String::from(VERSION),
            specs: Vec::new(),
            next_id: AtomicU64::new(1),
            waits: |_| Duration::ZERO,
        };
        let (reply, session_id) = tools
            .request(
                "initialize",
                json!({
                    "protocolVersion": VERSION,
                    "capabilities": {},
                    "clientInfo": { "name": "dotori", "version": env!("CARGO_PKG_VERSION") },
                }),
                Duration::ZERO,
            )
            .await?;
        tools.session_id = session_id;
        if let Some(version) = reply.get("protocolVersion").and_then(Value::as_str) {
            tools.version = version.to_owned();
        }
        tools.notify("notifications/initialized").await?;
        let (listed, _) = tools
            .request("tools/list", json!({}), Duration::ZERO)
            .await?;
        tools.specs = specs(&listed)?;
        Ok(tools)
    }

    /// Gives a call to a tool as long as `waits` says it may wait for someone, on top of the usual
    /// time.
    #[must_use]
    pub fn waiting(self, waits: fn(&str) -> Duration) -> Self {
        Self { waits, ..self }
    }

    /// The tools the server lists now, which can change while this session stays open.
    pub async fn listed(&self) -> Result<Vec<ToolSpec>, String> {
        let (listed, _) = self
            .request("tools/list", json!({}), Duration::ZERO)
            .await?;
        specs(&listed)
    }

    /// The tools the server lists at its address with `path` after it, as [`McpTools::run_at`]
    /// calls them.
    pub async fn listed_at(&self, path: &str) -> Result<Vec<ToolSpec>, String> {
        let url = format!("{}/{path}", self.url);
        let (listed, _) = self
            .request_at(&url, "tools/list", json!({}), Duration::ZERO)
            .await?;
        specs(&listed)
    }

    async fn request(
        &self,
        method: &str,
        params: Value,
        waits: Duration,
    ) -> Result<(Value, Option<Secret<String>>), String> {
        self.request_at(&self.url, method, params, waits).await
    }

    async fn request_at(
        &self,
        url: &str,
        method: &str,
        params: Value,
        waits: Duration,
    ) -> Result<(Value, Option<Secret<String>>), String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let response = self
            .post_to(url, body)
            .timeout(CALL_WAIT + waits)
            .send()
            .await
            .map_err(|error| format!("MCP server unreachable: {error}"))?;
        let status = response.status();
        let session_id = response
            .headers()
            .get(SESSION)
            .and_then(|value| value.to_str().ok())
            .map(Secret::from);
        let kind = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let text = response
            .text()
            .await
            .map_err(|error| format!("MCP reply unreadable: {error}"))?;
        if !status.is_success() {
            return Err(format!("MCP server answered {status} to {method}"));
        }
        let message = if kind.starts_with("text/event-stream") {
            from_events(&text, id)
        } else {
            serde_json::from_str(&text).ok()
        }
        .ok_or_else(|| format!("MCP server gave no answer to {method}"))?;
        if let Some(error) = message.get("error") {
            let detail = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("an error");
            return Err(format!("MCP {method} failed: {detail}"));
        }
        let result = message.get("result").cloned().unwrap_or(Value::Null);
        Ok((result, session_id))
    }

    async fn notify(&self, method: &str) -> Result<(), String> {
        let response = self
            .post_to(&self.url, json!({ "jsonrpc": "2.0", "method": method }))
            .send()
            .await
            .map_err(|error| format!("MCP server unreachable: {error}"))?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(format!(
                "MCP server answered {} to {method}",
                response.status()
            ))
        }
    }

    fn post_to(&self, url: &str, body: Value) -> reqwest::RequestBuilder {
        let mut request = self
            .client
            .post(url)
            .bearer_auth(self.token.expose())
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .header(PROTOCOL, &self.version)
            .body(body.to_string());
        if let Some(session_id) = &self.session_id {
            request = request.header(SESSION, session_id.expose());
        }
        request
    }

    async fn call(&self, call: ToolCall) -> Result<ToolOutput, ToolError> {
        self.call_at(&self.url, call).await
    }

    /// Runs `call` at the server's address with `path` after it, such as the browser tab of one
    /// run of dotori's own server.
    pub async fn run_at(&self, path: &str, call: ToolCall) -> Result<ToolOutput, ToolError> {
        self.call_at(&format!("{}/{path}", self.url), call).await
    }

    async fn call_at(&self, url: &str, call: ToolCall) -> Result<ToolOutput, ToolError> {
        let arguments: Value = serde_json::from_str(&call.input)
            .map_err(|error| ToolError::new(format!("the input is not JSON: {error}")))?;
        let (result, _) = self
            .request_at(
                url,
                "tools/call",
                json!({ "name": call.name, "arguments": arguments }),
                (self.waits)(&call.name),
            )
            .await
            .map_err(ToolError::new)?;
        let given = given(&result);
        if result
            .get("isError")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            Err(ToolError::from(Told::read(&given.text)))
        } else {
            Ok(attachment::output(given).await)
        }
    }
}

fn given(result: &Value) -> Given {
    let mut texts = Vec::new();
    let mut pictures = Vec::new();
    let content = result.get("content").and_then(Value::as_array);
    for part in content.into_iter().flatten() {
        let kept = part
            .get("_meta")
            .and_then(|meta| meta.get(KEPT))
            .and_then(Value::as_str);
        match (part.get("type").and_then(Value::as_str), kept) {
            (Some("text"), _) => {
                texts.extend(part.get("text").and_then(Value::as_str).map(str::to_owned));
            }
            (Some("image"), Some(path)) => pictures.push(PathBuf::from(path)),
            (Some(other), _) => texts.push(format!("[{other} content you have not seen]")),
            (None, _) => {}
        }
    }
    Given {
        text: texts.join("\n"),
        pictures,
    }
}

impl Toolbox for McpTools {
    fn specs(&self) -> Vec<ToolSpec> {
        self.specs.clone()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(self.call(call))
    }
}

fn specs(listed: &Value) -> Result<Vec<ToolSpec>, String> {
    let tools = listed
        .get("tools")
        .and_then(Value::as_array)
        .ok_or("MCP tools/list gave no tools")?;
    Ok(tools
        .iter()
        .filter_map(|tool| {
            Some(ToolSpec {
                name: ToolName::listed(tool.get("name")?.as_str()?)?,
                description: tool
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                input_schema: tool
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object" }))
                    .to_string(),
            })
        })
        .collect())
}

/// The response with `id` among the events of a server that answers with a stream.
pub(crate) fn from_events(text: &str, id: u64) -> Option<Value> {
    let mut data = String::new();
    for line in text.lines().chain(std::iter::once("")) {
        if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        } else if line.is_empty() && !data.is_empty() {
            if let Ok(message) = serde_json::from_str::<Value>(&data)
                && message.get("id").and_then(Value::as_u64) == Some(id)
            {
                return Some(message);
            }
            data.clear();
        }
    }
    None
}

#[cfg(test)]
#[path = "mcp.test.rs"]
mod tests;
