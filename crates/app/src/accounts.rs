//! The accounts the owner linked, kept in the vault and sealed like every other secret, so they
//! go to the linked PCs and their removal does too. A site may have several accounts, one per id.
//! Each is kept under `site:<origin>#<random tag>`, so nothing about the id shows in the name.
//! The model may learn which sites are linked and how many accounts each has, never an id or a
//! password. A site's name is the owner's word for it and only shows: everything that finds an
//! account goes by its origin, so the owner can rename a site without breaking a routine.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_core::clock::now_ms;
use dotori_core::lock::locked;
use dotori_core::tool::Told;
use dotori_mcp::card;
use dotori_mcp::card::Account;
use dotori_mcp::card::Accounts;
use dotori_mcp::card::Linked;
use dotori_mcp::site::site_of;
use dotori_secret::Secret;

use crate::secrets;
use crate::secrets::Named;
use crate::vault::MAX_NAME;
use crate::vault::Vault;

const PREFIX: &str = "site:";
const TAG_BYTES: usize = 8;
/// The longest name the owner can give a site, in characters.
pub(crate) const LONGEST_LABEL: usize = 40;

/// The vault as the browser keeps accounts in it.
#[derive(Debug)]
pub(crate) struct VaultAccounts {
    pub(crate) vault: Arc<Vault>,
}

impl Accounts for VaultAccounts {
    fn find(&self, origin: &str) -> Result<Vec<Account>, String> {
        Ok(kept_for(&self.vault, origin)?
            .into_iter()
            .map(|(_, account)| account)
            .collect())
    }

    fn keep(&self, account: &Account) -> Result<Linked, String> {
        let held = every(&self.vault)?;
        let linked = if held.is_empty() {
            Linked::First
        } else {
            Linked::More
        };
        let same: Vec<String> = held
            .into_iter()
            .filter(|(_, kept)| kept.origin == account.origin && kept.id == account.id)
            .map(|(name, _)| name)
            .collect();
        let name = match same.first() {
            Some(name) => name.clone(),
            None => new_name(&account.origin)?,
        };
        let account = Account {
            site: label_of(&self.vault, &account.origin)?.unwrap_or_else(|| account.site.clone()),
            kept_ms: now_ms(),
            ..account.clone()
        };
        let text = serde_json::to_string(&account).map_err(|error| error.to_string())?;
        self.vault.set(&name, &text, now_ms())?;
        for older in same.iter().skip(1) {
            self.vault.remove(older, now_ms())?;
        }
        Ok(linked)
    }

    fn room(&self, origin: &str) -> Result<(), String> {
        if PREFIX.len() + origin.len() + 1 + TAG_BYTES * 2 > MAX_NAME {
            return Err(format!(
                "the address {origin} is too long for the vault to keep an account for, so nothing was shown to the owner"
            ));
        }
        if !self.vault.has_room()? {
            return Err(String::from(
                "the vault is full, so no account can be kept; ask the owner to unlink one in the settings window first",
            ));
        }
        Ok(())
    }
}

/// A linked account as the settings window shows it: its site, origin and id, the name it is
/// kept under and whether it logs in without asking. The password never leaves the vault this way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Site {
    pub(crate) name: String,
    pub(crate) site: String,
    pub(crate) origin: String,
    pub(crate) id: Option<String>,
    pub(crate) trusted: bool,
}

/// Whether the vault keeps an account for a page of `site`, one that logs in without asking the
/// owner when `unasked`.
pub(crate) fn kept_on(vault: &Vault, site: &str, unasked: bool) -> bool {
    vault.names().is_ok_and(|names| {
        names
            .iter()
            .filter(|name| {
                origin_of(name).is_some_and(|origin| site_of(origin).as_deref() == Some(site))
            })
            .any(|name| !unasked || read(vault, name).is_some_and(|account| account.trusted))
    })
}

/// The host of `origin` as the windows show it. One that is not on HTTPS keeps its scheme, so it
/// never passes for the site of that host on HTTPS.
pub(crate) fn host(origin: &str) -> String {
    card::address(origin).to_owned()
}

/// Whether `name` is where the vault keeps an account rather than a key.
pub(crate) fn is_account(name: &str) -> bool {
    name.starts_with(PREFIX)
}

fn origin_of(name: &str) -> Option<&str> {
    let rest = name.strip_prefix(PREFIX)?;
    Some(rest.split_once('#').map_or(rest, |(origin, _)| origin))
}

fn new_name(origin: &str) -> Result<String, String> {
    let mut tag = [0_u8; TAG_BYTES];
    getrandom::fill(&mut tag).map_err(|error| format!("no random source: {error}"))?;
    let tag: String = tag.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("{PREFIX}{origin}#{tag}"))
}

fn read(vault: &Vault, name: &str) -> Option<Account> {
    let text = vault.get(name).ok()??;
    let account: Account = serde_json::from_str(text.expose()).ok()?;
    (origin_of(name) == Some(account.origin.as_str())).then_some(account)
}

