//! Keeps the vault's secrets out of skills. A skill is read back to the model and goes to every
//! PC, so a password, key or token that stands in one of its files is a leak. A skill says "log
//! in with the vault account" and leaves the value where it is.

use dotori_mcp::card::Account;
use dotori_mcp::oauth::Credential;
use dotori_mcp::skills::Entry;
use dotori_mcp::skills::Refusal;
use dotori_mcp::skills::Trouble;
use dotori_secret::Secret;

use crate::accounts;
use crate::secrets;
use crate::vault::Vault;

const SHORTEST: usize = 6;
const ANYWHERE: usize = 8;

/// What a secret that was found is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Password,
    Key,
    Login,
}

impl Kind {
    fn said(self) -> &'static str {
        match self {
            Self::Password => "the password of a site account",
            Self::Key => "an API key or token",
            Self::Login => "the login of a connector",
        }
    }
}

fn kept(vault: &Vault) -> Result<Vec<(Kind, Secret<String>)>, String> {
    let mut found = Vec::new();
    for name in vault.names()? {
        if crate::grants::is_grant(&name) {
            continue;
        }
        let Some(value) = vault.get(&name)? else {
            continue;
        };
        if accounts::is_account(&name) {
            if let Ok(account) = serde_json::from_str::<Account>(value.expose()) {
                found.push((Kind::Password, account.password));
            }
        } else if let Some(named) = secrets::value_of(&name, &value) {
            found.push((Kind::Key, named));
        } else if let Some(login) = Credential::read(value.expose()) {
            found.push((Kind::Login, login.access_token));
            found.extend(login.refresh_token.map(|token| (Kind::Login, token)));
            found.extend(login.client_secret.map(|secret| (Kind::Login, secret)));
        } else {
            found.push((Kind::Key, value));
        }
    }
    Ok(found)
}

fn holds(text: &str, value: &str) -> bool {
    let value = value.trim();
    let length = value.chars().count();
    if length < SHORTEST {
        return false;
    }
    if length >= ANYWHERE {
        return text.contains(value);
    }
    text.match_indices(value).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + value.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Refuses `text` when it holds a secret the vault keeps, for files such as script connectors
/// that are read by the model and replicated to other PCs.
pub(crate) fn check_source(vault: &Vault, label: &str, text: &str) -> Result<(), String> {
    let stored = kept(vault)
        .map_err(|error| format!("the vault cannot be read, so nothing was saved: {error}"))?;
    for (kind, value) in &stored {
        if holds(text, value.expose()) {
            return Err(format!(
                "`{label}` holds {} from the vault; read it with `vault(name)` instead of putting \
                 the value in code",
                kind.said()
            ));
        }
    }
    Ok(())
}

/// The secrets the vault keeps, read once, so files can be checked against them while a lock is
/// held without waiting for the vault.
pub(crate) struct Secrets(Vec<(Kind, Secret<String>)>);

/// Reads the vault's secrets. A vault that cannot be read refuses, since then nothing says the
/// files are clean.
pub(crate) fn read(vault: &Vault) -> Result<Secrets, Refusal> {
    kept(vault).map(Secrets).map_err(|error| {
        Refusal::new(
            Trouble::Other,
            format!("the vault cannot be read, so nothing was saved: {error}"),
        )
    })
}

/// Refuses `files` as [`check_against`] does, with the vault read now.
pub(crate) fn check(vault: &Vault, files: &[Entry]) -> Result<(), Refusal> {
    check_against(&read(vault)?, files)
}

/// Refuses `files` when any of them holds one of `secrets`, and says which file and which kind
/// of secret, never the value.
pub(crate) fn check_against(secrets: &Secrets, files: &[Entry]) -> Result<(), Refusal> {
    for entry in files {
        for (kind, value) in &secrets.0 {
            if holds(&entry.text, value.expose()) {
                return Err(Refusal::new(
                    Trouble::Secret,
                    format!(
                        "`{}` holds {} from the vault. A skill must never hold a secret or \
                         personal data: write \"log in with the vault account\" and leave the \
                         value out.",
                        entry.path,
                        kind.said()
                    ),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "skill_secrets.test.rs"]
mod tests;
