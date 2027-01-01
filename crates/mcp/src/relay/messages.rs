//! The JSON-RPC messages dotori and a relayed server trade: what dotori adds to a request,
//! how it reads an answer or a failure, and what the model sees of a result.

use std::path::Path;
use std::path::PathBuf;

use base64::Engine as _;
use dotori_core::message::ImageFormat;
use serde_json::Value;
use serde_json::json;

use crate::Given;
use crate::SAVED;
use crate::downloads;
use crate::oauth;

use super::MODERN;
use super::NEEDS_LOGIN;
use super::states::Trouble;
use super::states::Unconnected;

const HEADER_MISMATCH: i64 = -32020;
const MISSING_CAPABILITY: i64 = -32021;
pub(super) const UNSUPPORTED_VERSION: i64 = -32022;
const NO_METHOD: i64 = -32601;
const TASKS: &str = "io.modelcontextprotocol/tasks";

pub(super) const ICON_SRC_LONGEST: usize = 352 * 1024;

/// The icon of `info`, a server's `serverInfo`, that a window can show: an `https` address or
/// an inline `data:image` no longer than `ICON_SRC_LONGEST`, preferring one that scales, then
/// the largest.
pub fn shown_icon(info: &Value) -> Option<String> {
    let icons = info.get("icons")?.as_array()?;
    icons
        .iter()
        .filter_map(|icon| {
            let src = icon
                .get("src")?
                .as_str()
                .filter(|src| src.len() <= ICON_SRC_LONGEST)?;
            let lower = src.to_ascii_lowercase();
            if !(lower.starts_with("https://") || lower.starts_with("data:image/")) {
                return None;
            }
            let sizes: Vec<&str> = icon
                .get("sizes")
                .and_then(Value::as_array)
                .map(|sizes| sizes.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let scales = sizes.contains(&"any")
                || icon.get("mimeType").and_then(Value::as_str) == Some("image/svg+xml")
                || lower.starts_with("data:image/svg+xml");
            let side = sizes
                .iter()
                .filter_map(|size| size.split_once(['x', 'X'])?.0.parse::<u32>().ok())
                .max()
                .unwrap_or(0);
            Some(((scales, side), src.to_owned()))
        })
        .rev()
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, src)| src)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Era {
    /// The stateless revision: no handshake, every request carries its own `_meta`.
    Modern,
    /// A handshake revision, by the version the server answered `initialize` with.
    Legacy(String),
}

impl Era {
    pub(super) fn version(&self) -> &str {
        match self {
            Self::Modern => MODERN,
            Self::Legacy(version) => version,
        }
    }
}

#[derive(Debug)]
pub(super) enum Failure {
    /// The request never reached the server, so sending it again does no harm.
    Unsent(String),
    /// An HTTP status other than success, with the JSON-RPC message in its body and the
    /// server's `WWW-Authenticate` challenge, if any.
    Status {
        status: u16,
        body: Option<Value>,
        challenge: Option<Box<oauth::Challenge>>,
    },
    /// A JSON-RPC error.
    Rpc {
        code: i64,
        message: String,
        data: Value,
    },
    /// No answer in time; the server was told to stop.
    Late,
    Other(String),
}

impl Failure {
    pub(super) fn say(&self, method: &str) -> String {
        match self {
            Self::Unsent(why) => format!("not delivered: {why}"),
            Self::Status { .. } if self.wants_login() => {
                let more = self
                    .challenge()
                    .is_some_and(|asked| asked.error.as_deref() == Some("insufficient_scope"));
                if more {
                    format!("{method}: the server {NEEDS_LOGIN} with more permission")
                } else {
                    format!("{method}: the server {NEEDS_LOGIN}")
                }
            }
            Self::Status { status, body, .. } => match body.as_ref().and_then(rpc_error) {
                Some((_, message, _)) => format!("answered {status} to {method}: {message}"),
                None => format!("answered {status} to {method}"),
            },
            Self::Rpc { message, .. } => format!("{method} failed: {message}"),
            Self::Late => format!("gave no answer to {method} in time"),
            Self::Other(why) => why.clone(),
        }
    }

    pub(super) fn unconnected(&self, method: &str) -> Unconnected {
        let why = self.say(method);
        if self.wants_login() {
            return Unconnected::needs_login(why);
        }
        let trouble = match self {
            Self::Unsent(_) => Trouble::Unreached,
            Self::Status { status, .. } => Trouble::Refused(*status),
            Self::Late => Trouble::Late,
            Self::Rpc { .. } | Self::Other(_) => Trouble::Other,
        };
        Unconnected::because(trouble, why)
    }

    fn challenge(&self) -> Option<&oauth::Challenge> {
        match self {
            Self::Status { challenge, .. } => challenge.as_deref(),
            _ => None,
        }
    }

