//! The messengers part: a switch for each messenger, and under one that is on, the steps to link
//! it and the ids and tokens it needs.

use dotori_connectors::channel::link::Link;
use dotori_core::clock::now_ms;
use dotori_link::window::ConnectorStatus;
use dotori_link::window::ConnectorTone;
use dotori_link::window::SettingsRow;
use dotori_link::window::SettingsValue;
use dotori_secret::Secret;

use crate::channel_states;
use crate::settings::Settings;
use crate::settings::drafts::MessengerFields;
use crate::settings::messenger::Messenger;
use crate::words::words;

use super::Pages;
use super::rows::pieces;
use super::rows::row;
use super::rows::text;

const ON: &str = "on";
const STEPS: &str = "steps";
const OWNER: &str = "owner";
const OWNER_LONGEST: u32 = 64;

impl Pages {
    pub(super) fn messenger_rows(&self, settings: &Settings) -> Vec<SettingsRow> {
        let links = channel_states::read(&self.store);
        Messenger::ALL
            .into_iter()
            .flat_map(|messenger| {
                let now = messenger.owner(settings);
                let fields = self.typed().drafts.messenger(messenger, &now);
                let link = links.get(messenger.id()).filter(|_| now.is_some());
                let mut rows = vec![SettingsRow {
                    under: Some(messenger.about()),
                    status: link.and_then(|link| status(*link)),
                    ..row(
                        messenger.id(),
                        messenger.title(),
                        SettingsValue::Switch { on: fields.on },
                    )
                }];
                if fields.on {
                    rows.extend(self.link_rows(messenger, &fields));
                }
                rows
            })
            .collect()
    }

    fn link_rows(&self, messenger: Messenger, fields: &MessengerFields) -> Vec<SettingsRow> {
        let id = |field: &str| format!("{}:{field}", messenger.id());
        let steps = messenger.steps().iter().map(|step| pieces(step)).collect();
        let mut rows = vec![
            row(id(STEPS), "", SettingsValue::Steps { steps }),
            SettingsRow {
                hint: pieces(messenger.owner_hint()),
                ..row(
                    id(OWNER),
                    messenger.owner_label(),
                    text(
                        fields.owner.as_str(),
                        OWNER_LONGEST,
                        messenger.owner_example(),
                    ),
                )
            },
        ];
        rows.extend(messenger.tokens().into_iter().map(|token| {
            row(
                id(token.name),
                token.label,
                SettingsValue::Secret {
                    set: self.has_token(fields, token.name),
                    blank: token.example.to_owned(),
                },
            )
        }));
        rows
    }

    fn has_token(&self, fields: &MessengerFields, name: &str) -> bool {
        fields.tokens.contains_key(name) || self.vault.get(name).is_ok_and(|kept| kept.is_some())
    }

    /// Sets a row of the messengers part. A messenger is kept once nothing it needs is missing.
    pub(super) fn set_messenger(&self, id: &str, value: &str) -> Result<(), String> {
        let refused = || words().settings.not_on_phone.to_owned();
        let (named, field) = match id.split_once(':') {
            Some((named, field)) => (named, Some(field)),
            None => (id, None),
        };
        let messenger = Messenger::ALL
            .into_iter()
            .find(|messenger| messenger.id() == named)
            .ok_or_else(refused)?;
        let now = messenger.owner(&Settings::load(&self.path)?);
        let mut fields = self.typed().drafts.messenger(messenger, &now);
        let typed = value.trim();
        match field {
            None => fields.on = value == ON,
            Some(OWNER) => typed.clone_into(&mut fields.owner),
            Some(name) => {
                let token = messenger
                    .tokens()
                    .into_iter()
                    .find(|token| token.name == name)
                    .ok_or_else(refused)?;
                if typed.is_empty() {
                    return Ok(());
                }
                fields
                    .tokens
                    .insert(token.name, Secret::new(typed.to_owned()));
            }
        }
        let kept = if fields.on {
            self.turn_on(messenger, &mut fields)
        } else {
            self.turn_off(messenger, &mut fields)
        };
        let now = messenger.owner(&Settings::load(&self.path)?);
        if let (Ok(()), Some(owner)) = (&kept, &now) {
            fields.owner.clone_from(owner);
        }
        self.typed().drafts.keep_messenger(messenger, now, fields);
        if field.is_none() { Ok(()) } else { kept }
    }

    fn turn_on(&self, messenger: Messenger, fields: &mut MessengerFields) -> Result<(), String> {
        let mut missing: Vec<&str> = messenger
            .tokens()
            .into_iter()
            .filter(|token| !self.has_token(fields, token.name))
            .map(|token| token.missing)
            .collect();
        if fields.owner.is_empty() {
            missing.push(messenger.owner_missing());
        }
        if !missing.is_empty() {
            return Err((words().settings.channel_missing)(
                messenger.title(),
                &missing,
            ));
        }
        messenger.turn(&mut Settings::load(&self.path)?, Some(&fields.owner))?;
        for (name, token) in &fields.tokens {
            self.vault.set(name, token.expose(), now_ms())?;
        }
        fields.tokens.clear();
        Settings::change_part(&self.path, messenger.id(), |settings| {
            messenger.turn(settings, Some(&fields.owner))
        })?
    }

    fn turn_off(&self, messenger: Messenger, fields: &mut MessengerFields) -> Result<(), String> {
        Settings::change_part(&self.path, messenger.id(), |settings| {
            messenger.turn(settings, None)
        })??;
        for token in messenger.tokens() {
            if let Some(kept) = self.vault.get(token.name)? {
                fields.tokens.entry(token.name).or_insert(kept);
                self.vault.remove(token.name, now_ms())?;
            }
        }
        Ok(())
    }
}

fn status(link: Link) -> Option<ConnectorStatus> {
    (words().settings.channel_link)(link).map(|said| ConnectorStatus {
        tone: match link {
            Link::Retrying => ConnectorTone::Warn,
            _ => ConnectorTone::Danger,
        },
        text: said.to_owned(),
        needs_login: false,
    })
}

#[cfg(test)]
#[path = "messengers.test.rs"]
mod tests;
