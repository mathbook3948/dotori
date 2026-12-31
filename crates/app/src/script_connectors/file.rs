//! Static parser, validator, and formatter for script connector files (`data/connectors/*.js`).
//! Reads `const meta = { ... };` without running JavaScript, enforces naming and host bounds,
//! and verifies syntax through QuickJS's compile-only parser.

use dotori_core::tool::ToolName;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;
use sha2::Digest as _;
use sha2::Sha256;

use crate::connector_add;
use crate::grants;
use crate::routines::file::meta_literal;
use crate::routines::file::one_line;
use crate::routines::file::without_invisible_marks;
use crate::secrets;

pub(crate) const MAX_FILE: usize = 64 * 1024;
const MAX_DESCRIPTION: usize = 200;
const MAX_SECRETS: usize = 8;
const MAX_TOOLS: usize = 16;
const MAX_TOOL_NAME: usize = 32;
const MAX_TOOL_DESCRIPTION: usize = 300;
const MAX_SCHEMA_BYTES: usize = 8 * 1024;
const MAX_SCHEMA_DEPTH: usize = 16;
const MAX_COMBINED_TOOL_NAME: usize = 64;

/// One tool exposed by a script connector.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ToolDef {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) read_only: bool,
    pub(crate) input: Value,
}

impl ToolDef {
    pub(crate) fn to_json(&self) -> Value {
        let mut fields = Map::new();
        fields.insert(String::from("name"), Value::from(self.name.clone()));
        fields.insert(
            String::from("description"),
            Value::from(self.description.clone()),
        );
        if self.read_only {
            fields.insert(String::from("readOnly"), Value::from(true));
        }
        fields.insert(String::from("input"), self.input.clone());
        Value::Object(fields)
    }
}

/// Static metadata declared in a script connector's `const meta = { ... };`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConnectorMeta {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) hosts: Vec<String>,
    pub(crate) vault_names: Vec<String>,
    pub(crate) tools: Vec<ToolDef>,
}

impl ConnectorMeta {
    pub(crate) fn to_json(&self) -> Value {
        let mut fields = Map::new();
        fields.insert(String::from("name"), Value::from(self.name.clone()));
        fields.insert(
            String::from("description"),
            Value::from(self.description.clone()),
        );
        fields.insert(String::from("hosts"), Value::from(self.hosts.clone()));
        if !self.vault_names.is_empty() {
            fields.insert(
                String::from("secrets"),
                Value::from(self.vault_names.clone()),
            );
        }
        fields.insert(
            String::from("tools"),
            Value::Array(self.tools.iter().map(ToolDef::to_json).collect()),
        );
        Value::Object(fields)
    }

    pub(crate) fn parse(value: &Value) -> Result<Self, String> {
        let fields = value.as_object().ok_or("`meta` is an object")?;
        let known = ["name", "description", "hosts", "secrets", "tools"];
        if let Some(unknown) = fields.keys().find(|key| !known.contains(&key.as_str())) {
            return Err(format!(
                "`{unknown}` is not a field of a script connector; use {}",
                known.join(", ")
            ));
        }
        let name = fields
            .get("name")
            .and_then(Value::as_str)
            .ok_or("`name` is required")?
            .trim()
            .to_owned();
        if !connector_add::script_name_fits(&name) {
            return Err(format!(
                "`{name}` is not a valid connector name: use 1 to 32 lowercase letters, digits, `_` or `-`, without `__`"
            ));
        }
        let description = clean_text(
            fields
                .get("description")
                .and_then(Value::as_str)
                .ok_or("`description` is required")?,
            "description",
            MAX_DESCRIPTION,
        )?;
        let hosts = parse_hosts(fields.get("hosts"))?;
        let vault_names = parse_vault_names(fields.get("secrets"))?;
        let tools = parse_tools(&name, fields.get("tools"))?;
        Ok(Self {
            name,
            description,
            hosts,
            vault_names,
            tools,
        })
    }

    pub(crate) fn canonical(&self) -> String {
        grants::canonical_json(&self.to_json())
    }
}

/// A validated script connector ready to preview on a card and save on approval.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Draft {
    pub(crate) name: String,
    pub(crate) meta: ConnectorMeta,
    pub(crate) source: String,
    pub(crate) base_hash: Option<String>,
}

impl Draft {
    pub(crate) fn grant_name(&self) -> String {
        grant_name(&self.meta, &self.source)
    }
}

