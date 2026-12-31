//! The connectors page in words: external MCP servers, script connectors, ready-made presets, and
//! their icons, worded and changed the same way the settings window does.

use std::collections::BTreeMap;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use dotori_connectors::channel::app::AddConnector;
use dotori_connectors::channel::app::ChangeConnector;
use dotori_core::clock::now_ms;
use dotori_link::window::ConnectorField;
use dotori_link::window::ConnectorItem;
use dotori_link::window::ConnectorList;
use dotori_link::window::ConnectorNote;
use dotori_link::window::ConnectorPreset;
use dotori_link::window::ConnectorStatus;
use dotori_link::window::ConnectorTone;
use dotori_link::window::SettingsOption;
use dotori_link::window::SiteIcon;
use dotori_mcp::relay::State;
use dotori_secret::Secret;

use crate::connector_add;
use crate::connector_add::Draft;
use crate::connector_add::Refused;
use crate::connector_states;
use crate::grants;
use crate::pc_store::PcStore;
use crate::script_connectors;
use crate::script_connectors::ScriptConnectors;
use crate::settings::Ask;
use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::site_icons;
use crate::site_icons::Kept;
use crate::site_icons::Source;
use crate::vault::Vault;
use crate::words::connectors::PRESETS;
use crate::words::connectors::SignIn;
use crate::words::words;

use super::connector_logins::Logins;
use super::vault::vault_failed;

/// The note target for an add-connector form.
pub(crate) const ADD_ITEM: &str = "add";

/// The row id of an MCP connector, never colliding with script or broken rows.
pub(crate) fn mcp_id(name: &str) -> String {
    format!("mcp:{name}")
}

/// The row id of a script connector, never colliding with MCP or broken rows.
pub(crate) fn script_id(name: &str) -> String {
    format!("script:{name}")
}

/// The row id of a broken script connector file.
pub(crate) fn broken_id(name: &str) -> String {
    format!("broken:{name}")
}

/// The `SiteIcon.site` key for an MCP connector's icon.
pub(crate) fn icon_key(name: &str) -> String {
    format!("connector:{name}")
}

/// The connectors page worded for a window on another device, with why the owner's last change
/// did not take, if it did not.
pub(crate) fn listed(
    settings_path: &Path,
    vault: &Vault,
    store: &PcStore,
    script_connectors: &ScriptConnectors,
    note: Option<ConnectorNote>,
) -> ConnectorList {
    let all = words();
    let said = &all.settings;
    let mcp_asks = ask_options(&Ask::ALL);
    let script_asks = ask_options(&[Ask::Auto, Ask::Changes, Ask::Every]);
    let settings = match Settings::load(settings_path) {
        Ok(settings) => settings,
        Err(error) => {
            return ConnectorList {
                items: Vec::new(),
                presets: Vec::new(),
                mcp_asks,
                script_asks,
                empty: String::from(said.connectors_empty),
                no_match: String::from(said.no_match),
                note: note.or(Some(ConnectorNote {
                    item: None,
                    field: None,
                    text: error,
                })),
                login: None,
                late: false,
            };
        }
    };
    let states = connector_states::read(store);
    let (listing, script_error) = match script_connectors.list() {
        Ok(listing) => (listing, None),
        Err(error) => (script_connectors::Listing::default(), Some(error)),
    };

    let mut items: Vec<ConnectorItem> = settings
        .mcp
        .iter()
        .map(|server| mcp_item(server, &states))
        .collect();

    for item in &listing.connectors {
        let conflict = connector_add::taken_by_mcp(&settings.mcp, &item.name);
        let approved = grants::connector_granted(vault, &item.grant_name).unwrap_or(false);
        let status = if conflict {
            Some(ConnectorStatus {
                tone: ConnectorTone::Danger,
                text: String::from(said.connector_conflict),
                needs_login: false,
            })
        } else if !approved {
            Some(ConnectorStatus {
                tone: ConnectorTone::Warn,
                text: String::from(said.connector_needs_approval),
                needs_login: false,
            })
        } else {
            None
        };
        let ask = script_connectors::clamp_ask(item.ask);
        items.push(ConnectorItem::Script {
            id: script_id(&item.name),
            name: item.name.clone(),
            description: item.meta.description.clone(),
            hosts: item.meta.hosts.join(", "),
            ask: ask.id().to_owned(),
            ask_label: ask.word().to_owned(),
            status,
        });
    }

    for broken in &listing.broken {
        items.push(ConnectorItem::Broken {
            id: broken_id(&broken.name),
            name: broken.name.clone(),
            status: String::from(said.connector_broken),
        });
    }

    let presets = PRESETS
        .iter()
        .enumerate()
        .filter(|(_, preset)| {
            !connector_add::taken_by_mcp(&settings.mcp, preset.name)
                && !listing
                    .connectors
                    .iter()
                    .any(|item| item.name == preset.name)
                && !listing.broken.iter().any(|item| item.name == preset.name)
        })
        .map(|(at, preset)| ConnectorPreset {
            id: String::from(preset.name),
            title: String::from(preset.title),
            about: String::from(all.connectors[at]),
            address: String::from(preset.address),
            ask: if preset.asks { Ask::Auto } else { Ask::Never }
                .id()
                .to_owned(),
            pc_only: matches!(preset.sign_in, SignIn::Registers),
            token_page: match preset.sign_in {
                SignIn::Token { page } => Some(String::from(page)),
                SignIn::Registers => None,
            },
        })
        .collect();

    ConnectorList {
        items,
        presets,
        mcp_asks,
        script_asks,
        empty: String::from(said.connectors_empty),
        no_match: String::from(said.no_match),
        note: note.or_else(|| {
            script_error.map(|text| ConnectorNote {
                item: None,
                field: None,
                text,
            })
        }),
        login: None,
        late: false,
    }
}

