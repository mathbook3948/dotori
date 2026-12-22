//! This PC's settings as a window on another device, such as a phone, sees them: each part
//! worded the way the settings window words it, and each change checked and kept the way the
//! settings window keeps it.

use std::path::Path;
use std::path::PathBuf;

use dotori_link::window::SettingsOption;
use dotori_link::window::SettingsPage;
use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;

use dotori_core::clock::now_ms;

use dotori_mcp::relay::State;

use crate::about;
use crate::channel_states;
use crate::connector_states;
use crate::home::Home;
use crate::instructions;
use crate::language::Language;
use crate::pc_store::PcStore;
use crate::releases;
use crate::releases::Newest;
use crate::releases::Release;
use crate::secrets;
use crate::vault::Vault;
use crate::words::facts;
use crate::words::words;

use super::ASSISTANT_NAME_LONGEST;
use super::Ask;
use super::AssistantSettings;
use super::ModelSettings;
use super::PC_NAME_LONGEST;
use super::PcSettings;
use super::Settings;
use super::checked_name;

const ASSISTANT: &str = "assistant";
const LANGUAGE: &str = "language";
const PC: &str = "pc";
const INSTRUCTIONS: &str = "instructions";
const MODEL: &str = "model";
const CHAT_MODEL: &str = "chat_model";
const SUMMARY_MODEL: &str = "summary_model";
const ADDRESS: &str = "base_url";
const API_KEY: &str = "api_key";
const VERSION: &str = "version";
const UPDATE: &str = "update";
const LICENSE: &str = "license";
const SOURCE: &str = "source";
const ISSUES: &str = "issues";
const ASKS: &str = "ask:";
const CONNECTORS: &str = "mcp";
const MODEL_LONGEST: u32 = 200;

/// Reads and changes the settings and the vault of one dotori home.
#[derive(Clone)]
pub(crate) struct Pages {
    path: PathBuf,
    vault: std::sync::Arc<Vault>,
    store: PcStore,
    newest: std::sync::Arc<Newest>,
}

impl Pages {
    pub(crate) fn new(home: &Home) -> Self {
        Self {
            path: home.settings(),
            vault: std::sync::Arc::new(Vault::new(home)),
            store: PcStore::new(home),
            newest: std::sync::Arc::new(Newest::new(releases::ASK)),
        }
    }

    /// The part `part` now.
    pub(crate) fn page(&self, part: SettingsPart) -> SettingsPage {
        self.worded(part, None)
    }

    /// Looks up what `part` shows that this PC has to ask elsewhere, and says whether the part
    /// reads differently since. Blocks while it asks.
    pub(crate) fn settle(&self, part: SettingsPart) -> bool {
        part == SettingsPart::About && self.newest.settle()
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
        let note = match (part, row) {
            (SettingsPart::Model, API_KEY) => self.keep_key(value).err(),
            _ => set(&self.path, part, row, value, was).err(),
        };
        self.worded(part, note)
    }

    fn keep_key(&self, value: &str) -> Result<(), String> {
        let typed = value.trim();
        if typed.is_empty() {
            return Ok(());
        }
        let provider = Settings::load(&self.path)?.model.provider();
        self.vault.set(provider.key_name(), typed, now_ms())
    }

    fn worded(&self, part: SettingsPart, note: Option<String>) -> SettingsPage {
        let loaded = Settings::load(&self.path);
        let extra = match (&loaded, part) {
            (Ok(settings), SettingsPart::Model) => self.model(settings),
            (Ok(_), SettingsPart::Vault) => self.kept(),
            (Ok(settings), SettingsPart::Connectors) => self.connectors(settings),
            (Ok(_), SettingsPart::About) => about(self.newest.known().as_ref()),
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
                rows: Vec::new(),
                empty: empty(part),
                note: Some(error),
            },
        }
    }
}

