//! Reading the fields into the forms the settings are checked and saved from.

use std::path::PathBuf;

use gpui::App;
use gpui::Context;
use gpui::Entity;

use crate::settings::DiscordForm;
use crate::settings::Form;
use crate::settings::LARGEST_CONTEXT_WINDOW;
use crate::settings::LARGEST_MAX_TOKENS;
use crate::settings::ProviderSettings;
use crate::settings::SlackForm;
use crate::settings::SubSessionSettings;
use crate::settings::TelegramForm;
use crate::window::input::TextInput;

use super::SettingsView;
use super::fields::typed_count;
use super::general::browser_file;
use super::providers::ProviderDraft;

impl SettingsView {
    pub(super) fn form(&self, cx: &Context<Self>) -> Form {
        Form {
            provider: self.provider,
            model: typed(&self.model, cx),
            summary_model: typed(&self.summary_model, cx),
            base_url: typed(&self.base_url, cx),
            context_window: typed_count(&self.context_window, LARGEST_CONTEXT_WINDOW, cx)
                .ok()
                .flatten(),
            summary_context_window: typed_count(
                &self.summary_context_window,
                LARGEST_CONTEXT_WINDOW,
                cx,
            )
            .ok()
            .flatten(),
            max_tokens: typed_count(&self.max_tokens, LARGEST_MAX_TOKENS, cx)
                .ok()
                .flatten(),
            effort: self
                .provider
                .has_effort()
                .then(|| typed(&self.effort, cx))
                .flatten(),
        }
    }

    pub(super) fn sub_session_settings(&self) -> Option<SubSessionSettings> {
        let command = |provider: &ProviderDraft| {
            (!provider.command.trim().is_empty())
                .then(|| provider.command.trim().to_owned())
                .map(PathBuf::from)
        };
        let model = |provider: &ProviderDraft| {
            (!provider.model.trim().is_empty()).then(|| provider.model.trim().to_owned())
        };
        Some(SubSessionSettings {
            providers: self
                .providers
                .iter()
                .map(|provider| ProviderSettings {
                    id: provider.id.clone(),
                    label: provider.label.clone(),
                    kind: provider.kind,
                    command: command(provider),
                    model: model(provider),
                    account: provider.account.clone(),
                    skip_permissions: provider.skip_permissions,
                })
                .collect(),
        })
    }

    pub(super) fn slack_form(&self, cx: &Context<Self>) -> SlackForm {
        SlackForm {
            on: self.slack_on,
            owner: typed(&self.slack_owner, cx),
        }
    }

    pub(super) fn telegram_form(&self, cx: &Context<Self>) -> TelegramForm {
        TelegramForm {
            on: self.telegram_on,
            owner: typed(&self.telegram_owner, cx),
        }
    }

    pub(super) fn discord_form(&self, cx: &Context<Self>) -> DiscordForm {
        DiscordForm {
            on: self.discord_on,
            owner: typed(&self.discord_owner, cx),
        }
    }

    pub(super) fn shown_part(&self, part: &str, cx: &App) -> String {
        let text = |input: &Entity<TextInput>| input.read(cx).text().to_owned();
        match part {
            "model" => format!(
                "{:?}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
                self.provider,
                text(&self.model),
                text(&self.summary_model),
                text(&self.base_url),
                text(&self.api_key),
                text(&self.effort),
                text(&self.context_window),
                text(&self.summary_context_window),
                text(&self.max_tokens),
            ),
            "chat_agent" => format!("{:?}", self.chat_kind()),
            "sub_sessions" => self
                .providers
                .iter()
                .map(|provider| {
                    format!(
                        "{:?}|{}|{}|{}|{:?}|{}",
                        provider.kind,
                        provider.label,
                        provider.command,
                        provider.model,
                        provider.account,
                        provider.skip_permissions,
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "slack" => format!(
                "{}\n{}\n{}\n{}",
                self.slack_on,
                text(&self.slack_owner),
                text(&self.slack_app_token),
                text(&self.slack_bot_token),
            ),
            "telegram" => format!(
                "{}\n{}\n{}",
                self.telegram_on,
                text(&self.telegram_owner),
                text(&self.telegram_token),
            ),
            "discord" => format!(
                "{}\n{}\n{}",
                self.discord_on,
                text(&self.discord_owner),
                text(&self.discord_token),
            ),
            "memory" => self.shown_search(cx),
            "assistant" => text(&self.name),
            "browser" => browser_file(&text(&self.browser_path)),
            "pc" => self.pcs.read(cx).typed_name(cx),
            _ => String::new(),
        }
    }
}

fn typed(field: &Entity<TextInput>, cx: &App) -> Option<String> {
    let text = field.read(cx).text().trim().to_owned();
    (!text.is_empty()).then_some(text)
}
