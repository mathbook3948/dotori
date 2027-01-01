//! This PC's settings as a window on another device, such as a phone, sees them: each part
//! worded the way the settings window words it, and each change checked and kept the way the
//! settings window keeps it.

use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::MutexGuard;

use dotori_core::lock::locked;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;

use dotori_mcp::relay::State;

use crate::about;
use crate::accounts;
use crate::channel_states;
use crate::connector_add;
use crate::connector_states;
use crate::grants;
use crate::home::Home;
use crate::instructions;
use crate::language::Language;
use crate::pc_store::PcStore;
use crate::releases::Release;
use crate::script_connectors;
use crate::script_connectors::ScriptConnectors;
use crate::secrets;
use crate::vault::Vault;
use crate::words::facts;
use crate::words::words;

use super::ASSISTANT_NAME_LONGEST;
use super::Ask;
use super::AssistantSettings;
use super::PC_NAME_LONGEST;
use super::PcSettings;
use super::Settings;
use super::checked_name;
use super::drafts::Drafts;
use devices::DevicesPart;
use lookups::Lookups;
use profile::profile;
use rows::option;
use rows::row;
use rows::shown;
use rows::text;
use runners::Runners;

const ASSISTANT: &str = "assistant";
const LANGUAGE: &str = "language";
const PC: &str = "pc";
const INSTRUCTIONS: &str = "instructions";
const VERSION: &str = "version";
const UPDATE: &str = "update";
const LICENSE: &str = "license";
const SOURCE: &str = "source";
const ISSUES: &str = "issues";
const ASKS: &str = "ask:";
const SCRIPT_ASKS: &str = "script_ask:";
const SECRETS: &str = "secret:";
const CONNECTORS: &str = "mcp";

/// Reads and changes the settings and the vault of one dotori home.
#[derive(Clone)]
pub(crate) struct Pages {
    path: PathBuf,
    home: Home,
    vault: std::sync::Arc<Vault>,
    store: PcStore,
    script_connectors: std::sync::Arc<ScriptConnectors>,
    lookups: std::sync::Arc<Lookups>,
    typed: std::sync::Arc<Mutex<Typed>>,
    runners: std::sync::Arc<Runners>,
    devices: std::sync::Arc<DevicesPart>,
}

#[derive(Debug, Default)]
struct Typed {
    drafts: Drafts,
    keys: HashSet<&'static str>,
}

impl Pages {
    pub(crate) fn new(home: &Home) -> Self {
        Self {
            path: home.settings(),
            home: home.clone(),
            vault: std::sync::Arc::new(Vault::new(home)),
            store: PcStore::new(home),
            script_connectors: ScriptConnectors::of(home),
            lookups: std::sync::Arc::new(Lookups::new()),
            typed: std::sync::Arc::default(),
            runners: std::sync::Arc::new(Runners::new(home)),
            devices: std::sync::Arc::new(DevicesPart::new(home)),
        }
    }

    pub(crate) fn with_script_connectors(
        mut self,
        script_connectors: std::sync::Arc<ScriptConnectors>,
    ) -> Self {
        self.script_connectors = script_connectors;
        self
    }

    /// The vault backing this PC's settings.
    pub(crate) fn vault(&self) -> &Vault {
        &self.vault
    }

    /// The settings file backing this PC's settings.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// This PC's local state store.
    pub(crate) fn store(&self) -> &PcStore {
        &self.store
    }

    /// The script connectors backing this PC's settings.
    pub(crate) fn script_connectors(&self) -> &ScriptConnectors {
        &self.script_connectors
    }

    /// The part `part` now.
    pub(crate) fn page(&self, part: SettingsPart) -> SettingsPage {
        self.worded(part, None)
    }

    /// Looks up what `part` shows that this PC has to ask elsewhere, and says whether there may
    /// be more to look up after that. Blocks while it asks.
    pub(crate) fn settle(&self, part: SettingsPart) -> bool {
        match part {
            SettingsPart::About => self.lookups.newest.settle(),
            SettingsPart::Model | SettingsPart::DeskModel => {
                Settings::load(&self.path).is_ok_and(|settings| self.list_models(&settings))
            }
            SettingsPart::Index
            | SettingsPart::General
            | SettingsPart::Instructions
            | SettingsPart::Connectors
            | SettingsPart::Vault
            | SettingsPart::Profile
            | SettingsPart::Desk
            | SettingsPart::Messengers => false,
            SettingsPart::Devices => self.devices.settle(),
            SettingsPart::SubSessions => {
                Settings::load(&self.path).is_ok_and(|settings| self.runners.settle(&settings))
            }
        }
    }