/// A script connector file that could not be parsed, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Broken {
    pub(crate) name: String,
    pub(crate) error: String,
}

/// Parses and validates `const meta = { ... };` at the start of `source` without running QuickJS.
pub(crate) fn parse_meta_only(source: &str) -> Result<(ConnectorMeta, (usize, usize)), String> {
    if source.len() > MAX_FILE {
        return Err(format!(
            "the connector file is larger than {} KiB",
            MAX_FILE / 1024
        ));
    }
    let (value, (begin, end)) = meta_literal(source)?;
    let prefix = source.get(..begin).unwrap_or_default();
    if !starts_with_const_meta(prefix) {
        return Err(String::from(
            "`const meta = { ... };` must appear at the start of the connector file with no code before it",
        ));
    }
    let meta = ConnectorMeta::parse(&value)?;
    Ok((meta, (begin, end)))
}

/// Parses and validates a full script connector file (metadata + QuickJS compile-only check).
pub(crate) fn parse(source: &str) -> Result<ConnectorMeta, String> {
    let (meta, (_, end)) = parse_meta_only(source)?;
    let rest = code_from(source, end);
    if rest.is_empty() {
        return Err(String::from(
            "the connector has no JavaScript code after `const meta`",
        ));
    }
    dotori_mcp::connector::check_syntax(source)?;
    Ok(meta)
}

/// Returns the trimmed JavaScript code that follows `const meta = { ... };`.
pub(crate) fn code(source: &str) -> &str {
    match meta_literal(source) {
        Ok((_, (_, end))) => code_from(source, end),
        Err(_) => source.trim(),
    }
}

fn code_from(source: &str, end: usize) -> &str {
    let rest = source.get(end..).unwrap_or_default().trim_start();
    rest.strip_prefix(';').unwrap_or(rest).trim()
}

fn starts_with_const_meta(prefix: &str) -> bool {
    let rest = skip_blanks_and_comments(prefix);
    let Some(rest) = rest.strip_prefix("const meta") else {
        return false;
    };
    if rest
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$')
    {
        return false;
    }
    let rest = skip_blanks_and_comments(rest);
    let Some(rest) = rest.strip_prefix('=') else {
        return false;
    };
    skip_blanks_and_comments(rest).is_empty()
}

fn skip_blanks_and_comments(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        if let Some(after) = text.strip_prefix("//") {
            match after.find(['\n', '\r', '\u{2028}', '\u{2029}']) {
                Some(nl) => {
                    let len = after[nl..].chars().next().map_or(1, char::len_utf8);
                    text = &after[nl + len..];
                }
                None => return "",
            }
        } else if let Some(after) = text.strip_prefix("/*") {
            match after.find("*/") {
                Some(close) => text = &after[close + 2..],
                None => return text,
            }
        } else {
            return text;
        }
    }
}

/// Formats `meta` and `body` into a canonical `.js` script connector file.
pub(crate) fn format(meta: &ConnectorMeta, body: &str) -> String {
    let head = serde_json::to_string_pretty(&meta.to_json()).unwrap_or_else(|_| String::from("{}"));
    let body = body.trim();
    format!("const meta = {head};\n\n{body}\n")
}

/// Computes the vault grant name covering canonical metadata and code (plus any non-empty prefix).
pub(crate) fn grant_name(meta: &ConnectorMeta, source: &str) -> String {
    let body = match meta_literal(source) {
        Ok((_, (begin, end))) => {
            let prefix = source.get(..begin).unwrap_or_default();
            if starts_with_const_meta(prefix) {
                code_from(source, end).to_owned()
            } else {
                format!("{prefix}\0{}", code_from(source, end))
            }
        }
        Err(_) => source.trim().to_owned(),
    };
    grants::connector_key(&meta.canonical(), &body)
}