    pub(super) fn wants_login(&self) -> bool {
        match self {
            Self::Status { status: 401, .. } => true,
            Self::Status { status: 403, .. } => self
                .challenge()
                .is_some_and(|asked| asked.error.as_deref() == Some("insufficient_scope")),
            _ => false,
        }
    }

    pub(super) fn refused_token(&self) -> bool {
        matches!(self, Self::Status { status: 401, .. })
    }

    pub(super) fn modern(&self) -> Option<(i64, Value)> {
        let (code, data) = match self {
            Self::Rpc { code, data, .. } => (*code, data.clone()),
            Self::Status {
                body: Some(body), ..
            } => {
                let (code, _, data) = rpc_error(body)?;
                (code, data)
            }
            _ => return None,
        };
        [HEADER_MISMATCH, MISSING_CAPABILITY, UNSUPPORTED_VERSION]
            .contains(&code)
            .then_some((code, data))
    }
}

pub(super) fn rpc_error(message: &Value) -> Option<(i64, String, Value)> {
    let error = message.get("error")?;
    Some((
        error.get("code").and_then(Value::as_i64).unwrap_or(0),
        error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("an error")
            .to_owned(),
        error.get("data").cloned().unwrap_or(Value::Null),
    ))
}

pub(super) fn meta(params: Value) -> Value {
    let mut params = match params {
        Value::Object(params) => params,
        _ => serde_json::Map::new(),
    };
    let mut meta = match params.remove("_meta") {
        Some(Value::Object(meta)) => meta,
        _ => serde_json::Map::new(),
    };
    meta.insert(
        String::from("io.modelcontextprotocol/protocolVersion"),
        json!(MODERN),
    );
    meta.insert(
        String::from("io.modelcontextprotocol/clientCapabilities"),
        json!({
            "elicitation": { "form": {}, "url": {} },
            "extensions": { TASKS: {} },
        }),
    );
    meta.insert(
        String::from("io.modelcontextprotocol/clientInfo"),
        json!({ "name": "dotori", "version": env!("CARGO_PKG_VERSION") }),
    );
    params.insert(String::from("_meta"), Value::Object(meta));
    Value::Object(params)
}

/// A header value as the stateless revision sends it: plain when it is safe ASCII, otherwise
/// in the Base64 sentinel.
pub(crate) fn header_value(value: &str) -> String {
    let plain = !value.is_empty()
        && value.bytes().all(|byte| (0x20..0x7f).contains(&byte))
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && !(value.starts_with("=?base64?") && value.ends_with("?="));
    if plain {
        value.to_owned()
    } else {
        format!(
            "=?base64?{}?=",
            base64::engine::general_purpose::STANDARD.encode(value)
        )
    }
}

/// One header a tool asks its arguments to be mirrored into: the header's name and the path of
/// property names from the arguments' root to the value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mirrored {
    pub(crate) header: String,
    pub(crate) path: Vec<String>,
}

/// The headers `x-mcp-header` asks for in an input schema, or why the tool is invalid.
pub(crate) fn mirrored(schema: &Value) -> Result<Vec<Mirrored>, String> {
    fn reachable(
        schema: &Value,
        path: &mut Vec<String>,
        found: &mut Vec<(Value, Vec<String>, Value)>,
    ) {
        let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
            return;
        };
        for (key, property) in properties {
            path.push(key.clone());
            if let Some(header) = property.get("x-mcp-header") {
                found.push((header.clone(), path.clone(), property.clone()));
            }
            reachable(property, path, found);
            path.pop();
        }
    }
    fn everywhere(value: &Value) -> usize {
        match value {
            Value::Object(map) => map
                .iter()
                .map(|(key, inner)| usize::from(key == "x-mcp-header") + everywhere(inner))
                .sum(),
            Value::Array(items) => items.iter().map(everywhere).sum(),
            _ => 0,
        }
    }
    let mut found = Vec::new();
    reachable(schema, &mut Vec::new(), &mut found);
    if found.len() != everywhere(schema) {
        return Err(String::from(
            "x-mcp-header sits where only a chain of properties may hold it",
        ));
    }
    let mut taken: Vec<String> = Vec::new();
    let mut headers = Vec::new();
    for (header, path, property) in found {
        let Some(header) = header.as_str() else {
            return Err(String::from("x-mcp-header is not a string"));
        };
        let token = !header.is_empty()
            && header
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c));
        if !token {
            return Err(format!("x-mcp-header `{header}` is not a header name"));
        }
        if !matches!(
            property.get("type").and_then(Value::as_str),
            Some("string" | "integer" | "boolean")
        ) {
            return Err(format!(
                "x-mcp-header `{header}` is on a value that is not a string, integer or boolean"
            ));
        }
        let lower = header.to_ascii_lowercase();
        if taken.contains(&lower) {
            return Err(format!("x-mcp-header `{header}` is given twice"));
        }
        taken.push(lower);
        headers.push(Mirrored {
            header: format!("Mcp-Param-{header}"),
            path,
        });
    }
    Ok(headers)
}

