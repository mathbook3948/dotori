//! Adding a connector, from the settings window's form or from a card in the conversation. Its
//! token, client secret and login go to the vault, and the connector to the settings, where the
//! daemon picks it up.

use std::net::IpAddr;
use std::path::Path;

use dotori_mcp::fetch::Url;
use dotori_mcp::oauth;
use dotori_mcp::oauth::Credential;
use dotori_secret::Secret;

use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::vault::Vault;
use crate::vault::now_ms;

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
    /// The vault refused what it signs in with.
    Vault(String),
    /// The settings could not be read or written.
    Settings(String),
}

/// Whether `name` can name a connector: what prefixes its tools.
pub(crate) fn name_fits(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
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

/// Whether the settings at `settings` have a connector named `name`.
pub(crate) fn taken(settings: &Path, name: &str) -> Result<bool, String> {
    Ok(Settings::load(settings)?
        .mcp
        .iter()
        .any(|server| server.name == name))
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
    let mut fresh = Settings::load(settings).map_err(Refused::Settings)?;
    if fresh.mcp.iter().any(|kept| kept.name == server.name) {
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
        fresh.mcp.push(server);
        save(settings, &fresh.mcp).map_err(Refused::Settings)
    });
    if let Err(refused) = saved {
        for name in &stored {
            let _ = vault.remove(name, now_ms());
        }
        return Err(refused);
    }
    Ok(fresh.mcp)
}

/// Writes `connectors` as every connector of the settings at `settings`.
pub(crate) fn save(settings: &Path, connectors: &[RelaySettings]) -> Result<(), String> {
    Settings {
        mcp: connectors.to_vec(),
        ..Settings::default()
    }
    .save_parts(settings, &["mcp"])
}

#[cfg(test)]
#[path = "connector_add.test.rs"]
mod tests;
