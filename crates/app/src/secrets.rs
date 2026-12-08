//! Secrets the owner named and gave dotori to send for them, such as an API token. Each is kept
//! in the vault under `secret:<name>`, sealed like every other secret, with the hosts it may be
//! sent to. The model learns the names and hosts, never a value.

use std::sync::Arc;

use dotori_mcp::card::Account;
use dotori_mcp::card::Accounts;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use crate::accounts::VaultAccounts;
use crate::vault::Vault;
use crate::vault::now_ms;
use crate::words::words;

const PREFIX: &str = "secret:";
const LONGEST_NAME: usize = 40;
const MOST_HOSTS: usize = 8;
const LONGEST_HOST: usize = 253;
const ANY_UNDER: &str = "*.";

#[derive(Serialize, Deserialize)]
struct Stored {
    value: Secret<String>,
    hosts: Vec<String>,
}

/// A named secret as the windows and the model see it: its name and hosts, never its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) name: String,
    pub(crate) hosts: Vec<String>,
}

/// The name a secret is kept and opened under, as the model gave it.
pub(crate) fn name_of(text: &str) -> Result<String, String> {
    let name = text.trim();
    if name.is_empty()
        || name.chars().count() > LONGEST_NAME
        || name.chars().any(|c| c.is_control() || c == '#' || c == ':')
    {
        return Err(format!(
            "`{name}` is not a secret's name: use up to {LONGEST_NAME} characters without `:` or `#`, such as `todoist`"
        ));
    }
    Ok(name.to_owned())
}

/// The hosts a secret may be sent to, lowercased, as the model gave them. `*.example.com` takes
/// every host under `example.com`.
pub(crate) fn hosts_of(given: &[String]) -> Result<Vec<String>, String> {
    if given.is_empty() || given.len() > MOST_HOSTS {
        return Err(format!(
            "give 1 to {MOST_HOSTS} hosts the secret may be sent to, such as `api.todoist.com`"
        ));
    }
    let mut hosts: Vec<String> = Vec::new();
    for host in given {
        let host = host.trim().to_ascii_lowercase();
        let bare = host.strip_prefix(ANY_UNDER).unwrap_or(&host);
        let labels: Vec<&str> = bare.split('.').collect();
        let fits = !host.is_empty()
            && host.len() <= LONGEST_HOST
            && labels.len() >= 2
            && labels.iter().all(|label| {
                !label.is_empty()
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            });
        if !fits {
            return Err(format!(
                "`{host}` is not a host: give a name such as `api.todoist.com` or `*.todoist.com`, without `https://`, a port or a path"
            ));
        }
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    Ok(hosts)
}

/// Whether the vault keeps a secret or a linked account the owner knows by `name`.
pub(crate) fn has(vault: &Vault, name: &str, login: bool) -> Result<bool, String> {
    if login {
        return Ok(crate::accounts::sites(vault)?
            .iter()
            .any(|site| site.site == name));
    }
    Ok(vault.get(&format!("{PREFIX}{name}"))?.is_some())
}

/// Keeps `value` under `name`, sent only to `hosts`, in place of a secret of that name.
pub(crate) fn keep(vault: &Vault, name: &str, value: &str, hosts: &[String]) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(String::from(
            "the owner left the value empty, so nothing was kept",
        ));
    }
    let stored = Stored {
        value: Secret::new(value.to_owned()),
        hosts: hosts.to_vec(),
    };
    let text = serde_json::to_string(&stored).map_err(|error| error.to_string())?;
    vault.set(&format!("{PREFIX}{name}"), &text, now_ms())
}

/// Keeps an id and password for the site at `host`, as a linked account the browser can log in
/// with too.
pub(crate) fn keep_login(
    vault: &Arc<Vault>,
    name: &str,
    host: &str,
    id: &str,
    password: &str,
) -> Result<(), String> {
    if host.starts_with(ANY_UNDER) {
        return Err(String::from(
            "an id and password go to one site, so give its one host without `*.`",
        ));
    }
    let (id, password) = (id.trim(), password.trim());
    if id.is_empty() || password.is_empty() {
        return Err(String::from(
            "the owner left the id or password empty, so nothing was kept",
        ));
    }
    let origin = format!("https://{host}");
    let accounts = VaultAccounts {
        vault: Arc::clone(vault),
    };
    accounts.room(&origin)?;
    let labels = &words().chat;
    accounts.keep(&Account {
        site: name.to_owned(),
        origin,
        id_label: Some(String::from(labels.login_name)),
        id: Some(id.to_owned()),
        password_label: String::from(labels.login_secret),
        password: Secret::new(password.to_owned()),
        trusted: false,
        page: None,
        kept_ms: now_ms(),
    })
}

/// Every named secret the vault keeps, by name. One that does not open here is left out.
pub(crate) fn named(vault: &Vault) -> Result<Vec<Named>, String> {
    let mut found = Vec::new();
    for kept in vault.names()? {
        let Some(name) = kept.strip_prefix(PREFIX) else {
            continue;
        };
        let Some(stored) = read(vault, &kept) else {
            continue;
        };
        found.push(Named {
            name: name.to_owned(),
            hosts: stored.hosts,
        });
    }
    Ok(found)
}

/// Removes the secret named `name`, here and on the linked PCs.
pub(crate) fn forget(vault: &Vault, name: &str) -> Result<(), String> {
    vault.remove(&format!("{PREFIX}{name}"), now_ms())
}

fn read(vault: &Vault, kept: &str) -> Option<Stored> {
    let text = vault.get(kept).ok()??;
    serde_json::from_str(text.expose()).ok()
}

#[cfg(test)]
#[path = "secrets.test.rs"]
mod tests;
