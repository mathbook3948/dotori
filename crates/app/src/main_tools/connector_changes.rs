//! Main-session management tools for connectors: `list_connectors`, `read_connector`,
//! `add_connector`, `edit_connector`, and `remove_connector`. All mutating calls run only in the
//! owner's turn behind an anti-TOCTOU approval card, and `remove_connector` handles both external
//! MCP connectors and script connectors.

use std::path::PathBuf;
use std::sync::Arc;

use dotori_core::BoxFuture;
use dotori_core::clock::now_ms;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_link::form::Lent;
use dotori_mcp::routine::Web;
use dotori_mcp::tls::TlsDialer;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

use crate::confirm::APP_WIDE;
use crate::confirm::Asking;
use crate::connector_add;
use crate::connector_states;
use crate::grants;
use crate::pc_store::PcStore;
use crate::script_connectors::ConnectorMeta;
use crate::script_connectors::Draft;
use crate::script_connectors::ScriptConnectors;
use crate::script_connectors::file;
use crate::script_connectors::tool::try_read_tool;
use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::skill_secrets;
use crate::vault::Vault;
use crate::words::words;

use super::OwnerTurn;

pub(crate) const LIST: &str = "list_connectors";
pub(crate) const READ: &str = "read_connector";
pub(crate) const ADD: &str = "add_connector";
pub(crate) const EDIT: &str = "edit_connector";
pub(crate) const REMOVE: &str = "remove_connector";
pub(crate) const TOOLS: [&str; 5] = [LIST, READ, ADD, EDIT, REMOVE];
pub(crate) const MUTATING: [&str; 3] = [ADD, EDIT, REMOVE];

/// Card field keys for connector approval cards.
pub(crate) mod shown {
    pub(crate) const NAME: &str = "connector_name";
    pub(crate) const KIND: &str = "connector_kind";
    pub(crate) const DESCRIPTION: &str = "connector_description";
    pub(crate) const HOSTS: &str = "connector_hosts";
    pub(crate) const SECRETS: &str = "connector_secrets";
    pub(crate) const TOOLS: &str = "connector_tools";
    pub(crate) const TEST: &str = "connector_test";
    pub(crate) const NOTE: &str = "connector_note";
    pub(crate) const ASKED: &str = "connector_asked";
    pub(crate) const SAVED: &str = "connector_saved";
    pub(crate) const BASE_HASH: &str = "connector_base_hash";
}

/// Which connector runtimes need a synchronous reload after a chat mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReloadScope {
    Scripts,
    All,
}

/// Callback that synchronously refreshes connector tools and `Asking` policies.
pub(crate) type SyncReload = Arc<dyn Fn(ReloadScope) -> BoxFuture<'static, ()> + Send + Sync>;