/// The icon of each MCP connector that has an icon source, as `icons_dir` keeps it now, for a
/// window on another device.
pub(crate) fn icons(settings_path: &Path, store: &PcStore, icons_dir: &Path) -> Vec<SiteIcon> {
    let Ok(settings) = Settings::load(settings_path) else {
        return Vec::new();
    };
    let states = connector_states::read(store);
    let mut out = Vec::new();
    for server in &settings.mcp {
        let srcs = icon_sources(server, &states);
        if srcs.is_empty() {
            continue;
        }
        let mut picture = None;
        let mut reading = false;
        for source in srcs {
            match site_icons::kept(icons_dir, &source) {
                Kept::Icon(path) => {
                    if let Ok(png) = std::fs::read(path) {
                        picture = Some(STANDARD.encode(png));
                        reading = false;
                        break;
                    }
                }
                Kept::Due => reading = true,
                Kept::Nothing => {}
            }
        }
        out.push(SiteIcon {
            site: icon_key(&server.name),
            picture,
            reading,
        });
    }
    out
}

/// Every deduplicated icon source of the MCP connectors in `settings_path`.
pub(crate) fn sources(settings_path: &Path, store: &PcStore) -> Vec<Source> {
    let Ok(settings) = Settings::load(settings_path) else {
        return Vec::new();
    };
    let states = connector_states::read(store);
    let mut sources: Vec<Source> = settings
        .mcp
        .iter()
        .flat_map(|server| icon_sources(server, &states))
        .collect();
    sources.sort();
    sources.dedup();
    sources
}

/// Adds an MCP connector and returns the refreshed connectors page.
pub(crate) fn add_mcp(
    settings_path: &Path,
    vault: &Vault,
    store: &PcStore,
    script_connectors: &ScriptConnectors,
    logins: &Logins,
    input: &AddConnector,
) -> ConnectorList {
    let refused = try_add_mcp(settings_path, vault, logins, input).err();
    listed(settings_path, vault, store, script_connectors, refused)
}

/// Changes an MCP connector and returns the refreshed connectors page.
pub(crate) fn change_mcp(
    settings_path: &Path,
    vault: &Vault,
    store: &PcStore,
    script_connectors: &ScriptConnectors,
    logins: &Logins,
    input: &ChangeConnector,
) -> ConnectorList {
    let refused = try_change_mcp(settings_path, vault, logins, input).err();
    listed(settings_path, vault, store, script_connectors, refused)
}

/// Removes an MCP connector and returns the refreshed connectors page.
pub(crate) fn remove_mcp(
    settings_path: &Path,
    vault: &Vault,
    store: &PcStore,
    script_connectors: &ScriptConnectors,
    name: &str,
) -> ConnectorList {
    let refused = match connector_add::remove(settings_path, vault, name) {
        Ok(removed) => removed.vault_error.map(|error| ConnectorNote {
            item: None,
            field: None,
            text: vault_failed(false, &error),
        }),
        Err(Refused::Gone | Refused::Taken) => None,
        Err(Refused::Vault(error)) => Some(ConnectorNote {
            item: None,
            field: None,
            text: vault_failed(false, &error),
        }),
        Err(Refused::Settings(error)) => Some(ConnectorNote {
            item: None,
            field: None,
            text: error,
        }),
    };
    listed(settings_path, vault, store, script_connectors, refused)
}

