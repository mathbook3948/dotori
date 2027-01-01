//! Adapts each tool of an approved script connector into a `dotori_mcp::Tool` and runs
//! post-approval read-only trial calls without touching persistent vault grants or state.

use std::sync::Arc;

use dotori_core::clock::now_ms;
use dotori_core::tool::ToolName;
use dotori_mcp::Tool;
use dotori_mcp::ToolFuture;
use dotori_mcp::connector::CallRequest;
use dotori_mcp::routine::Opened;
use dotori_mcp::routine::Secrets;
use dotori_mcp::routine::Web;
use dotori_mcp::tls::TlsDialer;
use serde_json::Map;
use serde_json::Value;

use crate::grants;
use crate::secrets;
use crate::vault::Vault;

use super::ScriptConnector;
use super::ScriptConnectors;
use super::file::Draft;
use super::file::ToolDef;

/// Vault secrets scoped strictly to one script connector's declared `vault_names` and `hosts`.
pub(crate) struct ConnectorSecrets {
    vault: Arc<Vault>,
    connector: String,
    vault_names: Vec<String>,
    hosts: Vec<String>,
}

impl ConnectorSecrets {
    pub(crate) fn new(
        vault: Arc<Vault>,
        connector: String,
        vault_names: Vec<String>,
        hosts: Vec<String>,
    ) -> Self {
        Self {
            vault,
            connector,
            vault_names,
            hosts,
        }
    }
}

impl Secrets for ConnectorSecrets {
    fn open(&self, name: &str, id: Option<&str>) -> Result<Opened, String> {
        if !self.vault_names.iter().any(|listed| listed == name) {
            return Err(format!(
                "`{name}` is not in `{}`'s `secrets`",
                self.connector
            ));
        }
        let mut opened = secrets::open(&self.vault, name, id)?;
        opened.hosts.retain(|bound| {
            self.hosts
                .iter()
                .any(|allowed| allowed.eq_ignore_ascii_case(bound))
        });
        if opened.hosts.is_empty() {
            return Err(format!(
                "`{name}` shares no host with `{}`'s `hosts` ({})",
                self.connector,
                self.hosts.join(", ")
            ));
        }
        Ok(opened)
    }
}

/// One callable tool exposed by an approved script connector.
pub(crate) struct ScriptTool {
    connector: String,
    full_name: ToolName,
    def: ToolDef,
    grant_name: String,
    connectors: Arc<ScriptConnectors>,
    vault: Arc<Vault>,
    web: Arc<dyn Web>,
    tls: Arc<dyn TlsDialer>,
}

impl ScriptTool {
    pub(crate) fn build_all(
        connector: &ScriptConnector,
        connectors: Arc<ScriptConnectors>,
        vault: Arc<Vault>,
        web: Arc<dyn Web>,
        tls: Arc<dyn TlsDialer>,
    ) -> Vec<Arc<dyn Tool>> {
        connector
            .meta
            .tools
            .iter()
            .filter_map(|def| {
                let full_name = ToolName::relayed(&connector.name, &def.name)?;
                Some(Arc::new(Self {
                    connector: connector.name.clone(),
                    full_name,
                    def: def.clone(),
                    grant_name: connector.grant_name.clone(),
                    connectors: Arc::clone(&connectors),
                    vault: Arc::clone(&vault),
                    web: Arc::clone(&web),
                    tls: Arc::clone(&tls),
                }) as Arc<dyn Tool>)
            })
            .collect()
    }
}

impl Tool for ScriptTool {
    fn name(&self) -> ToolName {
        self.full_name.clone()
    }

    fn description(&self) -> &str {
        &self.def.description
    }

    fn input_schema(&self) -> Value {
        self.def.input.clone()
    }