    fn typed(&self) -> MutexGuard<'_, Typed> {
        locked(&self.typed)
    }

    /// Sets the row `row` of `part` to `value`, then the part, with a note when that did not
    /// take.
    pub(crate) fn set(
        &self,
        part: SettingsPart,
        row: &str,
        value: &str,
        was: Option<&str>,
    ) -> SettingsPage {
        let set = match (part, row) {
            (SettingsPart::DeskModel, model::CHAT_BY) => self.set_chat_by(value),
            (SettingsPart::Model | SettingsPart::DeskModel, _) => self.set_model(row, value),
            (SettingsPart::Profile, _) => self.set_profile(row, value, was),
            (SettingsPart::Desk, _) => self.set_desk(row, value),
            (SettingsPart::Messengers, _) => self.set_messenger(row, value),
            (SettingsPart::Devices, _) => self.devices.set(&self.path, row, value),
            (SettingsPart::SubSessions, _) => self.runners.set(&self.path, row, value),
            (SettingsPart::Connectors, row) if row.starts_with(SCRIPT_ASKS) => {
                self.set_script_ask(&row[SCRIPT_ASKS.len()..], value)
            }
            _ => set(&self.path, part, row, value, was),
        };
        self.worded(part, set.err())
    }

    fn set_script_ask(&self, name: &str, value: &str) -> Result<(), String> {
        let ask = [Ask::Auto, Ask::Changes, Ask::Every]
            .into_iter()
            .find(|ask| ask.id() == value)
            .ok_or_else(|| value.to_owned())?;
        self.script_connectors
            .set_ask(name, ask, dotori_core::clock::now_ms())?;
        Ok(())
    }

    fn worded(&self, part: SettingsPart, note: Option<String>) -> SettingsPage {
        let loaded = Settings::load(&self.path);
        let extra = match (&loaded, part) {
            (Ok(settings), SettingsPart::Model) => self.model_rows(settings),
            (Ok(settings), SettingsPart::DeskModel) => self.desk_model_rows(settings),
            (Ok(_), SettingsPart::Vault) => self.kept(),
            (Ok(settings), SettingsPart::Connectors) => self.connectors(settings),
            (Ok(settings), SettingsPart::Profile) => profile(settings),
            (Ok(settings), SettingsPart::Desk) => self.desk_rows(settings),
            (Ok(settings), SettingsPart::Messengers) => self.messenger_rows(settings),
            (Ok(settings), SettingsPart::Devices) => self.devices.rows(settings),
            (Ok(settings), SettingsPart::SubSessions) => vec![self.runners.row(settings)],
            (Ok(_), SettingsPart::About) => about(self.lookups.newest.known().as_ref()),
            _ => Vec::new(),
        };
        match loaded {
            Ok(settings) => {
                let mut page = page(part, &settings, &self.path, note);
                page.rows.extend(extra);
                page
            }
            Err(error) => SettingsPage {
                part,
                title: title(part),
                about: about_of(part),
                rows: Vec::new(),
                empty: empty(part),
                note: Some(error),
                late: false,
            },
        }
    }
}

impl Pages {
    fn connectors(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let links = channel_states::read(&self.store);
        let messengers = [
            ("slack", "Slack", settings.slack.is_some()),
            ("telegram", "Telegram", settings.telegram.is_some()),
            ("discord", "Discord", settings.discord.is_some()),
        ];
        let mut rows: Vec<SettingsRow> = messengers
            .into_iter()
            .filter(|(_, _, on)| *on)
            .map(|(kind, name, _)| {
                let state = links
                    .get(kind)
                    .and_then(|link| (said.channel_link)(*link))
                    .unwrap_or(words().pcs.connected);
                row(kind, name, shown(state))
            })
            .collect();
        let states = connector_states::read(&self.store);
        rows.extend(settings.mcp.iter().map(|relay| {
            let state = connector_states::worst(
                relay
                    .servers()
                    .iter()
                    .filter_map(|(part, _)| states.get(part)),
            );
            SettingsRow {
                under: match state {
                    Some(State::NeedsLogin) => Some(said.connector_needs_login.to_owned()),
                    Some(State::Failed(why)) => Some((said.connector_failed)(*why)),
                    _ => None,
                },
                ..row(
                    format!("{ASKS}{}", relay.name),
                    &relay.name,
                    SettingsValue::Choice {
                        chosen: relay.ask.id().to_owned(),
                        options: Ask::ALL
                            .into_iter()
                            .map(|ask| option(ask.id(), ask.word()))
                            .collect(),
                        blank: String::new(),
                        longest: None,
                    },
                )
            }
        }));
        if let Ok(listing) = self.script_connectors.list() {
            for item in listing.connectors {
                let conflict = connector_add::taken_by_mcp(&settings.mcp, &item.name);
                let approved =
                    grants::connector_granted(&self.vault, &item.grant_name).unwrap_or(false);
                let under = if conflict {
                    Some(said.connector_conflict.to_owned())
                } else if !approved {
                    Some(said.connector_needs_approval.to_owned())
                } else {
                    Some(item.meta.hosts.join(", "))
                };
                rows.push(SettingsRow {
                    under,
                    ..row(
                        format!("{SCRIPT_ASKS}{}", item.name),
                        &item.name,
                        SettingsValue::Choice {
                            chosen: script_connectors::clamp_ask(item.ask).id().to_owned(),
                            options: [Ask::Auto, Ask::Changes, Ask::Every]
                                .into_iter()
                                .map(|ask| option(ask.id(), ask.word()))
                                .collect(),
                            blank: String::new(),
                            longest: None,
                        },
                    )
                });
            }
        }
        rows
    }