/// Changes a script connector's ask policy and returns the refreshed connectors page.
pub(crate) fn set_script_ask(
    settings_path: &Path,
    vault: &Vault,
    store: &PcStore,
    script_connectors: &ScriptConnectors,
    name: &str,
    ask: &str,
) -> ConnectorList {
    let item = Some(script_id(name));
    let refused = match script_connectors::parse_ask_strict(ask) {
        None => Some(ConnectorNote {
            item,
            field: None,
            text: ask.to_owned(),
        }),
        Some(ask) => script_connectors
            .set_ask(name, ask, now_ms())
            .err()
            .map(|text| ConnectorNote {
                item,
                field: None,
                text,
            }),
    };
    listed(settings_path, vault, store, script_connectors, refused)
}

/// Removes a script connector, cleans up any unused grant, and returns the refreshed page.
pub(crate) fn remove_script(
    settings_path: &Path,
    vault: &Vault,
    store: &PcStore,
    script_connectors: &ScriptConnectors,
    name: &str,
) -> ConnectorList {
    let refused = match script_connectors.remove(name, now_ms()) {
        Ok(prior_grant) => {
            if let Some(old_key) = prior_grant {
                let still_used = script_connectors.list().ok().is_some_and(|listing| {
                    listing
                        .connectors
                        .iter()
                        .any(|item| item.grant_name == old_key)
                });
                if !still_used {
                    let _ = grants::remove_connector_grant(vault, &old_key);
                }
            }
            None
        }
        Err(text) => Some(ConnectorNote {
            item: None,
            field: None,
            text,
        }),
    };
    listed(settings_path, vault, store, script_connectors, refused)
}

fn try_add_mcp(
    settings_path: &Path,
    vault: &Vault,
    logins: &Logins,
    input: &AddConnector,
) -> Result<(), ConnectorNote> {
    let said = &words().settings;
    let item = Some(String::from(ADD_ITEM));
    let refuse = |field: Option<ConnectorField>, text: String| ConnectorNote {
        item: item.clone(),
        field,
        text,
    };
    let name = input.name.trim().to_lowercase();
    let address = input.address.trim().to_owned();
    let program = input.program.trim().to_owned();
    let args = input.args.trim();
    let token = input.token.expose().trim().to_owned();
    let client_id = input.client_id.trim().to_owned();
    let client_secret = input.client_secret.expose().trim().to_owned();

    if name.is_empty() {
        return Err(refuse(
            Some(ConnectorField::Name),
            String::from(said.connector_needs_name),
        ));
    }
    if !connector_add::name_fits(&name) {
        return Err(refuse(
            Some(ConnectorField::Name),
            String::from(said.connector_name_shape),
        ));
    }
    match connector_add::taken(settings_path, &name) {
        Ok(false) => {}
        Ok(true) => {
            return Err(refuse(
                Some(ConnectorField::Name),
                (said.connector_name_taken)(&name),
            ));
        }
        Err(error) => return Err(refuse(None, error)),
    }
    if input.by_program && program.is_empty() {
        return Err(refuse(
            Some(ConnectorField::Where),
            String::from(said.connector_needs_where),
        ));
    }
    if !input.by_program && !connector_add::address_fits(&address) {
        return Err(refuse(
            Some(ConnectorField::Where),
            String::from(said.connector_bad_address),
        ));
    }
    let preset = input
        .preset
        .as_deref()
        .and_then(|id| PRESETS.iter().find(|preset| preset.name == id));
    if let Some(preset) = preset {
        match preset.sign_in {
            SignIn::Registers if token.is_empty() && !input.signs_in => {
                return Err(refuse(None, String::from(said.connector_login_on_pc)));
            }
            SignIn::Token { .. } if token.is_empty() => {
                return Err(refuse(
                    Some(ConnectorField::Token),
                    String::from(said.connector_needs_token),
                ));
            }
            SignIn::Registers | SignIn::Token { .. } => {}
        }
    }
    let ask = parse_mcp_ask(&input.ask).ok_or_else(|| refuse(None, input.ask.clone()))?;
    let draft = Draft {
        server: RelaySettings {
            name: name.clone(),
            url: (!input.by_program).then_some(address),
            command: input.by_program.then_some(program),
            args: if input.by_program {
                args.split_whitespace().map(str::to_owned).collect()
            } else {
                Vec::new()
            },
            ask,
            client_id: (!client_id.is_empty()).then_some(client_id),
            ..RelaySettings::default()
        },
        token: (!token.is_empty()).then(|| Secret::new(token)),
        client_secret: (!client_secret.is_empty()).then(|| Secret::new(client_secret)),
    };
    if input.signs_in && draft.signs_in() {
        logins.add(draft);
        return Ok(());
    }
    match connector_add::keep(settings_path, vault, draft, None) {
        Ok(_) | Err(Refused::Gone) => Ok(()),
        Err(Refused::Taken) => Err(refuse(
            Some(ConnectorField::Name),
            (said.connector_name_taken)(&name),
        )),
        Err(Refused::Vault(error)) => Err(refuse(None, vault_failed(true, &error))),
        Err(Refused::Settings(error)) => Err(refuse(None, error)),
    }
}

