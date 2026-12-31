//! Secrets the owner named and gave dotori to send for them, such as an API token. Each is kept
//! in the vault under `secret:<name>`, sealed like every other secret, with the hosts it may be
//! sent to. The model learns the names and hosts, never a value.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;

use dotori_connectors::tool::basic::Lends;
use dotori_connectors::tool::basic::Lent;
use dotori_core::clock::now_ms;
use dotori_core::tool::Told;
use dotori_mcp::card::Account;
use dotori_mcp::card::Accounts;
use dotori_mcp::card::starts_trusted;
use dotori_mcp::routine::Opened;
use dotori_secret::Secret;
use serde::Deserialize;
use serde::Serialize;

use crate::accounts::VaultAccounts;
use crate::vault::Vault;
use crate::words::words;

const PREFIX: &str = "secret:";
const LONGEST_NAME: usize = 40;
const MOST_HOSTS: usize = 8;
const LONGEST_HOST: usize = 253;
const ASK_FOR_COMMANDS: &str =
    "The owner gives it for commands on a card from ask_owner_to_add with `commands`.";

#[derive(Serialize, Deserialize)]
struct Stored {
    value: Secret<String>,
    hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    commands: bool,
}

/// A named secret as the windows and the model see it: its name, its hosts, the id of the
/// account it signs in to and whether the owner gave it for commands too, never its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) name: String,
    pub(crate) hosts: Vec<String>,
    pub(crate) id: Option<String>,
    pub(crate) commands: bool,
}

/// What the owner said of a named secret besides its value: the hosts it is for, the id of its
/// account, where `None` keeps the one it had, and whether commands may use it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Terms<'a> {
    pub(crate) hosts: &'a [String],
    pub(crate) id: Option<&'a str>,
    pub(crate) commands: bool,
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

