//! The owner's leave for a routine's check to open what the vault keeps with `vault(name)` and to
//! call the tools its `meta` lists as `tools.<name>(...)`. The owner gives it on the card that
//! shows the whole routine, and it holds for that check as written, with the secrets, tools and
//! hosts its `meta` lists: a check or a list that changes needs the owner's leave again, so no
//! edit turns a check the owner allowed into another.

use std::sync::Arc;

use dotori_core::clock::now_ms;
use dotori_core::tool::Told;
use dotori_link::form::Lent;
use dotori_mcp::routine::NoSecrets;
use dotori_mcp::routine::Opened;
use dotori_mcp::routine::Secrets;
use sha2::Digest as _;
use sha2::Sha256;

use crate::confirm::Asking;
use crate::routines::Meta;
use crate::routines::Routines;
use crate::routines::file;
use crate::secrets;
use crate::vault::Vault;

const PREFIX: &str = "grant:";
const CONNECTOR_PREFIX: &str = "connector_grant:";
const CONNECTOR_MARKER: &str = "1";

/// Whether `name` is a vault grant key rather than an API key or secret.
pub(crate) fn is_grant(name: &str) -> bool {
    name.starts_with(PREFIX) || name.starts_with(CONNECTOR_PREFIX)
}

/// Serializes `value` with object keys sorted recursively, regardless of `serde_json/preserve_order`.
pub(crate) fn canonical_json(value: &serde_json::Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                write_canonical(&map[key], out);
            }
            out.push('}');
        }
        serde_json::Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        other => {
            out.push_str(&serde_json::to_string(other).unwrap_or_default());
        }
    }
}

/// The vault key holding the owner's approval for a script connector with canonical metadata and code.
pub(crate) fn connector_key(canonical_meta: &str, code: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(canonical_meta.as_bytes());
    hash.update([0]);
    hash.update(code.as_bytes());
    let digest: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{CONNECTOR_PREFIX}{digest}")
}

/// Whether the owner has approved the script connector grant `key`.
pub(crate) fn connector_granted(vault: &Vault, key: &str) -> Result<bool, String> {
    Ok(vault.get(key)?.is_some())
}

/// Records the owner's approval for the script connector grant `key`.
pub(crate) fn allow_connector(vault: &Vault, key: &str) -> Result<(), String> {
    vault.set(key, CONNECTOR_MARKER, now_ms())
}

/// Removes one specific prior script connector grant `key` without sweeping unrelated grants.
pub(crate) fn remove_connector_grant(vault: &Vault, key: &str) -> Result<(), String> {
    if key.starts_with(CONNECTOR_PREFIX) && vault.get(key)?.is_some() {
        vault.remove(key, now_ms())?;
    }
    Ok(())
}

/// What a check asks the owner's leave for: the secrets it opens from the vault and the tools it
/// calls.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Uses {
    pub(crate) vault_names: Vec<String>,
    pub(crate) tools: Vec<String>,
    pub(crate) hosts: Vec<String>,
}

impl Uses {
    pub(crate) fn of(meta: &Meta) -> Self {
        Self {
            vault_names: meta.vault_names.clone(),
            tools: meta.tool_names.clone(),
            hosts: meta.hosts.clone(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.vault_names.is_empty() && self.tools.is_empty()
    }

    /// What the check does with them, as a predicate: `open a from the vault and call b, c`.
    pub(crate) fn said(&self) -> String {
        let mut parts = Vec::new();
        if !self.vault_names.is_empty() {
            parts.push(format!(
                "open {} from the vault",
                self.vault_names.join(", ")
            ));
        }
        if !self.tools.is_empty() {
            parts.push(format!("call the tools {}", self.tools.join(", ")));
        }
        parts.join(" and ")
    }
}

/// Where the vault keeps the owner's leave for the check in `source` to use `uses`.
pub(crate) fn key(uses: &Uses, source: &str) -> String {
    let mut hash = Sha256::new();
    for part in [&uses.vault_names, &uses.tools, &uses.hosts] {
        hash.update(part.join("\n").as_bytes());
        hash.update([0]);
    }
    hash.update(file::code(source).as_bytes());
    let digest: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("{PREFIX}{digest}")
}

/// Whether the owner let the check in `source` use `uses`. A check that uses nothing needs no
/// leave.
pub(crate) fn granted(vault: &Vault, uses: &Uses, source: &str) -> Result<bool, String> {
    Ok(uses.is_empty() || vault.get(&key(uses, source))?.is_some())
}

/// Keeps the owner's leave for the check in `source` to use `uses`.
pub(crate) fn allow(vault: &Vault, uses: &Uses, source: &str) -> Result<(), String> {
    vault.set(&key(uses, source), &uses.said(), now_ms())
}

/// Removes every leave but the ones under `kept`, as when a routine changed or was removed.
pub(crate) fn keep_only(vault: &Vault, kept: &[String]) -> Result<(), String> {
    for name in vault.names()? {
        if name.starts_with(PREFIX) && !kept.contains(&name) {
            vault.remove(&name, now_ms())?;
        }
    }
    Ok(())
}

/// The leave every routine that uses the vault or tools now has, or would need.
pub(crate) fn in_use(routines: &Routines) -> Result<Vec<String>, String> {
    let mut keys = Vec::new();
    for routine in routines.list()?.routines {
        let uses = Uses::of(&routine.meta);
        if !uses.is_empty() {
            keys.push(key(&uses, &routines.source(&routine.stem)?));
        }
    }
    Ok(keys)
}

/// What a card asking for leave names: each of `names` with the hosts it goes to. A name the
/// vault does not keep is refused, in words the model can act on.
pub(crate) fn lent(vault: &Vault, names: &[String]) -> Result<Vec<Lent>, Told> {
    names
        .iter()
        .map(|name| {
            Ok(Lent {
                name: name.clone(),
                hosts: match secrets::hosts_for(vault, name)? {
                    Some(hosts) => hosts,
                    None => return Err(secrets::missing(vault, name, None)?),
                },
            })
        })
        .collect()
}

/// What the check in `source`, with `uses` in its `meta`, may open from the vault: nothing when
/// it lists no secret, and an error that says so when the owner has not allowed it.
pub(crate) fn secrets_for(
    vault: &Arc<Vault>,
    uses: &Uses,
    source: &str,
) -> Result<Box<dyn Secrets>, String> {
    if uses.is_empty() {
        return Ok(Box::new(NoSecrets));
    }
    if !granted(vault, uses, source)? {
        return Err(format!(
            "the owner has not allowed this check to {}",
            uses.said()
        ));
    }
    if uses.vault_names.is_empty() {
        return Ok(Box::new(NoSecrets));
    }
    Ok(Box::new(VaultSecrets {
        vault: Arc::clone(vault),
        names: uses.vault_names.clone(),
    }))
}

/// What the main session needs to ask the owner on a card and keep what they allow.
pub(crate) struct Leave {
    pub(crate) vault: Arc<Vault>,
    pub(crate) asking: Arc<Asking>,
}

struct VaultSecrets {
    vault: Arc<Vault>,
    names: Vec<String>,
}

impl Secrets for VaultSecrets {
    fn open(&self, name: &str, id: Option<&str>) -> Result<Opened, String> {
        if !self.names.iter().any(|listed| listed == name) {
            return Err(format!(
                "`{name}` is not in this routine's `secrets`, which are {}",
                self.names.join(", ")
            ));
        }
        secrets::open(&self.vault, name, id)
    }
}

#[cfg(test)]
#[path = "grants.test.rs"]
mod tests;
