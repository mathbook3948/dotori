//! Adding a connector, from the settings window's form or from a card in the conversation, and
//! changing one the owner kept. Its token, client secret and login go to the vault, and the
//! connector to the settings, where the daemon picks it up.

use std::net::IpAddr;
use std::path::Path;

use dotori_core::clock::now_ms;
use dotori_mcp::fetch::Url;
use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_secret::Secret;

use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::vault::Vault;

/// A connector the owner is adding, with what it signs in with.
pub(crate) struct Draft {
    pub(crate) server: RelaySettings,
    pub(crate) token: Option<Secret<String>>,
    pub(crate) client_secret: Option<Secret<String>>,
}

impl Draft {
    /// Whether it signs in through the browser before it is kept: a server with an address and
    /// no token.
    pub(crate) fn signs_in(&self) -> bool {
        self.token.is_none() && !self.server.addresses().is_empty()
    }

    /// The OAuth client the owner registered for it, if they gave one.
    pub(crate) fn client(&self) -> Option<oauth::OwnClient> {
        Some(oauth::OwnClient {
            id: self.server.client_id.clone()?,
            secret: self.client_secret.clone(),
        })
    }
}

/// Why a connector was not kept.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The settings already have a connector of that name.
    Taken,
    /// The settings no longer have the connector being changed.
    Gone,
    /// The vault refused what it signs in with.
    Vault(String),
    /// The settings could not be read or written.
    Settings(String),
}

impl From<String> for Refused {
    fn from(error: String) -> Self {
        Self::Settings(error)
    }
}

/// Whether `name` can name a connector: what prefixes its tools.
pub(crate) fn name_fits(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

/// Whether `name` can name a script connector: valid connector name without `__`.
pub(crate) fn script_name_fits(name: &str) -> bool {
    name_fits(name) && !name.contains("__")
}

/// Whether `name` collides with any MCP connector or expanded part server name in `connectors`.
pub(crate) fn taken_by_mcp(connectors: &[RelaySettings], name: &str) -> bool {
    connectors.iter().any(|server| {
        server.name == name
            || server
                .servers()
                .iter()
                .any(|(expanded, _)| expanded == name)
    })
}

fn taken_by_script_beside(settings: &Path, name: &str) -> bool {
    settings
        .parent()
        .is_some_and(|data| data.join("connectors").join(format!("{name}.js")).is_file())
}

/// Whether `address` can be a connector's server.
pub(crate) fn address_fits(address: &str) -> bool {
    address.starts_with("http://") || address.starts_with("https://")
}

/// Whether the model may offer `address` on a card: a server on the web over https, or one on
/// this PC over http, so a token the owner types never crosses the network in the clear.
pub(crate) fn card_address_fits(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    match url.scheme() {
        "https" => true,
        "http" => host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()),
        _ => false,
    }
}

/// Whether the settings at `settings` or the sibling script connectors folder already have `name`.
pub(crate) fn taken(settings: &Path, name: &str) -> Result<bool, String> {
    Ok(
        taken_by_mcp(&Settings::load(settings)?.mcp, name)
            || taken_by_script_beside(settings, name),
    )
}

/// Whether `server` or any of its expanded sub-server names collides with a script connector.
pub(crate) fn conflicts_with_script(settings: &Path, server: &RelaySettings) -> bool {
    taken_by_script_beside(settings, &server.name)
        || server
            .servers()
            .iter()
            .any(|(expanded, _)| taken_by_script_beside(settings, expanded))
}

/// Outcome of removing an external MCP connector from `settings` and clearing its vault entries.
pub(crate) struct Removed {
    pub(crate) connectors: Vec<RelaySettings>,
    pub(crate) gone: RelaySettings,
    pub(crate) vault_error: Option<String>,
}

/// Removes the external MCP connector named `name` from `settings` and attempts to clear every
/// vault entry belonging to it without short-circuiting on the first vault error.
pub(crate) fn remove(settings: &Path, vault: &Vault, name: &str) -> Result<Removed, Refused> {
    let (connectors, gone) = rewrite(settings, |connectors| {
        let Some(at) = connectors.iter().position(|server| server.name == name) else {
            return Err(Refused::Gone);
        };
        let gone = connectors.remove(at);
        Ok((connectors.clone(), gone))
    })?;
    let mut vault_error = None;
    for kept in gone.vault_names() {
        if let Err(error) = vault.remove(kept, now_ms())
            && vault_error.is_none()
        {
            vault_error = Some(error);
        }
    }
    Ok(Removed {
        connectors,
        gone,
        vault_error,
    })
}

/// A fresh vault name for something the connector `name` signs in with.
pub(crate) fn vault_name(name: &str) -> Result<String, String> {
    let mut tag = [0_u8; 8];
    getrandom::fill(&mut tag).map_err(|error| format!("no random source: {error}"))?;
    let tag: String = tag.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("connector:{name}#{tag}"))
}

