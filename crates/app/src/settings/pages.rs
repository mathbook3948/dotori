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

use crate::instructions;
use crate::language::Language;
use crate::words::words;

use super::ASSISTANT_NAME_LONGEST;
use super::AssistantSettings;
use super::PC_NAME_LONGEST;
use super::PcSettings;
use super::Settings;
use super::checked_name;

const ASSISTANT: &str = "assistant";
const LANGUAGE: &str = "language";
const PC: &str = "pc";
const INSTRUCTIONS: &str = "instructions";

/// Reads and changes the settings kept at one path.
#[derive(Clone, Debug)]
pub(crate) struct Pages {
    path: PathBuf,
}

impl Pages {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// The part `part` now.
    pub(crate) fn page(&self, part: SettingsPart) -> SettingsPage {
        self.worded(part, None)
    }

    /// Sets the row `row` of `part` to `value`, then the part, with a note when that did not
    /// take.
    pub(crate) fn set(&self, part: SettingsPart, row: &str, value: &str) -> SettingsPage {
        let note = set(&self.path, part, row, value).err();
        self.worded(part, note)
    }

    fn worded(&self, part: SettingsPart, note: Option<String>) -> SettingsPage {
        match Settings::load(&self.path) {
            Ok(settings) => page(part, &settings, &self.path, note),
            Err(error) => SettingsPage {
                part,
                title: title(part),
                rows: Vec::new(),
                note: Some(error),
            },
        }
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
            under: Some((words().settings.instructions_about)()),
            value: SettingsValue::Text {
                text: settings.instructions.clone(),
                longest: count(instructions::MAX_LENGTH),
                lines: true,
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
        note,
    }
}

fn index() -> Vec<SettingsRow> {
    [SettingsPart::General, SettingsPart::Instructions]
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
            },
        },
    ]
}

fn count(most: usize) -> u32 {
    u32::try_from(most).unwrap_or(u32::MAX)
}

fn set(path: &Path, part: SettingsPart, row: &str, value: &str) -> Result<(), String> {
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
            let base = instructions::read(path)?;
            instructions::save_from(path, &base, value)
                .map(|_| ())
                .map_err(|refused| refused.worded())
        }
        _ => Err(String::from(words().settings.not_on_phone)),
    }
}

#[cfg(test)]
#[path = "pages.test.rs"]
mod tests;