/// Computes the SHA-256 fingerprint of a connector file's full source.
pub(crate) fn fingerprint(source: &str) -> String {
    let digest = Sha256::digest(source.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn clean_text(raw: &str, field: &str, max: usize) -> Result<String, String> {
    let clean = without_invisible_marks(&one_line(raw));
    if clean.is_empty() {
        return Err(format!("`{field}` is required"));
    }
    if clean.chars().count() > max {
        return Err(format!("`{field}` is at most {max} characters"));
    }
    Ok(clean)
}

fn parse_hosts(given: Option<&Value>) -> Result<Vec<String>, String> {
    let items = given
        .and_then(Value::as_array)
        .ok_or("`hosts` is required: a list of 1 to 8 host names")?;
    let mut raw = Vec::with_capacity(items.len());
    for item in items {
        let host = item
            .as_str()
            .ok_or("each item in `hosts` must be a host name string")?;
        raw.push(host.to_owned());
    }
    let mut hosts = secrets::hosts_of(&raw, false)?;
    for host in &hosts {
        if host == "localhost"
            || host.ends_with(".localhost")
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
        {
            return Err(format!(
                "`{host}` is this machine, which script connectors do not reach"
            ));
        }
    }
    hosts.sort();
    Ok(hosts)
}

fn parse_vault_names(given: Option<&Value>) -> Result<Vec<String>, String> {
    let Some(given) = given else {
        return Ok(Vec::new());
    };
    let items = given
        .as_array()
        .filter(|items| items.len() <= MAX_SECRETS)
        .ok_or(format!(
            "`secrets` is a list of at most {MAX_SECRETS} vault names"
        ))?;
    let mut names = Vec::new();
    for item in items {
        let name = secrets::name_of(
            item.as_str()
                .ok_or("each item in `secrets` must be a vault name string")?,
        )?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

fn parse_tools(connector: &str, given: Option<&Value>) -> Result<Vec<ToolDef>, String> {
    let items = given
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty() && items.len() <= MAX_TOOLS)
        .ok_or(format!(
            "`tools` is required: a list of 1 to {MAX_TOOLS} tool definitions"
        ))?;
    let mut tools = Vec::with_capacity(items.len());
    for item in items {
        let obj = item
            .as_object()
            .ok_or("each item in `tools` must be an object")?;
        let known = ["name", "description", "readOnly", "input"];
        if let Some(unknown) = obj.keys().find(|key| !known.contains(&key.as_str())) {
            return Err(format!(
                "`{unknown}` is not a field of a connector tool; use {}",
                known.join(", ")
            ));
        }
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .ok_or("each tool requires a `name`")?
            .trim()
            .to_owned();
        if !tool_name_fits(connector, &name) {
            return Err(format!(
                "`{name}` is not a valid tool name: use 1 to {MAX_TOOL_NAME} lowercase letters, \
                 digits, `_` or `-` without `__`, and keep `{connector}__{name}` within \
                 {MAX_COMBINED_TOOL_NAME} characters"
            ));
        }
        if tools.iter().any(|existing: &ToolDef| existing.name == name) {
            return Err(format!("duplicate tool name `{name}` in `{connector}`"));
        }
        let description = clean_text(
            obj.get("description")
                .and_then(Value::as_str)
                .ok_or("each tool requires a `description`")?,
            "tools[].description",
            MAX_TOOL_DESCRIPTION,
        )?;
        let read_only = match obj.get("readOnly") {
            None => false,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return Err(String::from("`readOnly` must be true or false")),
        };
        let input = match obj.get("input") {
            None => serde_json::json!({ "type": "object", "properties": {} }),
            Some(schema) => validate_schema(schema)?,
        };
        tools.push(ToolDef {
            name,
            description,
            read_only,
            input,
        });
    }
    Ok(tools)
}

fn tool_name_fits(connector: &str, name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_TOOL_NAME
        && !name.contains("__")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && connector.len() + 2 + name.len() <= MAX_COMBINED_TOOL_NAME
        && ToolName::relayed(connector, name)
            .is_some_and(|full| full.as_str() == format!("{connector}__{name}"))
}

fn validate_schema(schema: &Value) -> Result<Value, String> {
    let obj = schema
        .as_object()
        .ok_or("`input` must be a JSON Schema object")?;
    if obj.get("type").and_then(Value::as_str) != Some("object") {
        return Err(String::from("`input` must have `\"type\": \"object\"`"));
    }
    if depth_of(schema) > MAX_SCHEMA_DEPTH {
        return Err(format!(
            "`input` schema nests deeper than {MAX_SCHEMA_DEPTH}"
        ));
    }
    if schema.to_string().len() > MAX_SCHEMA_BYTES {
        return Err(format!(
            "`input` schema is larger than {MAX_SCHEMA_BYTES} bytes"
        ));
    }
    Ok(schema.clone())
}

fn depth_of(value: &Value) -> usize {
    match value {
        Value::Object(map) => 1 + map.values().map(depth_of).max().unwrap_or(0),
        Value::Array(items) => 1 + items.iter().map(depth_of).max().unwrap_or(0),
        _ => 0,
    }
}