impl Pages {
    fn model(&self, settings: &Settings) -> Vec<SettingsRow> {
        let said = &words().settings;
        let model = &settings.model;
        let provider = model.provider();
        let mut rows = Vec::new();
        if let ModelSettings::OpenaiCompatible { base_url, .. } = model {
            rows.push(SettingsRow {
                id: String::from(ADDRESS),
                label: said.base_url.to_owned(),
                under: None,
                value: SettingsValue::Shown {
                    text: base_url.clone(),
                },
            });
        }
        rows.push(text_row(
            CHAT_MODEL,
            said.chat_model,
            model.chat_model(),
            MODEL_LONGEST,
        ));
        rows.push(text_row(
            SUMMARY_MODEL,
            said.summary_model,
            model.summary_model(),
            MODEL_LONGEST,
        ));
        rows.push(SettingsRow {
            id: String::from(API_KEY),
            label: said.api_key.to_owned(),
            under: None,
            value: SettingsValue::Secret {
                set: self
                    .vault
                    .get(provider.key_name())
                    .is_ok_and(|kept| kept.is_some()),
            },
        });
        rows
    }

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
            .map(|(kind, name, _)| SettingsRow {
                id: kind.to_owned(),
                label: name.to_owned(),
                under: None,
                value: SettingsValue::Shown {
                    text: links
                        .get(kind)
                        .and_then(|link| (said.channel_link)(*link))
                        .unwrap_or(words().pcs.connected)
                        .to_owned(),
                },
            })
            .collect();
        let states = connector_states::read(&self.store);
        rows.extend(settings.mcp.iter().map(|relay| {
            SettingsRow {
                id: format!("{ASKS}{}", relay.name),
                label: relay.name.clone(),
                under: match states.get(&relay.name) {
                    Some(State::NeedsLogin) => Some(said.connector_needs_login.to_owned()),
                    Some(State::Failed(why)) => Some((said.connector_failed)(*why)),
                    _ => None,
                },
                value: SettingsValue::Choice {
                    chosen: relay.ask.id().to_owned(),
                    options: Ask::ALL
                        .into_iter()
                        .map(|ask| SettingsOption {
                            id: ask.id().to_owned(),
                            label: ask.word().to_owned(),
                        })
                        .collect(),
                },
            }
        }));
        rows
    }

    fn kept(&self) -> Vec<SettingsRow> {
        secrets::named(&self.vault)
            .unwrap_or_default()
            .into_iter()
            .map(|named| SettingsRow {
                id: named.name.clone(),
                label: named.name,
                under: None,
                value: SettingsValue::Shown {
                    text: named.hosts.join(", "),
                },
            })
            .collect()
    }
}

