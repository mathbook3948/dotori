//! The secret fields and the keys typed into them.

use dotori_core::clock::now_ms;
use dotori_secret::Secret;
use gpui::Context;
use gpui::Entity;
use gpui::Window;
use gpui::prelude::*;

use crate::settings::DISCORD_KEY;
use crate::settings::SLACK_APP_KEY;
use crate::settings::SLACK_BOT_KEY;
use crate::settings::TELEGRAM_KEY;
use crate::window::input::TextInput;
use crate::window::theme::Theme;

use super::ModelForm;
use super::SettingsView;
use super::Typed;
use super::fields::field_ringed;
use super::vault::vault_failed;

impl SettingsView {
    pub(super) fn secrets(&self) -> [(&Entity<TextInput>, &'static str); 5] {
        [
            (&self.api_key, self.api_key_name()),
            (&self.slack_app_token, SLACK_APP_KEY),
            (&self.slack_bot_token, SLACK_BOT_KEY),
            (&self.telegram_token, TELEGRAM_KEY),
            (&self.discord_token, DISCORD_KEY),
        ]
    }

    pub(super) fn api_key_name(&self) -> &'static str {
        self.provider.key_name()
    }

    pub(super) fn typed_secrets(
        &self,
        model: &ModelForm,
        parts: &[&str],
        cx: &Context<Self>,
    ) -> Vec<Typed> {
        let [(model_input, _), slack_app, slack_bot, telegram, discord] = self.secrets();
        let model_key = parts.contains(&"model").then(|| Typed {
            input: model_input.clone(),
            name: model.key_name().to_owned(),
            value: model.key.clone(),
        });
        let channels = [
            ("slack", self.slack_on, slack_app),
            ("slack", self.slack_on, slack_bot),
            ("telegram", self.telegram_on, telegram),
            ("discord", self.discord_on, discord),
        ]
        .into_iter()
        .filter(|(part, on, _)| *on && parts.contains(part))
        .map(|(_, _, (input, name))| Typed {
            input: input.clone(),
            name: name.to_owned(),
            value: Secret::new(input.read(cx).text().trim().to_owned()),
        });
        model_key
            .into_iter()
            .chain(self.typed_search_key(parts, cx))
            .chain(self.typed_dictation_key(parts, cx))
            .chain(channels)
            .collect()
    }

    pub(super) fn keep_secrets(
        &mut self,
        typed: &[Typed],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let typed: Vec<&Typed> = typed
            .iter()
            .filter(|secret| !secret.value.expose().is_empty())
            .collect();
        for secret in &typed {
            self.vault
                .set(&secret.name, secret.value.expose(), now_ms())
                .map_err(|error| vault_failed(true, &error.to_string()))?;
        }
        if self.walk.is_none() {
            for secret in typed {
                secret.input.update(cx, |input, cx| input.set_text("", cx));
            }
        }
        Ok(())
    }

    pub(super) fn secret_field(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        label: &'static str,
        input: &Entity<TextInput>,
    ) -> impl IntoElement + use<> {
        field_ringed(theme, window, cx, label, [], input, self.alarmed(input))
    }
}
