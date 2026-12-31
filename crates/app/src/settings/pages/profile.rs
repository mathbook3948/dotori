//! The profile part: the assistant's name, its character and the owner's instructions.

use dotori_link::window::Dress;
use dotori_link::window::DressRow;
use dotori_link::window::SettingsPart;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;

use crate::character::Character;
use crate::character::Kind;
use crate::character::PRESETS;
use crate::character::Paint;
use crate::character::Texture;
use crate::instructions;
use crate::settings::ASSISTANT_NAME_LONGEST;
use crate::settings::AssistantSettings;
use crate::settings::Settings;
use crate::words::words;

use super::ASSISTANT;
use super::INSTRUCTIONS;
use super::Pages;
use super::count;
use super::rows::row;
use super::rows::text;
use super::set;

const CHARACTER: &str = "character";

pub(super) fn profile(settings: &Settings) -> Vec<SettingsRow> {
    let said = &words().settings;
    let worn = settings
        .assistant
        .as_ref()
        .and_then(|assistant| assistant.character)
        .unwrap_or_default();
    vec![
        SettingsRow {
            under: Some(said.identity_about.to_owned()),
            ..row(
                ASSISTANT,
                said.name,
                text(
                    settings
                        .assistant
                        .as_ref()
                        .and_then(|assistant| assistant.name.clone())
                        .unwrap_or_default(),
                    count(ASSISTANT_NAME_LONGEST),
                    &AssistantSettings::name_of(None),
                ),
            )
        },
        row(
            CHARACTER,
            said.character,
            SettingsValue::Character {
                worn: dress(worn),
                rows: wardrobe(worn),
            },
        ),
        SettingsRow {
            under: Some((said.instructions_about)()),
            ..row(
                INSTRUCTIONS,
                said.instructions_title,
                SettingsValue::Text {
                    text: settings.instructions.clone(),
                    longest: count(instructions::MAX_LENGTH),
                    lines: true,
                    blank: said.instruction_example.to_owned(),
                    digits: false,
                },
            )
        },
    ]
}

fn dress(character: Character) -> Dress {
    Dress {
        kind: character.kind.name().to_owned(),
        texture: character.texture.name().to_owned(),
        body: character.body.name().to_owned(),
        top: character.top.name().to_owned(),
    }
}

fn wardrobe(worn: Character) -> Vec<DressRow> {
    let said = &words().settings;
    let named = |name: &str, paints: &str, choices: Vec<Character>| DressRow {
        name: name.to_owned(),
        paints: paints.to_owned(),
        choices: choices.into_iter().map(dress).collect(),
    };
    vec![
        named(said.presets, "", PRESETS.to_vec()),
        named(
            said.kind,
            "",
            Kind::ALL.map(|kind| Character { kind, ..worn }).to_vec(),
        ),
        named(
            said.top_paint,
            "top",
            Paint::TOPS.map(|top| Character { top, ..worn }).to_vec(),
        ),
        named(
            said.body_paint,
            "body",
            Paint::BODIES
                .map(|body| Character { body, ..worn })
                .to_vec(),
        ),
        named(
            said.texture,
            "",
            Texture::ALL
                .map(|texture| Character { texture, ..worn })
                .to_vec(),
        ),
    ]
}

fn dressed(value: &str) -> Option<Character> {
    let mut names = value.split(' ');
    let (kind, texture, body, top) = (names.next()?, names.next()?, names.next()?, names.next()?);
    let character = Character {
        kind: Kind::ALL.into_iter().find(|known| known.name() == kind)?,
        texture: Texture::ALL
            .into_iter()
            .find(|known| known.name() == texture)?,
        body: Paint::BODIES
            .into_iter()
            .find(|known| known.name() == body)?,
        top: Paint::TOPS.into_iter().find(|known| known.name() == top)?,
    };
    names.next().is_none().then_some(character)
}

impl Pages {
    pub(super) fn set_profile(
        &self,
        row: &str,
        value: &str,
        was: Option<&str>,
    ) -> Result<(), String> {
        match row {
            CHARACTER => {
                let character = dressed(value).ok_or_else(|| value.to_owned())?;
                Settings::change_part(self.path(), ASSISTANT, |settings| {
                    let mut assistant = settings.assistant.take().unwrap_or_default();
                    assistant.character = (character != Character::default()).then_some(character);
                    settings.assistant =
                        (assistant != AssistantSettings::default()).then_some(assistant);
                })
            }
            ASSISTANT => set(self.path(), SettingsPart::General, row, value, was),
            _ => set(self.path(), SettingsPart::Instructions, row, value, was),
        }
    }
}