fn about(newer: Option<&Release>) -> Vec<SettingsRow> {
    let said = &words().settings;
    let row = |id: &str, label: String, value: SettingsValue| SettingsRow {
        id: id.to_owned(),
        label,
        under: None,
        value,
    };
    let shown = |text: &str| SettingsValue::Shown {
        text: text.to_owned(),
    };
    let link = |text: &str, url: &str| SettingsValue::Link {
        text: text.to_owned(),
        url: url.to_owned(),
    };
    let mut rows = vec![row(
        VERSION,
        String::from(about::NAME),
        shown(about::VERSION),
    )];
    rows.extend(newer.map(|release| {
        row(
            UPDATE,
            facts(said.update_out, &[&release.version]),
            link(said.update_changes, &release.page),
        )
    }));
    rows.extend([
        row(LICENSE, said.license.to_owned(), shown(about::LICENSE)),
        row(
            SOURCE,
            said.source.to_owned(),
            link(about::source_shown(), about::SOURCE),
        ),
        row(
            ISSUES,
            said.issues.to_owned(),
            link("GitHub", about::ISSUES),
        ),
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
        | SettingsPart::About => String::new(),
    }
}

fn text_row(id: &str, label: &str, text: &str, longest: u32) -> SettingsRow {
    SettingsRow {
        id: id.to_owned(),
        label: label.to_owned(),
        under: None,
        value: SettingsValue::Text {
            text: text.to_owned(),
            longest,
            lines: false,
            blank: String::new(),
        },
    }
}

fn title(part: SettingsPart) -> String {
    let said = &words().settings;
    match part {
        SettingsPart::Index => String::from(words().common.settings),
        SettingsPart::General => String::from(said.general),
        SettingsPart::Instructions => String::from(said.instructions_title),
        SettingsPart::Model => String::from(said.models),
        SettingsPart::Connectors => String::from(said.group_connections),
        SettingsPart::Vault => String::from(said.vault_title),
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
        SettingsPart::Instructions => vec![SettingsRow {
            id: String::from(INSTRUCTIONS),
            label: words().settings.instructions_title.to_owned(),
            under: None,
            value: SettingsValue::Text {
                text: settings.instructions.clone(),
                longest: count(instructions::MAX_LENGTH),
                lines: true,
                blank: String::new(),
            },
        }],
        SettingsPart::Model
        | SettingsPart::Connectors
        | SettingsPart::Vault
        | SettingsPart::About => Vec::new(),
    };
    SettingsPage {
        part,
        title: title(part),
        rows,
        empty: empty(part),
        note,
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
    .map(|part| SettingsRow {
        id: title(part),
        label: title(part),
        under: None,
        value: SettingsValue::Opens { part },
    })
    .collect()
}

fn general(settings: &Settings, path: &Path) -> Vec<SettingsRow> {
    let said = &words().settings;
    let language = crate::language::saved(path);
    vec![
        SettingsRow {
            id: String::from(ASSISTANT),
            label: said.name.to_owned(),
            under: None,
            value: SettingsValue::Text {
                text: AssistantSettings::name_of(settings.assistant.as_ref()),
                longest: count(ASSISTANT_NAME_LONGEST),
                lines: false,
                blank: AssistantSettings::name_of(None),
            },
        },
        SettingsRow {
            id: String::from(LANGUAGE),
            label: words().common.language.to_owned(),
            under: None,
            value: SettingsValue::Choice {
                chosen: language.code().to_owned(),
                options: Language::ALL
                    .into_iter()
                    .map(|language| SettingsOption {
                        id: language.code().to_owned(),
                        label: language.name().to_owned(),
                    })
                    .collect(),
            },
        },
        SettingsRow {
            id: String::from(PC),
            label: words().pcs.this_pc_section.to_owned(),
            under: None,
            value: SettingsValue::Text {
                text: settings
                    .pc
                    .as_ref()
                    .and_then(|pc| pc.name.clone())
                    .unwrap_or_default(),
                longest: count(PC_NAME_LONGEST),
                lines: false,
                blank: crate::peers::unnamed(),
            },
        },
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
        (SettingsPart::Model, CHAT_MODEL | SUMMARY_MODEL) => {
            Settings::change_part(path, MODEL, |settings| {
                changed_model(&mut settings.model, row, value.trim())
            })?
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

fn changed_model(model: &mut ModelSettings, row: &str, typed: &str) -> Result<(), String> {
    let said = &words().settings;
    let named = (!typed.is_empty()).then(|| typed.to_owned());
    match (model, row) {
        (ModelSettings::Anthropic { model, .. }, CHAT_MODEL) => *model = named,
        (
            ModelSettings::Anthropic { summary_model, .. }
            | ModelSettings::Openai { summary_model, .. }
            | ModelSettings::OpenaiCompatible { summary_model, .. },
            SUMMARY_MODEL,
        ) => *summary_model = named,
        (
            ModelSettings::Openai { model, .. } | ModelSettings::OpenaiCompatible { model, .. },
            CHAT_MODEL,
        ) => {
            if typed.is_empty() {
                return Err(String::from(said.openai_needs_model));
            }
            typed.clone_into(model);
        }
        _ => return Err(String::from(said.not_on_phone)),
    }
    Ok(())
}

#[cfg(test)]
#[path = "pages.test.rs"]
mod tests;