pub(super) fn mirrored_value(arguments: &Value, path: &[String]) -> Option<String> {
    let value = path
        .iter()
        .try_fold(arguments, |value, key| value.get(key))?;
    match value {
        Value::String(text) => Some(header_value(text)),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) if number.is_i64() || number.is_u64() => Some(number.to_string()),
        _ => None,
    }
}

/// What the model sees of a tool's result. Its pictures are kept in the attachments folder of
/// `work`, and only named without one.
pub(crate) fn seen(result: &Value, work: Option<&Path>) -> Given {
    let blocks = result
        .get("content")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut pictures = Vec::new();
    let mut parts: Vec<String> = blocks
        .iter()
        .filter_map(|block| block_text(block, work, &mut pictures))
        .collect();
    let said_in_text = blocks
        .iter()
        .any(|block| block.get("type").and_then(Value::as_str) == Some("text"));
    if !said_in_text && let Some(structured) = result.get("structuredContent") {
        parts.push(structured.to_string());
    }
    Given {
        text: parts.join("\n"),
        pictures,
    }
}

fn block_text(block: &Value, work: Option<&Path>, pictures: &mut Vec<PathBuf>) -> Option<String> {
    let text = |key: &str| block.get(key).and_then(Value::as_str);
    Some(match text("type")? {
        "text" => text("text")?.to_owned(),
        kind @ ("image" | "audio") => binary(kind, text("mimeType"), text("data"), work, pictures),
        "resource_link" => {
            let named = text("title").or(text("name")).unwrap_or_default();
            let about = text("description")
                .map(|about| format!(": {about}"))
                .unwrap_or_default();
            format!("[link {named} {}{about}]", text("uri").unwrap_or_default())
        }
        "resource" => {
            let resource = block.get("resource")?;
            let field = |key: &str| resource.get(key).and_then(Value::as_str);
            let uri = field("uri").unwrap_or_default();
            match field("text") {
                Some(inner) => format!("[{uri}]\n{inner}"),
                None => binary(uri, field("mimeType"), field("blob"), work, pictures),
            }
        }
        other => format!("[{other} content]"),
    })
}

fn binary(
    named: &str,
    media_type: Option<&str>,
    data: Option<&str>,
    work: Option<&Path>,
    pictures: &mut Vec<PathBuf>,
) -> String {
    let data = data.unwrap_or_default();
    let kind = media_type.unwrap_or("unknown type");
    if let Some(path) = work.and_then(|work| kept(data, work)) {
        let told = format!("[{named}: {kind}, {SAVED} {}]", path.display());
        pictures.push(path);
        return told;
    }
    let size = data.len() / 4 * 3;
    let unseen = if named == "image" || kind.starts_with("image/") {
        ", a picture you have not seen"
    } else {
        ""
    };
    format!("[{named}: {kind}, about {size} bytes{unseen}]")
}

fn kept(data: &str, work: &Path) -> Option<PathBuf> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let format = ImageFormat::sniff(&bytes)?;
    let extension = format.media_type().strip_prefix("image/")?;
    downloads::connector_picture(work, extension, &bytes)
        .inspect_err(|error| eprintln!("dotori: {error}"))
        .ok()
}

pub(super) fn only_reads(tool: &Value) -> bool {
    let Some(annotations) = tool.get("annotations") else {
        return false;
    };
    annotations.get("readOnlyHint") == Some(&Value::Bool(true))
        && matches!(
            annotations.get("destructiveHint"),
            None | Some(Value::Bool(false))
        )
}

pub(super) fn answer_to_server(message: &Value) -> Option<Value> {
    let id = message.get("id")?;
    let method = message.get("method").and_then(Value::as_str)?;
    Some(if method == "ping" {
        json!({ "jsonrpc": "2.0", "id": id, "result": {} })
    } else {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": NO_METHOD, "message": format!("dotori does not answer `{method}`") },
        })
    })
}

pub(super) fn finished(result: &Value, work: Option<&Path>) -> Result<Given, String> {
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(seen(result, None).text);
    }
    Ok(seen(result, work))
}

pub(super) fn event_message(event: &str) -> Option<Value> {
    let data: Vec<&str> = event
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|line| line.strip_prefix(' ').unwrap_or(line))
        .collect();
    if data.is_empty() {
        return None;
    }
    serde_json::from_str(&data.join("\n")).ok()
}