    fn only_reads(&self) -> bool {
        self.def.read_only
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move {
            let lock = self.connectors.call_lock(&self.connector);
            let _guard = lock.lock().await;
            let connectors = Arc::clone(&self.connectors);
            let name = self.connector.clone();
            let current = tokio::task::spawn_blocking(move || connectors.get(&name))
                .await
                .map_err(|error| error.to_string())??
                .ok_or_else(|| format!("script connector `{}` was removed", self.connector))?;
            if current.grant_name != self.grant_name {
                return Err(format!(
                    "script connector `{}` was updated; wait a moment for reload and try again",
                    self.connector
                ));
            }
            let vault = Arc::clone(&self.vault);
            let grant_name = current.grant_name.clone();
            let approved =
                tokio::task::spawn_blocking(move || grants::connector_granted(&vault, &grant_name))
                    .await
                    .map_err(|error| error.to_string())??;
            if !approved {
                let message = format!(
                    "script connector `{}` changed and needs owner approval before running",
                    self.connector
                );
                self.connectors
                    .set_error(&self.connector, Some(message.clone()));
                return Err(message);
            }
            let connectors = Arc::clone(&self.connectors);
            let name = self.connector.clone();
            let state = tokio::task::spawn_blocking(move || connectors.state(&name))
                .await
                .map_err(|error| error.to_string())??;
            let scoped = ConnectorSecrets::new(
                Arc::clone(&self.vault),
                current.name.clone(),
                current.meta.vault_names.clone(),
                current.meta.hosts.clone(),
            );
            let canonical_source =
                super::file::format(&current.meta, super::file::code(&current.source));
            let ran = dotori_mcp::connector::call(
                CallRequest {
                    source: &canonical_source,
                    hosts: &current.meta.hosts,
                    tool: &self.def.name,
                    input: &arguments,
                    state: &state,
                    now_ms: now_ms(),
                },
                self.web.as_ref(),
                self.tls.as_ref(),
                &scoped,
            )
            .await;
            match ran {
                Ok(result) => {
                    if result.state_changed {
                        let connectors = Arc::clone(&self.connectors);
                        let name = self.connector.clone();
                        let next_state = result.state;
                        tokio::task::spawn_blocking(move || {
                            connectors.save_state(&name, &next_state, now_ms())
                        })
                        .await
                        .map_err(|error| error.to_string())??;
                    }
                    self.connectors.set_error(&self.connector, None);
                    Ok(format_value(&result.value).into())
                }
                Err(error) => {
                    self.connectors
                        .set_error(&self.connector, Some(error.clone()));
                    Err(error)
                }
            }
        })
    }
}

/// Runs one trial call of a `readOnly: true` tool on `draft` after the owner allowed the card,
/// using an ephemeral state copy and in-memory scoped secrets without writing a temporary grant.
pub(crate) async fn try_read_tool(
    draft: &Draft,
    tool_name: &str,
    input: &Value,
    vault: &Arc<Vault>,
    connectors: &Arc<ScriptConnectors>,
    web: &dyn Web,
    tls: &dyn TlsDialer,
) -> Result<String, String> {
    let tool = draft
        .meta
        .tools
        .iter()
        .find(|def| def.name == tool_name)
        .ok_or_else(|| format!("test tool `{tool_name}` is not in `tools`"))?;
    if !tool.read_only {
        return Err(format!(
            "test tool `{tool_name}` must have `readOnly: true`; write tools are never trial-run"
        ));
    }
    let store = Arc::clone(connectors);
    let name = draft.name.clone();
    let state: Map<String, Value> = tokio::task::spawn_blocking(move || store.state(&name))
        .await
        .map_err(|error| error.to_string())?
        .unwrap_or_default();
    let scoped = ConnectorSecrets::new(
        Arc::clone(vault),
        draft.name.clone(),
        draft.meta.vault_names.clone(),
        draft.meta.hosts.clone(),
    );
    let result = dotori_mcp::connector::call(
        CallRequest {
            source: &draft.source,
            hosts: &draft.meta.hosts,
            tool: tool_name,
            input,
            state: &state,
            now_ms: now_ms(),
        },
        web,
        tls,
        &scoped,
    )
    .await?;
    let mut out = format!(
        "Trial of `{tool_name}` returned:\n{}",
        format_value(&result.value)
    );
    if !result.logs.is_empty() {
        out.push_str("\nLogs:\n");
        out.push_str(&result.logs.join("\n"));
    }
    Ok(out)
}

fn format_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
    }
}