fn every(vault: &Vault) -> Result<Vec<(String, Account)>, String> {
    Ok(vault
        .names()?
        .into_iter()
        .filter(|name| is_account(name))
        .filter_map(|name| {
            let account = read(vault, &name)?;
            Some((name, account))
        })
        .collect())
}

fn kept(vault: &Vault) -> Result<Vec<(String, Account)>, String> {
    let mut latest: Vec<(String, Account)> = Vec::new();
    for (name, account) in every(vault)? {
        match latest
            .iter_mut()
            .find(|(_, held)| held.origin == account.origin && held.id == account.id)
        {
            Some(held) if held.1.kept_ms < account.kept_ms => *held = (name, account),
            Some(_) => {}
            None => latest.push((name, account)),
        }
    }
    Ok(latest)
}

fn kept_for(vault: &Vault, origin: &str) -> Result<Vec<(String, Account)>, String> {
    Ok(kept(vault)?
        .into_iter()
        .filter(|(_, account)| account.origin == origin)
        .collect())
}

/// The accounts kept for the site at `host` on HTTPS, the only way a script sends a secret.
pub(crate) fn logins(vault: &Vault, host: &str) -> Result<Vec<Account>, String> {
    let origin = format!("https://{host}");
    Ok(kept(vault)?
        .into_iter()
        .map(|(_, account)| account)
        .filter(|account| account.origin == origin)
        .collect())
}

/// The hosts of the linked sites on HTTPS the owner calls `label`.
pub(crate) fn hosts_named(vault: &Vault, label: &str) -> Result<Vec<String>, String> {
    let mut hosts: Vec<String> = Vec::new();
    for site in sites(vault)? {
        let Some(host) = site.origin.strip_prefix("https://") else {
            continue;
        };
        if site.site == label && !hosts.iter().any(|held| held == host) {
            hosts.push(host.to_owned());
        }
    }
    Ok(hosts)
}

/// What the owner calls the site at `origin`, if an account of it is kept: one name for all its
/// accounts, the newest kept one's should two ever differ.
pub(crate) fn label_of(vault: &Vault, origin: &str) -> Result<Option<String>, String> {
    Ok(kept_for(vault, origin)?
        .into_iter()
        .max_by_key(|(_, account)| account.kept_ms)
        .map(|(_, account)| account.site))
}

/// The owner's name for a site as `typed`, on one line, if it is one.
pub(crate) fn label(typed: &str) -> Option<String> {
    let label = one_line(typed);
    (!label.is_empty() && label.chars().count() <= LONGEST_LABEL).then_some(label)
}

/// Every account the owner linked, by site. An account that does not open here is left out.
pub(crate) fn sites(vault: &Vault) -> Result<Vec<Site>, String> {
    let mut sites: Vec<Site> = kept(vault)?
        .into_iter()
        .map(|(name, account)| Site {
            name,
            trusted: account.trusted,
            site: account.site,
            origin: account.origin,
            id: account.id,
        })
        .collect();
    sites.sort_by(|a, b| (&a.site, &a.origin, &a.id).cmp(&(&b.site, &b.origin, &b.id)));
    Ok(sites)
}

/// Why a linked account was not changed.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Unchanged {
    /// The vault no longer keeps it.
    Gone,
    /// The site already has an account with that id.
    Taken,
    /// The site's name is empty or longer than [`LONGEST_LABEL`].
    Label,
    /// The vault refused it.
    Vault(String),
}

/// Changes the account kept under `name` to log in as `id`, with `password` unless the owner left
/// it empty, and without asking when it is `trusted`, and gives its site the name `label`, which
/// every account of the site shares. Here and on the linked PCs it stays one account: the copies
/// kept for its old id leave the vault. Trusting it leaves the site's other accounts as they were.
pub(crate) fn change(
    vault: &Vault,
    name: &str,
    label: &str,
    id: &str,
    password: &str,
    trusted: bool,
) -> Result<(), Unchanged> {
    let label = self::label(label).ok_or(Unchanged::Label)?;
    let chosen = read(vault, name).ok_or(Unchanged::Gone)?;
    let id = Some(id.trim().to_owned()).filter(|id| !id.is_empty());
    let others = kept_for(vault, &chosen.origin).map_err(Unchanged::Vault)?;
    if id != chosen.id
        && others
            .iter()
            .any(|(other, account)| other != name && account.id == id)
    {
        return Err(Unchanged::Taken);
    }
    let password = password.trim();
    let account = Account {
        site: label.clone(),
        id: id.clone(),
        password: if password.is_empty() {
            chosen.password.clone()
        } else {
            Secret::new(password.to_owned())
        },
        trusted,
        kept_ms: now_ms(),
        ..chosen.clone()
    };
    let text = serde_json::to_string(&account).map_err(|error| error.to_string());
    let text = text.map_err(Unchanged::Vault)?;
    vault.set(name, &text, now_ms()).map_err(Unchanged::Vault)?;
    for (copy, kept) in every(vault).map_err(Unchanged::Vault)? {
        if copy == name || kept.origin != chosen.origin {
            continue;
        }
        if kept.id == chosen.id {
            vault.remove(&copy, now_ms()).map_err(Unchanged::Vault)?;
        } else if kept.site != label {
            let kept = Account {
                site: label.clone(),
                ..kept
            };
            let text = serde_json::to_string(&kept).map_err(|error| error.to_string());
            vault
                .set(&copy, &text.map_err(Unchanged::Vault)?, now_ms())
                .map_err(Unchanged::Vault)?;
        }
    }
    Ok(())
}