/// The hosts a secret is for, lowercased, as the model or the owner gave them. Each is one exact
/// name or IP address the card shows the owner, so no pattern can stretch to a host the owner did
/// not read. Only a secret for `commands` may name none, as one for a program on the PC itself.
pub(crate) fn hosts_of(given: &[String], commands: bool) -> Result<Vec<String>, String> {
    if (given.is_empty() && !commands) || given.len() > MOST_HOSTS {
        return Err(format!(
            "give 1 to {MOST_HOSTS} hosts the secret may be sent to, such as `api.todoist.com`"
        ));
    }
    let mut hosts: Vec<String> = Vec::new();
    for host in given {
        let host = host.trim().to_ascii_lowercase();
        let host = match host.parse::<IpAddr>() {
            Ok(address) if commands || !address.is_loopback() => address.to_string(),
            Err(_) if named_host(&host) && (commands || host != "localhost") => host,
            _ => {
                return Err(format!(
                    "`{host}` is not a host: give one exact name or IP address such as `api.todoist.com`, without `https://`, `*.`, a port or a path"
                ));
            }
        };
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    Ok(hosts)
}

fn named_host(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    host.len() <= LONGEST_HOST
        && labels.iter().all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        && labels
            .last()
            .is_some_and(|top| !top.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The hosts of the secret the vault keeps under `name`, if it keeps one.
pub(crate) fn replaced(vault: &Vault, name: &str) -> Result<Option<Vec<String>>, String> {
    let Some(text) = vault.get(&format!("{PREFIX}{name}"))? else {
        return Ok(None);
    };
    Ok(Some(
        serde_json::from_str::<Stored>(text.expose())
            .map(|stored| stored.hosts)
            .unwrap_or_default(),
    ))
}

/// The value itself of the named secret the vault keeps as `text` under `name`. `None` when
/// `name` is not a named secret's or `text` does not read as one.
pub(crate) fn value_of(name: &str, text: &Secret<String>) -> Option<Secret<String>> {
    name.strip_prefix(PREFIX)?;
    serde_json::from_str::<Stored>(text.expose())
        .ok()
        .map(|stored| stored.value)
}

fn typed_id(id: &str) -> Option<String> {
    let id = id.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

/// Keeps `value` under `name` on `terms`, in place of a secret of that name.
pub(crate) fn keep(vault: &Vault, name: &str, value: &str, terms: Terms<'_>) -> Result<(), String> {
    let kept = format!("{PREFIX}{name}");
    let value = value.trim();
    if value.is_empty() {
        return Err(String::from(
            "the owner left the value empty, so nothing was kept",
        ));
    }
    let stored = Stored {
        value: Secret::new(value.to_owned()),
        hosts: terms.hosts.to_vec(),
        id: match terms.id {
            Some(id) => typed_id(id),
            None => read(vault, &kept).and_then(|old| old.id),
        },
        commands: terms.commands,
    };
    let text = serde_json::to_string(&stored).map_err(|error| error.to_string())?;
    vault.set(&kept, &text, now_ms())
}

/// Keeps an id and password under `name`, where neither may be empty, in place of a secret of
/// that name.
pub(crate) fn keep_pair(
    vault: &Vault,
    name: &str,
    id: &str,
    password: &str,
    terms: Terms<'_>,
) -> Result<(), String> {
    let (id, password) = both(id, password)?;
    keep(
        vault,
        name,
        password,
        Terms {
            id: Some(id),
            ..terms
        },
    )
}

fn both<'a>(id: &'a str, password: &'a str) -> Result<(&'a str, &'a str), String> {
    let (id, password) = (id.trim(), password.trim());
    if id.is_empty() || password.is_empty() {
        return Err(String::from(
            "the owner left the id or password empty, so nothing was kept",
        ));
    }
    Ok((id, password))
}

/// Keeps an id and password for the site at `host`, as a linked account the browser can log in
/// with too. A new site is called `name`; a site already linked keeps the name the owner knows.
pub(crate) fn keep_login(
    vault: &Arc<Vault>,
    name: &str,
    host: &str,
    id: &str,
    password: &str,
) -> Result<(), String> {
    let (id, password) = both(id, password)?;
    let origin = format!("https://{host}");
    let accounts = VaultAccounts {
        vault: Arc::clone(vault),
    };
    accounts.room(&origin)?;
    let trusted = starts_trusted(Some(id), &accounts.find(&origin)?);
    let labels = &words().chat;
    accounts.keep(&Account {
        site: name.to_owned(),
        origin,
        id_label: Some(String::from(labels.login_name)),
        id: Some(id.to_owned()),
        password_label: String::from(labels.login_secret),
        password: Secret::new(password.to_owned()),
        trusted,
        page: None,
        kept_ms: now_ms(),
    })?;
    Ok(())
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
            id: stored.id,
            commands: stored.commands,
        });
    }
    Ok(found)
}

/// What a routine's check or a script connector opens as `vault(name)`: a named secret, or the account of the linked
/// site at the host `name`, picked by `id` when there are several.
pub(crate) fn open(vault: &Vault, name: &str, id: Option<&str>) -> Result<Opened, String> {
    if let Some(stored) = read(vault, &format!("{PREFIX}{name}")) {
        return Ok(Opened {
            id: stored.id,
            value: stored.value,
            hosts: stored.hosts,
        });
    }
    let accounts = crate::accounts::logins(vault, name)?;
    let picked: Vec<&Account> = accounts
        .iter()
        .filter(|account| id.is_none_or(|id| account.id.as_deref() == Some(id)))
        .collect();
    match picked.as_slice() {
        [account] => Ok(Opened {
            id: account.id.clone(),
            value: account.password.clone(),
            hosts: vec![crate::accounts::host(&account.origin)],
        }),
        [] => Err(missing(vault, name, id.map(|id| format!(" for {id}")).as_deref())?.text()),
        several => Err(Told::happened(format!(
            "the vault keeps {} accounts for {name}",
            several.len()
        ))
        .next(format!(
            "Pick one with vault('{name}', id), one of {}.",
            several
                .iter()
                .filter_map(|account| account.id.as_deref())
                .collect::<Vec<_>>()
                .join(", ")
        ))
        .text()),
    }
}