fn try_change_mcp(
    settings_path: &Path,
    vault: &Vault,
    logins: &Logins,
    input: &ChangeConnector,
) -> Result<(), ConnectorNote> {
    let said = &words().settings;
    let was = input.was.as_str();
    let item = Some(mcp_id(was));
    let refuse = |field: Option<ConnectorField>, text: String| ConnectorNote {
        item: item.clone(),
        field,
        text,
    };
    let fresh = Settings::load(settings_path).map_err(|error| refuse(None, error))?;
    let Some(old) = fresh.mcp.into_iter().find(|kept| kept.name == was) else {
        return Ok(());
    };

    let name = input.name.trim().to_lowercase();
    let address = input.address.trim().to_owned();
    let program = input.program.trim().to_owned();
    let args = input.args.trim();
    let token = input.token.expose().trim().to_owned();
    let client_id = input.client_id.trim().to_owned();
    let client_secret = input.client_secret.expose().trim().to_owned();
    let parts = !old.parts.is_empty();

    if name.is_empty() {
        return Err(refuse(
            Some(ConnectorField::Name),
            String::from(said.connector_needs_name),
        ));
    }
    if !connector_add::name_fits(&name) {
        return Err(refuse(
            Some(ConnectorField::Name),
            String::from(said.connector_name_shape),
        ));
    }
    if name != was {
        match connector_add::taken(settings_path, &name) {
            Ok(false) => {}
            Ok(true) => {
                return Err(refuse(
                    Some(ConnectorField::Name),
                    (said.connector_name_taken)(&name),
                ));
            }
            Err(error) => return Err(refuse(None, error)),
        }
    }
    if !parts && input.by_program && program.is_empty() {
        return Err(refuse(
            Some(ConnectorField::Where),
            String::from(said.connector_needs_where),
        ));
    }
    if !parts && !input.by_program && !connector_add::address_fits(&address) {
        return Err(refuse(
            Some(ConnectorField::Where),
            String::from(said.connector_bad_address),
        ));
    }
    if old.client_id.is_some() && client_id.is_empty() {
        return Err(refuse(
            Some(ConnectorField::Client),
            String::from(said.connector_add_needs_client_id),
        ));
    }
    let ask = parse_mcp_ask(&input.ask).ok_or_else(|| refuse(None, input.ask.clone()))?;

    let draft = Draft {
        server: RelaySettings {
            name: name.clone(),
            url: (!parts && !input.by_program).then_some(address),
            command: (!parts && input.by_program).then_some(program),
            parts: if parts { old.parts.clone() } else { Vec::new() },
            args: if !parts && input.by_program {
                args.split_whitespace().map(str::to_owned).collect()
            } else {
                Vec::new()
            },
            ask,
            client_id: (!client_id.is_empty()).then_some(client_id),
            ..RelaySettings::default()
        },
        token: (!token.is_empty()).then(|| Secret::new(token)),
        client_secret: (!client_secret.is_empty()).then(|| Secret::new(client_secret)),
    };

    let keeps_token = old.token_name.is_some() && connector_add::same_place(&old, &draft.server);
    let preset = PRESETS
        .iter()
        .find(|preset| preset.name == was)
        .or_else(|| PRESETS.iter().find(|preset| preset.name == name));
    let needs_token =
        matches!(preset.map(|p| &p.sign_in), Some(SignIn::Token { .. })) && !keeps_token;
    if needs_token && draft.token.is_none() {
        return Err(refuse(
            Some(ConnectorField::Token),
            String::from(said.connector_needs_token),
        ));
    }
    let again = connector_add::signs_in_again(&old, &draft);
    if again && input.signs_in {
        logins.change(was, draft);
        return Ok(());
    }
    if again && old.login.is_some() {
        return Err(refuse(None, String::from(said.connector_login_on_pc)));
    }

    match connector_add::change(settings_path, vault, was, draft, None) {
        Ok(_) | Err(Refused::Gone) => Ok(()),
        Err(Refused::Taken) => Err(refuse(
            Some(ConnectorField::Name),
            (said.connector_name_taken)(&name),
        )),
        Err(Refused::Vault(error)) => Err(refuse(None, vault_failed(true, &error))),
        Err(Refused::Settings(error)) => Err(refuse(None, error)),
    }
}