    fn kept(&self) -> Vec<SettingsRow> {
        let secrets = secrets::named(&self.vault).unwrap_or_default();
        let sites = accounts::sites(&self.vault).unwrap_or_default();
        let secrets = secrets.into_iter().map(|named| {
            row(
                format!("{SECRETS}{}", named.name),
                &named.name,
                shown(named.hosts.join(", ")),
            )
        });
        let sites = sites.into_iter().map(|site| {
            let id = site.id.as_deref().unwrap_or(words().settings.no_id);
            row(site.name.as_str(), &site.site, shown(id))
        });
        secrets.chain(sites).collect()
    }
}

fn about(newer: Option<&Release>) -> Vec<SettingsRow> {
    let said = &words().settings;
    let link = |text: &str, url: &str| SettingsValue::Link {
        text: text.to_owned(),
        url: url.to_owned(),
    };
    let mut rows = vec![row(VERSION, about::NAME, shown(about::VERSION))];
    rows.extend(newer.map(|release| {
        row(
            UPDATE,
            &facts(said.update_out, &[&release.version]),
            link(said.update_changes, &release.page),
        )
    }));
    rows.extend([
        row(LICENSE, said.license, shown(about::LICENSE)),
        row(
            SOURCE,
            said.source,
            link(about::source_shown(), about::SOURCE),
        ),
        row(ISSUES, said.issues, link("GitHub", about::ISSUES)),
    ]);
    rows
}

fn empty(part: SettingsPart) -> String {
    let said = &words().settings;
    match part {
        SettingsPart::Connectors => String::from(said.connections_empty),
        SettingsPart::Vault => String::from(said.vault_empty),
        SettingsPart::Index
        | SettingsPart::General
        | SettingsPart::Instructions
        | SettingsPart::Model
        | SettingsPart::DeskModel
        | SettingsPart::About
        | SettingsPart::Profile
        | SettingsPart::Desk
        | SettingsPart::Messengers
        | SettingsPart::SubSessions
        | SettingsPart::Devices => String::new(),
    }
}

fn about_of(part: SettingsPart) -> String {
    match part {
        SettingsPart::Messengers => (words().settings.elsewhere_about)(),
        _ => String::new(),
    }
}

fn title(part: SettingsPart) -> String {
    let said = &words().settings;
    match part {
        SettingsPart::Index => String::from(words().common.settings),
        SettingsPart::General | SettingsPart::Desk => String::from(said.general),
        SettingsPart::Profile => String::from(said.profile),
        SettingsPart::Instructions => String::from(said.instructions_title),
        SettingsPart::Model | SettingsPart::DeskModel => String::from(said.models),
        SettingsPart::Connectors => String::from(said.group_connections),
        SettingsPart::Vault => String::from(said.vault_title),
        SettingsPart::Messengers => String::from(said.messengers),
        SettingsPart::SubSessions => String::from(said.sub_sessions),
        SettingsPart::Devices => String::from(words().pcs.title),
        SettingsPart::About => String::from(said.about),
    }
}