/// Keeps `draft` in the settings at `settings`, signed in with `login`, and gives every
/// connector the settings then hold. Nothing stays in the vault when it is refused.
pub(crate) fn keep(
    settings: &Path,
    vault: &Vault,
    draft: Draft,
    login: Option<Credential>,
) -> Result<Vec<RelaySettings>, Refused> {
    let Draft {
        mut server,
        token,
        client_secret,
    } = draft;
    let fresh = Settings::load(settings).map_err(Refused::Settings)?;
    if taken_by_mcp(&fresh.mcp, &server.name) || conflicts_with_script(settings, &server) {
        return Err(Refused::Taken);
    }
    let mut stored: Vec<String> = Vec::new();
    let mut store = |text: Option<Secret<String>>| -> Result<Option<String>, Refused> {
        let Some(text) = text else {
            return Ok(None);
        };
        let name = vault_name(&server.name).map_err(Refused::Settings)?;
        vault
            .set(&name, text.expose(), now_ms())
            .map_err(Refused::Vault)?;
        stored.push(name.clone());
        Ok(Some(name))
    };
    let kept = store(token).and_then(|token_name| {
        Ok((
            token_name,
            store(client_secret)?,
            store(login.map(|login| Secret::new(login.text())))?,
        ))
    });
    let saved = kept.and_then(|(token_name, client_secret_name, login)| {
        server.token_name = token_name;
        server.client_secret_name = client_secret_name;
        server.login = login;
        rewrite(settings, |connectors| {
            if taken_by_mcp(connectors, &server.name) || conflicts_with_script(settings, &server) {
                return Err(Refused::Taken);
            }
            connectors.push(server);
            Ok(connectors.clone())
        })
    });
    if saved.is_err() {
        for name in &stored {
            let _ = vault.remove(name, now_ms());
        }
    }
    saved
}

/// Whether `changed` still reaches what the kept connector `was` reached: the same origin, or
/// the same program with the same arguments, since a runner such as `npx` starts whatever they
/// name. Only then does what `was` kept go on to it, since a token or a client secret
/// is the owner's for the place it was given to, not for wherever the connector moves.
pub(crate) fn same_place(was: &RelaySettings, changed: &RelaySettings) -> bool {
    if !was.parts.is_empty() {
        return true;
    }
    let origin = |url: Option<&str>| {
        url.and_then(|url| Url::parse(url).ok())
            .map(|url| url.origin().ascii_serialization())
    };
    was.command == changed.command
        && (was.command.is_none() || was.args == changed.args)
        && origin(was.url.as_deref()) == origin(changed.url.as_deref())
}

/// Whether the kept connector `was` must sign in through the browser again before `draft`
/// replaces it: it has no token to go on with, and the owner moved it to other addresses or gave
/// it another client, which its login was not for.
pub(crate) fn signs_in_again(was: &RelaySettings, draft: &Draft) -> bool {
    let addresses = draft.server.addresses();
    let token =
        draft.token.is_some() || (was.token_name.is_some() && same_place(was, &draft.server));
    !token
        && !addresses.is_empty()
        && (was.addresses() != addresses
            || was.client_id != draft.server.client_id
            || draft.client_secret.is_some())
}