/// Unlinks the account kept under `name`: it leaves the vault here and on the linked PCs.
pub(crate) fn forget(vault: &Vault, name: &str) -> Result<(), String> {
    if !is_account(name) {
        return Err(format!("{name} is not a linked account"));
    }
    let chosen = read(vault, name);
    vault.remove(name, now_ms())?;
    let Some(chosen) = chosen else {
        return Ok(());
    };
    for (copy, account) in every(vault)? {
        if account.origin == chosen.origin && account.id == chosen.id {
            vault.remove(&copy, now_ms())?;
        }
    }
    Ok(())
}

/// What the main session is told about the vault: the linked sites and the named secrets, kept
/// until the vault changes.
pub(crate) struct VaultListing {
    vault: Arc<Vault>,
    shown: Mutex<Option<(i64, Option<Told>)>>,
}

impl VaultListing {
    pub(crate) fn new(vault: Arc<Vault>) -> Self {
        Self {
            vault,
            shown: Mutex::new(None),
        }
    }

    /// The sites the owner linked, by name and origin, with the id of each account, and the
    /// named secrets with their hosts.
    pub(crate) fn listed(&self) -> Told {
        match self.told() {
            Ok(Some(told)) => told,
            Ok(None) => Told::happened("The vault keeps no linked site and no named secret.")
                .next("The owner gives a secret on a card from ask_owner_to_add."),
            Err(error) => Told::happened(format!("The vault cannot be read: {error}")),
        }
    }

    fn told(&self) -> Result<Option<Told>, String> {
        let changes = self.vault.changes()?;
        let mut shown = locked(&self.shown);
        if let Some((at, text)) = shown.as_ref()
            && *at == changes
        {
            return Ok(text.clone());
        }
        let text = told(&sites(&self.vault)?, &secrets::named(&self.vault)?);
        *shown = Some((changes, text.clone()));
        Ok(text)
    }
}

fn told(sites: &[Site], named: &[Named]) -> Option<Told> {
    let mut listed = Vec::new();
    let mut next = Vec::new();
    if let Some(sites) = told_sites(sites) {
        listed.push(sites);
        next.push(
            "On a page of a linked site's origin, log in with fill_login, naming an `account` \
             when the owner said which; otherwise the owner picks one.",
        );
    }
    if !named.is_empty() {
        let lines: Vec<String> = named
            .iter()
            .map(|named| {
                format!(
                    "- {}: {} ({}{})",
                    one_line(&named.name),
                    if named.hosts.is_empty() {
                        String::from("no host")
                    } else {
                        named.hosts.join(", ")
                    },
                    named.id.as_deref().map_or_else(
                        || String::from("no id"),
                        |id| format!("id {}", one_line(id))
                    ),
                    if named.commands { ", for commands" } else { "" }
                )
            })
            .collect();
        listed.push(format!(
            "Secrets the owner gave by name, with the hosts each is for and the id of the account \
             it signs in to. dotori never shows their values, and sends them only there.\n{}",
            lines.join("\n")
        ));
        next.push(
            "A routine's check or a script connector opens a secret with `vault(name)`, whose \
             `.id` is the account's id.",
        );
        if named.iter().any(|named| named.commands) {
            next.push("run_shell gives a command one marked `for commands`, through its `vault`.");
        }
        if named.iter().any(|named| named.id.is_none()) {
            next.push(
                "When what you make needs the account's id and the secret has none, never ask for \
                 it in the chat: the owner adds the id alone to that secret in the vault of the \
                 settings, or gives both on a card from ask_owner_to_add with `login` and the \
                 same `name` and `hosts`.",
            );
        }
    }
    (!listed.is_empty()).then(|| Told::happened(listed.join("\n\n")).next(next.join(" ")))
}

fn told_sites(sites: &[Site]) -> Option<String> {
    if sites.is_empty() {
        return None;
    }
    let mut listed: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for site in sites {
        listed
            .entry((host(&site.origin), one_line(&site.site)))
            .or_default()
            .push(
                site.id
                    .as_deref()
                    .map_or_else(|| String::from("(no id)"), one_line),
            );
    }
    let lines: Vec<String> = listed
        .iter()
        .map(|((host, site), ids)| format!("- {host} ({site}): {}", ids.join(", ")))
        .collect();
    Some(format!(
        "Sites the owner linked, by host, with the owner's name for each and the id of each \
         account. A routine's check or a script connector opens a site's login by its host, \
         as `vault(host)`, whose `.id` is the account's id, but one at \
         http:// only fill_login fills in.\n{}",
        lines.join("\n")
    ))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "accounts.test.rs"]
mod tests;