/// Dependencies for the 5 connector management tools owned by `MainTools`.
#[derive(Clone)]
pub(crate) struct ConnectorTools {
    pub(crate) connectors: Arc<ScriptConnectors>,
    pub(crate) settings: PathBuf,
    pub(crate) vault: Arc<Vault>,
    pub(crate) store: PcStore,
    pub(crate) asking: Arc<Asking>,
    pub(crate) web: Arc<dyn Web>,
    pub(crate) tls: Arc<dyn TlsDialer>,
    pub(crate) reload: SyncReload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrialSpec {
    tool: String,
    input: Value,
}

#[derive(Clone, Debug)]
struct PreparedWrite {
    draft: Draft,
    lent: Vec<Lent>,
    prior_grant: Option<String>,
    test: Option<TrialSpec>,
}

#[derive(Clone, Debug)]
enum RemoveTarget {
    Mcp {
        server: RelaySettings,
        snapshot: String,
    },
    Script {
        name: String,
        description: String,
        hosts: Vec<String>,
        snapshot: String,
    },
}

impl ConnectorTools {
    pub(crate) fn specs() -> [ToolSpec; 5] {
        let tool_schema = json!({
            "type": "array",
            "minItems": 1,
            "maxItems": 16,
            "items": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "maxLength": 32, "description": "Lowercase letters, digits, `_` or `-`, without `__`. Exposed as `<connector>__<tool>`." },
                    "description": { "type": "string", "maxLength": 300 },
                    "readOnly": { "type": "boolean", "description": "True only when the tool strictly reads and changes nothing. Defaults to false." },
                    "input": { "type": "object", "description": "JSON Schema object with `\"type\": \"object\"`." }
                },
                "required": ["name", "description"]
            }
        });
        let test_schema = json!({
            "type": "object",
            "description": "Optional trial call run right after the owner approves the card, before saving. Only tools with `readOnly: true` may be tested.",
            "properties": {
                "tool": { "type": "string" },
                "input": { "type": "object" }
            },
            "required": ["tool"]
        });
        let code_desc = "JavaScript defining `async function call(tool, input, { fetch, tls, vault, state, now })`. \
            `fetch(url, { method, headers, body })` reaches only `hosts` without redirects. \
            `await tls.connect({ host, port })` opens an implicit TLS stream to `hosts` with \
            `write(text)`, `readLine()` (returns string without CRLF, or null on EOF), `readExact(n)`, and `close()`. \
            `vault(name, id?)` returns `{ id, secret() }` with placeholders filled only when sending to bound hosts; \
            `vault.base64(text)` encodes placeholders (e.g. for IMAP AUTHENTICATE PLAIN). \
            `state.get/set/delete` persists small JSON state per connector. No other dotori tools are available inside `call`.";
        [
            ToolSpec {
                name: ToolName::own(LIST),
                description: String::from(
                    "Lists all external MCP connectors and script connectors with their status, \
                     hosts, ask policy, and tools.",
                ),
                input_schema: json!({ "type": "object", "properties": {} }).to_string(),
            },
            ToolSpec {
                name: ToolName::own(READ),
                description: String::from(
                    "Reads the full JavaScript source of a script connector by name.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": { "name": { "type": "string", "maxLength": 32 } },
                    "required": ["name"]
                })
                .to_string(),
            },
            ToolSpec {
                name: ToolName::own(ADD),
                description: String::from(
                    "Creates a dynamic script connector in `data/connectors/<name>.js` for HTTP \
                     APIs or implicit-TLS protocols (such as IMAP or SMTP). Always shows the owner \
                     an approval card first. Read-only tools (`readOnly: true`) run without asking \
                     under the default `changes` policy and can be called in routine checks; write \
                     tools (`readOnly: false`) always ask on a card. Optionally pass `test` for a \
                     post-approval dry-run of a `readOnly: true` tool before saving.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "maxLength": 32, "description": "Lowercase letters, digits, `_` or `-`, without `__`." },
                        "description": { "type": "string", "maxLength": 200, "description": "One short line in the owner's language explaining what this connector does." },
                        "hosts": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 8 },
                        "secrets": { "type": "array", "items": { "type": "string" }, "maxItems": 8, "description": "Vault secret or linked account host names opened via `vault(name)`." },
                        "tools": tool_schema,
                        "code": { "type": "string", "description": code_desc },
                        "test": test_schema
                    },
                    "required": ["name", "description", "hosts", "tools", "code"]
                })
                .to_string(),
            },
            ToolSpec {
                name: ToolName::own(EDIT),
                description: String::from(
                    "Edits an existing script connector by name, updating only the fields you \
                     provide. Always shows the owner an approval card first and re-grants the new \
                     code hash.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "maxLength": 32 },
                        "description": { "type": "string", "maxLength": 200 },
                        "hosts": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 8 },
                        "secrets": { "type": "array", "items": { "type": "string" }, "maxItems": 8 },
                        "tools": tool_schema,
                        "code": { "type": "string", "description": code_desc },
                        "test": test_schema
                    },
                    "required": ["name"]
                })
                .to_string(),
            },
            ToolSpec {
                name: ToolName::own(REMOVE),
                description: String::from(
                    "Removes an external MCP connector or a script connector by name. Always \
                     shows the owner a confirmation card first.",
                ),
                input_schema: json!({
                    "type": "object",
                    "properties": { "name": { "type": "string", "maxLength": 32 } },
                    "required": ["name"]
                })
                .to_string(),
            },
        ]
    }

    pub(crate) async fn run(
        &self,
        turn: &OwnerTurn,
        call: ToolCall,
    ) -> Result<ToolOutput, ToolError> {
        let failed = |detail| ToolError { detail };
        let input: Value = serde_json::from_str(&call.input)
            .map_err(|error| failed(format!("the input is not JSON: {error}")))?;
        match call.name.as_str() {
            LIST => self.list().await.map(ToolOutput::from).map_err(failed),
            READ => self
                .read(&input)
                .await
                .map(ToolOutput::from)
                .map_err(failed),
            ADD | EDIT => {
                turn.owners().map_err(failed)?;
                let adding = call.name == ADD;
                let prepared = self.prepare_write(adding, &input).await.map_err(failed)?;
                let mut fields = write_card(&prepared);
                fields.insert(String::from(shown::ASKED), Value::from(input.to_string()));
                let card = ToolCall {
                    input: Value::Object(fields).to_string(),
                    ..call
                };
                let allowed = Arc::new(Allowed {
                    tools: self.clone(),
                });
                self.asking.ask(card, allowed).await
            }
            REMOVE => {
                turn.owners().map_err(failed)?;
                let target = self.prepare_remove(&input).await.map_err(failed)?;
                let mut fields = remove_card(&target);
                fields.insert(String::from(shown::ASKED), Value::from(input.to_string()));
                let card = ToolCall {
                    input: Value::Object(fields).to_string(),
                    ..call
                };
                let allowed = Arc::new(Allowed {
                    tools: self.clone(),
                });
                self.asking.ask(card, allowed).await
            }
            other => Err(failed(format!("unknown connector tool `{other}`"))),
        }
    }

    async fn list(&self) -> Result<String, String> {
        let settings_path = self.settings.clone();
        let connectors = Arc::clone(&self.connectors);
        let vault = Arc::clone(&self.vault);
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            let settings = Settings::load(&settings_path)?;
            let states = connector_states::read(&store);
            let listing = connectors.list()?;
            let mut lines = Vec::new();
            if settings.mcp.is_empty() && listing.connectors.is_empty() && listing.broken.is_empty()
            {
                return Ok(String::from("No connectors are configured."));
            }
            if !settings.mcp.is_empty() {
                lines.push(String::from("External MCP connectors:"));
                for server in &settings.mcp {
                    let target = if let Some(url) = &server.url {
                        url.clone()
                    } else if let Some(cmd) = &server.command {
                        format!("command `{cmd}`")
                    } else {
                        let names: Vec<&str> =
                            server.parts.iter().map(|p| p.name.as_str()).collect();
                        format!("parts [{}]", names.join(", "))
                    };
                    let state_text = server
                        .servers()
                        .iter()
                        .filter_map(|(name, _)| states.get(name).map(|s| format!("{name}: {s:?}")))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let suffix = if state_text.is_empty() {
                        String::new()
                    } else {
                        format!(" ({state_text})")
                    };
                    lines.push(format!(
                        "- {} [mcp, ask: {}]: {}{}",
                        server.name,
                        server.ask.id(),
                        target,
                        suffix
                    ));
                }
            }
            if !listing.connectors.is_empty() {
                lines.push(String::from("Script connectors:"));
                for item in &listing.connectors {
                    let approved = grants::connector_granted(&vault, &item.grant_name)?;
                    let conflict = connector_add::taken_by_mcp(&settings.mcp, &item.name);
                    let status = if conflict {
                        "conflict with MCP connector"
                    } else if !approved {
                        "needs approval"
                    } else {
                        "active"
                    };
                    let tool_list: Vec<String> = item
                        .meta
                        .tools
                        .iter()
                        .map(|t| {
                            let mode = if t.read_only { "read-only" } else { "write" };
                            format!("{}__{} ({mode})", item.name, t.name)
                        })
                        .collect();
                    let mut line = format!(
                        "- {} [script, {}, ask: {}]: {} | hosts: {} | tools: {}",
                        item.name,
                        status,
                        item.ask.id(),
                        item.meta.description,
                        item.meta.hosts.join(", "),
                        tool_list.join(", ")
                    );
                    if let Some(error) = &item.last_error {
                        line.push_str(&format!(" | last error: {error}"));
                    }
                    lines.push(line);
                }
            }
            if !listing.broken.is_empty() {
                lines.push(String::from("Broken script connector files:"));
                for broken in &listing.broken {
                    lines.push(format!("- {}: {}", broken.name, broken.error));
                }
            }
            Ok(lines.join("\n"))
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn read(&self, input: &Value) -> Result<String, String> {
        let name = input
            .get("name")
            .and_then(Value::as_str)
            .ok_or("`name` is required")?
            .trim()
            .to_owned();
        if !connector_add::script_name_fits(&name) {
            return Err(format!("`{name}` is not a valid script connector name"));
        }
        let connectors = Arc::clone(&self.connectors);
        tokio::task::spawn_blocking(move || {
            connectors
                .read_file_checked(&name)?
                .ok_or_else(|| format!("no script connector named `{name}`"))
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn prepare_write(&self, adding: bool, input: &Value) -> Result<PreparedWrite, String> {
        let obj = input
            .as_object()
            .ok_or("input must be a JSON object")?
            .clone();
        let name = obj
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
        let test = parse_test(obj.get("test"))?;
        let connectors = Arc::clone(&self.connectors);
        let settings_path = self.settings.clone();
        let vault = Arc::clone(&self.vault);
        tokio::task::spawn_blocking(move || {
            let settings = Settings::load(&settings_path)?;
            let existing = connectors.read_file_checked(&name)?;
            let (meta_value, code_body, base_hash, prior_grant) = if adding {
                if connector_add::taken_by_mcp(&settings.mcp, &name) || existing.is_some() {
                    return Err(format!(
                        "a connector named `{name}` already exists; pick another name or use `edit_connector`"
                    ));
                }
                let listing = connectors.list()?;
                let total = listing.connectors.len() + listing.broken.len();
                if total >= crate::script_connectors::MAX_CONNECTORS {
                    return Err(format!(
                        "dotori keeps at most {} script connectors; remove one first",
                        crate::script_connectors::MAX_CONNECTORS
                    ));
                }
                let code = obj
                    .get("code")
                    .and_then(Value::as_str)
                    .ok_or("`code` is required")?
                    .to_owned();
                let mut meta_map = Map::new();
                meta_map.insert(String::from("name"), Value::from(name.clone()));
                for key in ["description", "hosts", "secrets", "tools"] {
                    if let Some(value) = obj.get(key) {
                        meta_map.insert(String::from(key), value.clone());
                    }
                }
                (Value::Object(meta_map), code, None, None)
            } else {
                let Some(current_raw) = existing else {
                    return Err(format!("no script connector named `{name}` to edit"));
                };
                if connector_add::taken_by_mcp(&settings.mcp, &name) {
                    return Err(format!(
                        "an external MCP connector named `{name}` already exists; remove it before editing this script connector"
                    ));
                }
                let base_hash = Some(file::fingerprint(&current_raw));
                let current_meta = file::parse_meta_only(&current_raw).ok().map(|(meta, _)| meta);
                let prior_grant = current_meta
                    .as_ref()
                    .map(|meta| file::grant_name(meta, &current_raw));
                let mut meta_map = match &current_meta {
                    Some(meta) => meta.to_json().as_object().cloned().unwrap_or_default(),
                    None => {
                        let mut m = Map::new();
                        m.insert(String::from("name"), Value::from(name.clone()));
                        m
                    }
                };
                for key in ["description", "hosts", "secrets", "tools"] {
                    if let Some(value) = obj.get(key) {
                        meta_map.insert(String::from(key), value.clone());
                    }
                }
                let code = match obj.get("code") {
                    Some(Value::String(new_code)) => new_code.clone(),
                    Some(_) => return Err(String::from("`code` must be a JavaScript string")),
                    None if current_meta.is_some() => file::code(&current_raw).to_owned(),
                    None => {
                        return Err(String::from(
                            "the existing connector's `const meta` header is broken; pass `code` along with metadata to repair it",
                        ));
                    }
                };
                (Value::Object(meta_map), code, base_hash, prior_grant)
            };
            let meta = ConnectorMeta::parse(&meta_value)?;
            if let Some(trial) = &test {
                let target = meta
                    .tools
                    .iter()
                    .find(|def| def.name == trial.tool)
                    .ok_or_else(|| {
                        format!(
                            "`test.tool` `{}` is not listed in `tools`",
                            trial.tool
                        )
                    })?;
                if !target.read_only {
                    return Err(format!(
                        "`test.tool` `{}` has `readOnly: false`; only `readOnly: true` tools may be trial-run",
                        trial.tool
                    ));
                }
            }
            let lent = grants::lent(&vault, &meta.vault_names)?;
            for item in &lent {
                let overlaps = item.hosts.iter().any(|bound| {
                    meta.hosts
                        .iter()
                        .any(|allowed| allowed.eq_ignore_ascii_case(bound))
                });
                if !overlaps {
                    return Err(format!(
                        "vault secret `{}` is bound to {}, which shares no host with `hosts` ({})",
                        item.name,
                        item.hosts.join(", "),
                        meta.hosts.join(", ")
                    ));
                }
            }
            let source = file::format(&meta, &code_body);
            file::parse(&source)?;
            skill_secrets::check_source(&vault, &format!("{name}.js"), &source)?;
            let draft = Draft {
                name,
                meta,
                source,
                base_hash,
            };
            Ok(PreparedWrite {
                draft,
                lent,
                prior_grant,
                test,
            })
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn prepare_remove(&self, input: &Value) -> Result<RemoveTarget, String> {
        let name = input
            .get("name")
            .and_then(Value::as_str)
            .ok_or("`name` is required")?
            .trim()
            .to_owned();
        if !connector_add::name_fits(&name) {
            return Err(format!("`{name}` is not a valid connector name"));
        }
        let settings_path = self.settings.clone();
        let connectors = Arc::clone(&self.connectors);
        tokio::task::spawn_blocking(move || {
            let settings = Settings::load(&settings_path)?;
            if let Some(server) = settings.mcp.into_iter().find(|server| server.name == name) {
                let snapshot = serde_json::to_string(&server).unwrap_or_default();
                return Ok(RemoveTarget::Mcp { server, snapshot });
            }
            if connector_add::script_name_fits(&name)
                && let Some(raw) = connectors.read_file_checked(&name)?
            {
                let snapshot = file::fingerprint(&raw);
                let (description, hosts) = match file::parse(&raw) {
                    Ok(meta) => (meta.description, meta.hosts),
                    Err(error) => (format!("(broken file: {error})"), Vec::new()),
                };
                return Ok(RemoveTarget::Script {
                    name,
                    description,
                    hosts,
                    snapshot,
                });
            }
            Err(format!("no connector named `{name}`"))
        })
        .await
        .map_err(|error| error.to_string())?
    }

    async fn commit_write(&self, adding: bool, prepared: PreparedWrite) -> Result<String, String> {
        let trial_note = match &prepared.test {
            Some(trial) => {
                let out = try_read_tool(
                    &prepared.draft,
                    &trial.tool,
                    &trial.input,
                    &self.vault,
                    &self.connectors,
                    self.web.as_ref(),
                    self.tls.as_ref(),
                )
                .await
                .map_err(|error| format!("{error}; nothing was saved"))?;
                format!("\n{out}")
            }
            None => String::new(),
        };
        let connectors = Arc::clone(&self.connectors);
        let settings_path = self.settings.clone();
        let vault = Arc::clone(&self.vault);
        let draft = prepared.draft.clone();
        let prior_grant = prepared.prior_grant.clone();
        let new_grant = draft.grant_name();
        tokio::task::spawn_blocking(move || {
            let settings = Settings::load(&settings_path)?;
            if connector_add::taken_by_mcp(&settings.mcp, &draft.name) {
                return Err(format!(
                    "an external MCP connector named `{}` now exists, so nothing was saved",
                    draft.name
                ));
            }
            let already_granted = grants::connector_granted(&vault, &new_grant)?;
            if !already_granted {
                grants::allow_connector(&vault, &new_grant)?;
            }
            if let Err(error) = connectors.save_checked(&draft, adding, now_ms()) {
                if !already_granted {
                    let _ = grants::remove_connector_grant(&vault, &new_grant);
                }
                return Err(error);
            }
            if let Some(old_key) = prior_grant
                && old_key != new_grant
            {
                let still_used = connectors
                    .list()
                    .map(|listing| {
                        listing
                            .connectors
                            .iter()
                            .any(|item| item.grant_name == old_key)
                    })
                    .unwrap_or(true);
                if !still_used {
                    let _ = grants::remove_connector_grant(&vault, &old_key);
                }
            }
            Ok::<(), String>(())
        })
        .await
        .map_err(|error| error.to_string())??;
        (self.reload)(ReloadScope::Scripts).await;
        let verb = if adding { "Added" } else { "Updated" };
        let tool_names: Vec<String> = prepared
            .draft
            .meta
            .tools
            .iter()
            .map(|t| format!("{}__{}", prepared.draft.name, t.name))
            .collect();
        Ok(format!(
            "{verb} script connector `{}` ({}). Tools ready: {}.{}",
            prepared.draft.name,
            prepared.draft.meta.description,
            tool_names.join(", "),
            trial_note
        ))
    }

    async fn commit_remove(&self, target: RemoveTarget) -> Result<String, String> {
        let settings_path = self.settings.clone();
        let vault = Arc::clone(&self.vault);
        let connectors = Arc::clone(&self.connectors);
        let scope = match target {
            RemoveTarget::Script { .. } => ReloadScope::Scripts,
            RemoveTarget::Mcp { .. } => ReloadScope::All,
        };
        let message = tokio::task::spawn_blocking(move || match target {
            RemoveTarget::Mcp { server, .. } => {
                match connector_add::remove(&settings_path, &vault, &server.name) {
                    Ok(removed) => {
                        if let Some(vault_error) = removed.vault_error {
                            Ok(format!(
                                "Removed MCP connector `{}` (note: clearing its vault entry failed: {vault_error}).",
                                server.name
                            ))
                        } else {
                            Ok(format!("Removed MCP connector `{}`.", server.name))
                        }
                    }
                    Err(connector_add::Refused::Gone) => {
                        Err(format!("connector `{}` was already removed", server.name))
                    }
                    Err(connector_add::Refused::Vault(error)) => Err(error),
                    Err(connector_add::Refused::Settings(error)) => Err(error),
                    Err(connector_add::Refused::Taken) => {
                        Err(String::from("connector name conflict"))
                    }
                }
            }
            RemoveTarget::Script { name, .. } => {
                let prior_grant = connectors.remove(&name, now_ms())?;
                if let Some(old_key) = prior_grant {
                    let still_used = connectors
                        .list()
                        .map(|listing| {
                            listing
                                .connectors
                                .iter()
                                .any(|item| item.grant_name == old_key)
                        })
                        .unwrap_or(true);
                    if !still_used {
                        let _ = grants::remove_connector_grant(&vault, &old_key);
                    }
                }
                Ok(format!("Removed script connector `{name}`."))
            }
        })
        .await
        .map_err(|error| error.to_string())??;
        (self.reload)(scope).await;
        Ok(message)
    }
}

struct Allowed {
    tools: ConnectorTools,
}

impl Toolbox for Allowed {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let outcome = async {
                let mut shown: Map<String, Value> =
                    serde_json::from_str(&call.input).map_err(|error| error.to_string())?;
                shown.remove(APP_WIDE);
                let asked = shown
                    .remove(shown::ASKED)
                    .and_then(|asked| asked.as_str().map(str::to_owned))
                    .ok_or("the allowed connector action could not be read")?;
                let input: Value =
                    serde_json::from_str(&asked).map_err(|error| error.to_string())?;
                match call.name.as_str() {
                    ADD | EDIT => {
                        let adding = call.name == ADD;
                        let prepared = self.tools.prepare_write(adding, &input).await?;
                        if write_card(&prepared) != shown {
                            return Err(String::from(
                                "the connector is not what the owner saw on the card any more, so nothing was saved; ask again",
                            ));
                        }
                        self.tools.commit_write(adding, prepared).await
                    }
                    REMOVE => {
                        let target = self.tools.prepare_remove(&input).await?;
                        if remove_card(&target) != shown {
                            return Err(String::from(
                                "the connector changed since the card was shown, so nothing was removed; ask again",
                            ));
                        }
                        self.tools.commit_remove(target).await
                    }
                    other => Err(format!("unknown connector action `{other}`")),
                }
            };
            outcome
                .await
                .map(ToolOutput::from)
                .map_err(|detail| ToolError { detail })
        })
    }
}

fn parse_test(given: Option<&Value>) -> Result<Option<TrialSpec>, String> {
    let Some(given) = given else {
        return Ok(None);
    };
    if given.is_null() {
        return Ok(None);
    }
    let obj = given
        .as_object()
        .ok_or("`test` must be an object with `tool` and optional `input`")?;
    let tool = obj
        .get("tool")
        .and_then(Value::as_str)
        .ok_or("`test.tool` is required")?
        .trim()
        .to_owned();
    let input = match obj.get("input") {
        None | Some(Value::Null) => json!({}),
        Some(value @ Value::Object(_)) => value.clone(),
        Some(_) => return Err(String::from("`test.input` must be a JSON object")),
    };
    Ok(Some(TrialSpec { tool, input }))
}

fn write_card(prepared: &PreparedWrite) -> Map<String, Value> {
    let meta = &prepared.draft.meta;
    let chat = &words().chat;
    let mut fields = Map::new();
    fields.insert(String::from(shown::NAME), json!(meta.name));
    fields.insert(String::from(shown::DESCRIPTION), json!(meta.description));
    fields.insert(String::from(shown::HOSTS), json!(meta.hosts));
    if !prepared.lent.is_empty() {
        let lines: Vec<String> = prepared
            .lent
            .iter()
            .map(|lent| (chat.grant_line)(&lent.name, &lent.hosts.join(", ")))
            .collect();
        fields.insert(String::from(shown::SECRETS), json!(lines));
    }
    let tool_lines: Vec<String> = meta
        .tools
        .iter()
        .map(|t| {
            let badge = if t.read_only {
                chat.connector_tool_read_only
            } else {
                chat.connector_tool_write
            };
            format!("{} ({}) - {}", t.name, badge, t.description)
        })
        .collect();
    fields.insert(String::from(shown::TOOLS), json!(tool_lines));
    if let Some(trial) = &prepared.test {
        let shown_input =
            serde_json::to_string(&trial.input).unwrap_or_else(|_| String::from("{}"));
        fields.insert(
            String::from(shown::TEST),
            json!(format!("{}({})", trial.tool, shown_input)),
        );
    }
    fields.insert(String::from(shown::SAVED), json!(prepared.draft.source));
    if let Some(base_hash) = &prepared.draft.base_hash {
        fields.insert(String::from(shown::BASE_HASH), json!(base_hash));
    }
    fields
}

fn remove_card(target: &RemoveTarget) -> Map<String, Value> {
    let chat = &words().chat;
    let mut fields = Map::new();
    match target {
        RemoveTarget::Mcp { server, snapshot } => {
            fields.insert(String::from(shown::NAME), json!(server.name));
            let place = server
                .url
                .clone()
                .or_else(|| server.command.clone())
                .unwrap_or_else(|| {
                    server
                        .parts
                        .iter()
                        .map(|p| p.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                });
            fields.insert(
                String::from(shown::KIND),
                json!(format!("{} ({})", chat.connector_kind_mcp, place)),
            );
            fields.insert(
                String::from(shown::NOTE),
                json!(chat.connector_remove_mcp_note),
            );
            fields.insert(String::from(shown::SAVED), json!(snapshot));
        }
        RemoveTarget::Script {
            name,
            description,
            hosts,
            snapshot,
        } => {
            fields.insert(String::from(shown::NAME), json!(name));
            fields.insert(String::from(shown::KIND), json!(chat.connector_kind_custom));
            if !description.is_empty() {
                fields.insert(String::from(shown::DESCRIPTION), json!(description));
            }
            if !hosts.is_empty() {
                fields.insert(String::from(shown::HOSTS), json!(hosts));
            }
            fields.insert(
                String::from(shown::NOTE),
                json!(chat.connector_remove_custom_note),
            );
            fields.insert(String::from(shown::SAVED), json!(snapshot));
        }
    }
    fields
}

#[cfg(test)]
#[path = "connector_changes.test.rs"]
mod tests;