/// Replaces the connector named `was` in the settings at `settings` with `draft`, and gives every
/// connector the settings then hold. What the owner typed anew goes to the vault under fresh
/// names; what they left empty stays as it was kept while it reaches the same place, and is
/// dropped once it moves. When it signs in again, `login` is the new
/// login, and the old one is dropped. What the old connector kept and the new one no longer
/// uses leaves the vault once the settings hold the new one, and nothing new stays in the vault
/// when it is refused.
pub(crate) fn change(
    settings: &Path,
    vault: &Vault,
    was: &str,
    draft: Draft,
    login: Option<Credential>,
) -> Result<Vec<RelaySettings>, Refused> {
    let fresh = Settings::load(settings).map_err(Refused::Settings)?;
    let at = fresh
        .mcp
        .iter()
        .position(|kept| kept.name == was)
        .ok_or(Refused::Gone)?;
    if draft.server.name != was
        && (taken_by_mcp(&fresh.mcp, &draft.server.name)
            || conflicts_with_script(settings, &draft.server))
    {
        return Err(Refused::Taken);
    }
    let old = fresh.mcp[at].clone();
    let again = signs_in_again(&old, &draft);
    let Draft {
        server: changed,
        token,
        client_secret,
    } = draft;
    let stays = same_place(&old, &changed);
    let keeps_login = stays
        && token.is_none()
        && client_secret.is_none()
        && old.addresses() == changed.addresses()
        && old.client_id == changed.client_id;
    let same_client = stays && changed.client_id.is_some() && changed.client_id == old.client_id;
    let mut stored: Vec<String> = Vec::new();
    let mut store = |text: Option<Secret<String>>| -> Result<Option<String>, Refused> {
        let Some(text) = text else {
            return Ok(None);
        };
        let name = vault_name(&changed.name).map_err(Refused::Settings)?;
        vault
            .set(&name, text.expose(), now_ms())
            .map_err(Refused::Vault)?;
        stored.push(name.clone());
        Ok(Some(name))
    };
    let kept = store(token).and_then(|token_name| {
        Ok((
            token_name,
            store(client_secret)?,
            store(
                login
                    .filter(|_| again)
                    .map(|login| Secret::new(login.text())),
            )?,
        ))
    });
    let server = kept.map(|(token_name, client_secret_name, login)| RelaySettings {
        name: changed.name.clone(),
        url: changed.url.clone(),
        command: changed.command.clone(),
        args: changed.args.clone(),
        ask: changed.ask,
        client_id: changed.client_id.clone(),
        token_name: token_name.or_else(|| stays.then(|| old.token_name.clone()).flatten()),
        client_secret_name: client_secret_name.or_else(|| {
            same_client
                .then(|| old.client_secret_name.clone())
                .flatten()
        }),
        login: if again {
            login
        } else {
            keeps_login.then(|| old.login.clone()).flatten()
        },
        ..old.clone()
    });
    let saved = server.and_then(|server| {
        let used: Vec<String> = server.vault_names().map(str::to_owned).collect();
        rewrite(settings, |connectors: &mut Vec<RelaySettings>| {
            let at = connectors
                .iter()
                .position(|kept| kept.name == was)
                .ok_or(Refused::Gone)?;
            if server.name != was
                && (taken_by_mcp(connectors, &server.name)
                    || conflicts_with_script(settings, &server))
            {
                return Err(Refused::Taken);
            }
            connectors[at] = server;
            Ok(connectors.clone())
        })
        .map(|connectors| (connectors, used))
    });
    let (connectors, used) = match saved {
        Ok(saved) => saved,
        Err(refused) => {
            for name in &stored {
                let _ = vault.remove(name, now_ms());
            }
            return Err(refused);
        }
    };
    for name in old
        .vault_names()
        .filter(|name| !used.iter().any(|used| used == name))
    {
        if let Err(error) = vault.remove(name, now_ms()) {
            eprintln!("dotori: {name} stays in the vault though nothing uses it: {error}");
        }
    }
    Ok(connectors)
}

/// Keeps `credential` as the login of the kept connector `name`, with the `client` the owner gave
/// for it, and gives every connector the settings then hold. What it signed in with before leaves
/// the vault, and nothing new stays there when this fails.
pub(crate) fn signed_in(
    settings: &Path,
    vault: &Vault,
    name: &str,
    client: Option<oauth::OwnClient>,
    credential: &Credential,
) -> Result<Vec<RelaySettings>, String> {
    let kept = vault_name(name)?;
    vault.set(&kept, &credential.text(), now_ms())?;
    let mut stored = vec![kept.clone()];
    let saved = client
        .as_ref()
        .and_then(|client| client.secret.as_ref())
        .map(|secret| {
            let named = vault_name(name)?;
            vault.set(&named, secret.expose(), now_ms())?;
            stored.push(named.clone());
            Ok(named)
        })
        .transpose()
        .and_then(|secret: Option<String>| {
            rewrite(settings, |connectors| {
                let Some(server) = connectors.iter_mut().find(|server| server.name == name) else {
                    return Err(String::from("the connector was removed meanwhile"));
                };
                let mut earlier = vec![server.login.replace(kept)];
                if let Some(client) = client {
                    server.client_id = Some(client.id);
                    earlier.push(std::mem::replace(&mut server.client_secret_name, secret));
                }
                Ok((connectors.clone(), earlier))
            })
        });
    let (saved, unused) = match saved {
        Ok((connectors, earlier)) => (Ok(connectors), earlier.into_iter().flatten().collect()),
        Err(error) => (Err(error), stored),
    };
    for name in &unused {
        let _ = vault.remove(name, now_ms());
    }
    saved
}

/// Changes the connectors of the settings at `settings` as `change` says, in one write that keeps
/// every other writer out, so a connector another process or PC kept meanwhile stays. Nothing
/// changes when `change` refuses.
pub(crate) fn rewrite<T, E: From<String>>(
    settings: &Path,
    change: impl FnOnce(&mut Vec<RelaySettings>) -> Result<T, E>,
) -> Result<T, E> {
    Settings::change_part(settings, "mcp", |settings| {
        let before = settings.mcp.clone();
        let done = change(&mut settings.mcp);
        if done.is_err() {
            settings.mcp = before;
        }
        done
    })?
}

#[cfg(test)]
#[path = "connector_add.test.rs"]
mod tests;