/// Why the vault opens nothing for `name`, in words the model can act on: a linked site opens by
/// its host, never by the name the owner gave it.
pub(crate) fn missing(vault: &Vault, name: &str, account: Option<&str>) -> Result<Told, String> {
    let happened = format!(
        "the vault keeps nothing named {name}{}",
        account.unwrap_or_default()
    );
    let hosts = crate::accounts::hosts_named(vault, name)?;
    let next = if hosts.is_empty() {
        String::from("Ask the owner to give it with ask_owner_to_add, or to link the site.")
    } else {
        let opens: Vec<String> = hosts
            .iter()
            .map(|host| format!("vault('{host}')"))
            .collect();
        format!(
            "{name} is the owner's name for a linked site, which opens by its host: use {} in the code and list that host in `secrets`.",
            opens.join(" or ")
        )
    };
    Ok(Told::happened(happened).next(next))
}

/// The hosts what the vault keeps under `name` goes to, if it keeps anything: a named secret's
/// hosts, or the host `name` when a site there is linked.
pub(crate) fn hosts_for(vault: &Vault, name: &str) -> Result<Option<Vec<String>>, String> {
    if let Some(hosts) = replaced(vault, name)? {
        return Ok(Some(hosts));
    }
    let linked = !crate::accounts::logins(vault, name)?.is_empty();
    Ok(linked.then(|| vec![name.to_owned()]))
}

/// Sends the secret named `name` only to `hosts` from now on, and keeps `value` in place of its
/// value unless the owner left it empty. `id` replaces the account's id, an empty one removes it,
/// and without one it stays. A value left empty goes only to hosts it already went
/// to: one the owner gave for some hosts is never sent to another unless they give it again.
pub(crate) fn change(
    vault: &Vault,
    name: &str,
    value: &str,
    hosts: &[String],
    id: Option<&str>,
) -> Result<(), String> {
    let kept = format!("{PREFIX}{name}");
    let Some(stored) = read(vault, &kept) else {
        return Err(format!("the vault keeps no secret named `{name}`"));
    };
    let value = value.trim();
    let hosts = hosts_of(hosts, stored.commands)?;
    if value.is_empty() && !widens_none(&stored.hosts, &hosts) {
        return Err(format!(
            "the secret `{name}` would go to hosts it was not given for, so its value is needed again"
        ));
    }
    let stored = Stored {
        value: if value.is_empty() {
            stored.value
        } else {
            Secret::new(value.to_owned())
        },
        hosts,
        id: match id {
            Some(id) => typed_id(id),
            None => stored.id,
        },
        commands: stored.commands,
    };
    let text = serde_json::to_string(&stored).map_err(|error| error.to_string())?;
    vault.set(&kept, &text, now_ms())
}

/// The secret named `name` as a command gets it: only one the owner gave for commands, since the
/// others were promised to go to their hosts alone.
pub(crate) fn lend(vault: &Vault, name: &str) -> Result<Lent, Told> {
    let Some(stored) = read(vault, &format!("{PREFIX}{name}")) else {
        return Err(
            Told::happened(format!("the vault keeps no secret named {name}"))
                .next(ASK_FOR_COMMANDS),
        );
    };
    if !stored.commands {
        return Err(Told::happened(format!(
            "the owner gave {name} to be sent only to {}, not for commands",
            stored.hosts.join(", ")
        ))
        .next(ASK_FOR_COMMANDS));
    }
    Ok(Lent {
        id: stored.id,
        value: stored.value,
        hosts: stored.hosts,
    })
}

/// Whether the owner gave the secret named `name` for commands too.
pub(crate) fn for_commands(vault: &Vault, name: &str) -> bool {
    read(vault, &format!("{PREFIX}{name}")).is_some_and(|stored| stored.commands)
}

/// Lends commands on this PC what the owner gave for them.
pub(crate) struct ForCommands(pub(crate) Arc<Vault>);

impl fmt::Debug for ForCommands {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ForCommands")
    }
}

impl Lends for ForCommands {
    fn lend(&self, name: &str) -> Result<Lent, Told> {
        lend(&self.0, name)
    }
}

/// Whether every host of `to` is one of `from`, so a secret kept for `from` may go to `to`.
pub(crate) fn widens_none(from: &[String], to: &[String]) -> bool {
    to.iter().all(|host| from.contains(host))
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