fn page(
    part: SettingsPart,
    settings: &Settings,
    path: &Path,
    note: Option<String>,
) -> SettingsPage {
    let rows = match part {
        SettingsPart::Index => index(),
        SettingsPart::General => general(settings, path),
        SettingsPart::Instructions => vec![row(
            INSTRUCTIONS,
            words().settings.instructions_title,
            SettingsValue::Text {
                text: settings.instructions.clone(),
                longest: count(instructions::MAX_LENGTH),
                lines: true,
                blank: String::new(),
                digits: false,
            },
        )],
        SettingsPart::Model
        | SettingsPart::DeskModel
        | SettingsPart::Connectors
        | SettingsPart::Vault
        | SettingsPart::About
        | SettingsPart::Profile
        | SettingsPart::Desk
        | SettingsPart::Messengers
        | SettingsPart::SubSessions
        | SettingsPart::Devices => Vec::new(),
    };
    SettingsPage {
        part,
        title: title(part),
        about: about_of(part),
        rows,
        empty: empty(part),
        note,
        late: false,
    }
}

fn index() -> Vec<SettingsRow> {
    [
        SettingsPart::General,
        SettingsPart::Instructions,
        SettingsPart::Model,
        SettingsPart::Connectors,
        SettingsPart::Vault,
        SettingsPart::About,
    ]
    .into_iter()
    .map(|part| row(title(part), &title(part), SettingsValue::Opens { part }))
    .collect()
}

fn language_row(path: &Path) -> SettingsRow {
    row(
        LANGUAGE,
        words().common.language,
        SettingsValue::Choice {
            chosen: crate::language::saved(path).code().to_owned(),
            options: Language::ALL
                .into_iter()
                .map(|language| option(language.code(), language.name()))
                .collect(),
            blank: String::new(),
            longest: None,
        },
    )
}

fn general(settings: &Settings, path: &Path) -> Vec<SettingsRow> {
    let said = &words().settings;
    let pc = settings.pc.as_ref().and_then(|pc| pc.name.clone());
    vec![
        row(
            ASSISTANT,
            said.name,
            text(
                AssistantSettings::name_of(settings.assistant.as_ref()),
                count(ASSISTANT_NAME_LONGEST),
                &AssistantSettings::name_of(None),
            ),
        ),
        language_row(path),
        row(
            PC,
            words().pcs.this_pc_section,
            text(
                pc.unwrap_or_default(),
                count(PC_NAME_LONGEST),
                &crate::peers::unnamed(),
            ),
        ),
    ]
}

fn count(most: usize) -> u32 {
    u32::try_from(most).unwrap_or(u32::MAX)
}

fn set(
    path: &Path,
    part: SettingsPart,
    row: &str,
    value: &str,
    was: Option<&str>,
) -> Result<(), String> {
    match (part, row) {
        (SettingsPart::General, ASSISTANT) => {
            let typed = value.trim();
            checked_name(typed, ASSISTANT_NAME_LONGEST)?;
            Settings::change_part(path, ASSISTANT, |settings| {
                let mut assistant = settings.assistant.clone().unwrap_or_default();
                assistant.name =
                    (!typed.is_empty() && typed != super::ASSISTANT_NAME).then(|| typed.to_owned());
                settings.assistant =
                    (assistant != AssistantSettings::default()).then_some(assistant);
            })
        }
        (SettingsPart::General, LANGUAGE) => {
            let language = Language::of_tag(value).ok_or_else(|| value.to_owned())?;
            Settings::change_part(path, LANGUAGE, |settings| {
                settings.language = Some(language);
            })
        }
        (SettingsPart::General, PC) => {
            let typed = value.trim();
            checked_name(typed, PC_NAME_LONGEST)?;
            Settings::change_part(path, PC, |settings| {
                settings.pc = (!typed.is_empty()).then(|| PcSettings {
                    name: Some(typed.to_owned()),
                });
            })
        }
        (SettingsPart::Instructions, INSTRUCTIONS) => {
            let base = match was {
                Some(was) => was.to_owned(),
                None => instructions::read(path)?,
            };
            instructions::save_from(path, &base, value)
                .map(|_| ())
                .map_err(|refused| refused.worded())
        }
        (SettingsPart::Connectors, row) if row.starts_with(ASKS) => {
            let name = &row[ASKS.len()..];
            let ask = Ask::ALL
                .into_iter()
                .find(|ask| ask.id() == value)
                .ok_or_else(|| value.to_owned())?;
            Settings::change_part(path, CONNECTORS, |settings| {
                settings
                    .mcp
                    .iter_mut()
                    .find(|relay| relay.name == name)
                    .map(|relay| relay.ask = ask)
                    .ok_or_else(|| String::from(words().settings.not_on_phone))
            })?
        }
        _ => Err(String::from(words().settings.not_on_phone)),
    }
}

mod desk;
mod devices;
mod lookups;
mod messengers;
mod model;
mod profile;
mod rows;
mod runners;

#[cfg(test)]
#[path = "pages.test.rs"]
mod tests;
