//! The vault page in words: named tokens and linked site accounts, worded and changed the same
//! way the settings window does.

use std::path::Path;

use dotori_link::window::SiteIcon;
use dotori_link::window::VaultField;
use dotori_link::window::VaultItem;
use dotori_link::window::VaultList;
use dotori_link::window::VaultNote;
use dotori_secret::Secret;

use crate::accounts;
use crate::accounts::Unchanged;
use crate::secrets;
use crate::vault::Vault;
use crate::words::words;

/// The row id of a named secret on the vault page, never colliding with a site account's key.
pub(crate) fn secret_id(name: &str) -> String {
    format!("secret:{name}")
}

/// The vault page worded for a window on another device, with why the owner's last change did not
/// take, if it did not.
pub(crate) fn listed(vault: &Vault, note: Option<VaultNote>) -> VaultList {
    let said = &words().settings;
    let secrets = secrets::named(vault).unwrap_or_default();
    let sites = accounts::sites(vault).unwrap_or_default();
    let secrets = secrets.into_iter().map(|named| VaultItem::Secret {
        id: secret_id(&named.name),
        name: named.name,
        hosts: named.hosts,
        label: named.id.clone().unwrap_or_else(|| String::from(said.token)),
        username: named.id,
        takes_id: true,
        detail: String::from(if named.commands {
            said.token_for_commands
        } else {
            said.token_sent
        }),
    });
    let sites = sites.into_iter().map(|site| {
        let account = site.id.clone().unwrap_or_else(|| String::from(said.no_id));
        let detail = String::from(if site.trusted {
            said.logs_in_alone
        } else {
            said.login_asks
        });
        VaultItem::Site {
            id: site.name,
            site: site.site,
            host: accounts::host(&site.origin),
            username: site.id,
            account,
            detail,
            trusted: site.trusted,
            can_trust: true,
        }
    });
    VaultList {
        about: String::from(said.vault_about),
        items: secrets.chain(sites).collect(),
        empty: String::from(said.vault_empty),
        no_match: String::from(said.no_match),
        note,
    }
}

/// The origins of every linked site account in `vault`, each once.
pub(crate) fn origins(vault: &Vault) -> Vec<String> {
    let mut origins: Vec<String> = accounts::sites(vault)
        .unwrap_or_default()
        .into_iter()
        .map(|site| site.origin)
        .collect();
    origins.sort();
    origins.dedup();
    origins
}

/// The icon of each linked site in `vault`, as `icons` keeps it now, for a window on another
/// device.
pub(crate) fn icons(vault: &Vault, icons: &Path) -> Vec<SiteIcon> {
    super::skills::icons_for(origins(vault), icons)
}

/// Changes a named secret in `vault` and returns the refreshed vault page.
pub(crate) fn change_secret(
    vault: &Vault,
    name: &str,
    hosts: &[String],
    id: Option<&str>,
    value: &Secret<String>,
) -> VaultList {
    let said = &words().settings;
    let item = Some(secret_id(name));
    let refused = match secrets::hosts_of(hosts, secrets::for_commands(vault, name)) {
        Err(_) => Some(VaultNote {
            item,
            field: Some(VaultField::Hosts),
            text: String::from(said.vault_hosts_shape),
        }),
        Ok(hosts) => match secrets::replaced(vault, name) {
            Ok(None) => None,
            Err(error) => Some(VaultNote {
                item,
                field: None,
                text: vault_failed(true, &error),
            }),
            Ok(Some(kept_hosts))
                if value.expose().trim().is_empty()
                    && !secrets::widens_none(&kept_hosts, &hosts) =>
            {
                Some(VaultNote {
                    item,
                    field: Some(VaultField::Value),
                    text: String::from(said.vault_value_again),
                })
            }
            Ok(Some(_)) => secrets::change(vault, name, value.expose(), &hosts, id)
                .err()
                .map(|error| VaultNote {
                    item,
                    field: None,
                    text: vault_failed(true, &error),
                }),
        },
    };
    listed(vault, refused)
}

/// Removes a named secret from `vault` and returns the refreshed vault page.
pub(crate) fn forget_secret(vault: &Vault, name: &str) -> VaultList {
    let refused = secrets::forget(vault, name).err().map(|error| VaultNote {
        item: None,
        field: None,
        text: vault_failed(false, &error),
    });
    listed(vault, refused)
}

/// Changes a linked site account in `vault` and returns the refreshed vault page.
pub(crate) fn change_site(
    vault: &Vault,
    name: &str,
    site: &str,
    id: &str,
    password: &Secret<String>,
    trusted: bool,
) -> VaultList {
    let said = &words().settings;
    let item = Some(name.to_owned());
    let refused = match accounts::change(vault, name, site, id, password.expose(), trusted) {
        Ok(()) | Err(Unchanged::Gone) => None,
        Err(Unchanged::Label) => Some(VaultNote {
            item,
            field: Some(VaultField::Label),
            text: if site.trim().is_empty() {
                String::from(said.vault_needs_name)
            } else {
                (said.name_too_long)(accounts::LONGEST_LABEL)
            },
        }),
        Err(Unchanged::Taken) => Some(VaultNote {
            item,
            field: Some(VaultField::Id),
            text: (said.vault_id_taken)(id.trim()),
        }),
        Err(Unchanged::Vault(error)) => Some(VaultNote {
            item,
            field: None,
            text: vault_failed(true, &error),
        }),
    };
    listed(vault, refused)
}

/// Unlinks a site account from `vault` and returns the refreshed vault page.
pub(crate) fn unlink_site(vault: &Vault, name: &str) -> VaultList {
    let refused = accounts::forget(vault, name).err().map(|error| VaultNote {
        item: None,
        field: None,
        text: vault_failed(false, &error),
    });
    listed(vault, refused)
}

pub(crate) fn vault_failed(keeping: bool, error: &str) -> String {
    eprintln!("dotori: the vault: {error}");
    let words = &words().settings;
    String::from(match (error.contains("another key"), keeping) {
        (true, true) => words.vault_mismatch_keep,
        (true, false) => words.vault_mismatch_remove,
        (false, true) => words.vault_failed_keep,
        (false, false) => words.vault_failed_remove,
    })
}

#[cfg(test)]
#[path = "vault.test.rs"]
mod tests;