fn mcp_item(server: &RelaySettings, states: &BTreeMap<String, State>) -> ConnectorItem {
    let said = &words().settings;
    let location = match (&server.command, &server.url) {
        (Some(program), _) if !server.args.is_empty() => {
            format!("{program} {}", server.args.join(" "))
        }
        (Some(program), _) => program.clone(),
        (None, Some(url)) => url.clone(),
        (None, None) => server
            .parts
            .iter()
            .map(|part| part.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    };
    let state = connector_states::worst(
        server
            .servers()
            .iter()
            .filter_map(|(part, _)| states.get(part)),
    );
    let status = match state {
        Some(State::NeedsLogin) => Some(ConnectorStatus {
            tone: ConnectorTone::Warn,
            text: String::from(said.connector_needs_login),
            needs_login: true,
        }),
        Some(State::Failed(why)) => Some(ConnectorStatus {
            tone: ConnectorTone::Danger,
            text: (said.connector_failed)(*why),
            needs_login: false,
        }),
        _ => None,
    };
    let preset = PRESETS.iter().find(|preset| preset.name == server.name);
    let asks_token = !matches!(preset.map(|p| &p.sign_in), Some(SignIn::Registers));
    let token_page = preset.and_then(|preset| match preset.sign_in {
        SignIn::Token { page } => Some(String::from(page)),
        SignIn::Registers => None,
    });
    let icon = (!icon_sources(server, states).is_empty()).then(|| icon_key(&server.name));
    ConnectorItem::Mcp {
        id: mcp_id(&server.name),
        name: server.name.clone(),
        location,
        by_program: server.command.is_some(),
        address: server.url.clone().unwrap_or_default(),
        program: server.command.clone().unwrap_or_default(),
        args: server.args.join(" "),
        multi_part: !server.parts.is_empty(),
        has_token: server.token_name.is_some(),
        asks_token,
        token_page,
        client_id: server.client_id.clone().unwrap_or_default(),
        has_client_secret: server.client_secret_name.is_some(),
        has_login: server.login.is_some(),
        ask: server.ask.id().to_owned(),
        ask_label: server.ask.word().to_owned(),
        icon,
        status,
    }
}

fn icon_sources(server: &RelaySettings, states: &BTreeMap<String, State>) -> Vec<Source> {
    let named = server
        .servers()
        .into_iter()
        .find_map(|(part, _)| match states.get(&part) {
            Some(State::Connected {
                icon: Some(icon), ..
            }) => Some(Source::Picture(icon.clone())),
            _ => None,
        });
    let site = server.url.as_deref().and_then(origin_of).map(Source::Site);
    named.into_iter().chain(site).collect()
}

pub(crate) fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@')).then(|| format!("{scheme}://{host}"))
}

fn ask_options(asks: &[Ask]) -> Vec<SettingsOption> {
    asks.iter()
        .map(|ask| SettingsOption {
            id: ask.id().to_owned(),
            label: ask.word().to_owned(),
            ..SettingsOption::default()
        })
        .collect()
}

fn parse_mcp_ask(value: &str) -> Option<Ask> {
    if value.is_empty() {
        return Some(Ask::Never);
    }
    Ask::ALL.into_iter().find(|ask| ask.id() == value)
}

#[cfg(test)]
#[path = "connectors.test.rs"]
mod tests;
