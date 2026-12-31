//! Finding what a part still lacks and the note that says so.

use std::path::Path;

use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;

use crate::settings::LARGEST_CONTEXT_WINDOW;
use crate::settings::LARGEST_MAX_TOKENS;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::words::words;

use super::Gap;
use super::SettingsView;
use super::fields::typed_count;
use super::search;
use crate::settings::choices::browser_file;

impl SettingsView {
    pub(super) fn gaps(&self, parts: &[&str], cx: &Context<Self>) -> Vec<Gap> {
        let said = &words().settings;
        let [
            _,
            (app, app_name),
            (bot, bot_name),
            (telegram, telegram_name),
            (discord, discord_name),
        ] = self.secrets();
        let empty = |input: &Entity<TextInput>| input.read(cx).text().trim().is_empty();
        let no_token = |input: &Entity<TextInput>, name: &str| {
            empty(input) && !self.kept.iter().any(|kept| kept == name)
        };
        let shape = |part: &str| match part {
            "slack" => self.slack_form(cx).settings().err(),
            "telegram" => self.telegram_form(cx).settings().err(),
            _ => self.discord_form(cx).settings().err(),
        };
        let channels = [
            (
                "slack",
                "Slack",
                self.slack_on,
                vec![
                    (app, no_token(app, app_name), said.missing_app_token),
                    (bot, no_token(bot, bot_name), said.missing_bot_token),
                    (
                        &self.slack_owner,
                        empty(&self.slack_owner),
                        said.missing_member_id,
                    ),
                ],
                &self.slack_owner,
            ),
            (
                "telegram",
                "Telegram",
                self.telegram_on,
                vec![
                    (
                        telegram,
                        no_token(telegram, telegram_name),
                        said.missing_bot_token,
                    ),
                    (
                        &self.telegram_owner,
                        empty(&self.telegram_owner),
                        said.missing_user_id,
                    ),
                ],
                &self.telegram_owner,
            ),
            (
                "discord",
                "Discord",
                self.discord_on,
                vec![
                    (
                        discord,
                        no_token(discord, discord_name),
                        said.missing_bot_token,
                    ),
                    (
                        &self.discord_owner,
                        empty(&self.discord_owner),
                        said.missing_user_id,
                    ),
                ],
                &self.discord_owner,
            ),
        ];
        let mut gaps = Vec::new();
        if parts.contains(&"browser") {
            let typed = browser_file(self.browser_path.read(cx).text());
            let path = Path::new(&typed);
            if !typed.is_empty() && !(path.is_absolute() && path.is_file()) {
                gaps.push(Gap {
                    part: "browser",
                    fields: vec![self.browser_path.entity_id()],
                    words: SharedString::new_static(said.browser_not_a_file),
                });
            }
        }
        if parts.contains(&"model") {
            let counts = [
                (&self.context_window, LARGEST_CONTEXT_WINDOW),
                (&self.summary_context_window, LARGEST_CONTEXT_WINDOW),
                (&self.max_tokens, LARGEST_MAX_TOKENS),
            ];
            let mut unreadable = false;
            for (input, largest) in counts {
                if typed_count(input, largest, cx).is_err() {
                    unreadable = true;
                    gaps.push(Gap {
                        part: "model",
                        fields: vec![input.entity_id()],
                        words: SharedString::from((said.capacity_range)(largest)),
                    });
                }
            }
            if !unreadable && self.form(cx).reply_exceeds_window() {
                gaps.push(Gap {
                    part: "model",
                    fields: vec![self.max_tokens.entity_id(), self.context_window.entity_id()],
                    words: SharedString::from(said.reply_exceeds_window),
                });
            }
        }
        if parts.contains(&"memory")
            && self.embedding.by == search::SearchBy::Api
            && self.typed_dimensions(cx).is_err()
        {
            gaps.push(Gap {
                part: "memory",
                fields: vec![self.embedding.dimensions.entity_id()],
                words: SharedString::from(said.whole_number),
            });
        }
        for (part, name, on, fields, owner) in channels {
            if !on || !parts.contains(&part) {
                continue;
            }
            let missing: Vec<_> = fields.into_iter().filter(|(_, gone, _)| *gone).collect();
            if !missing.is_empty() {
                let named: Vec<&str> = missing.iter().map(|(_, _, named)| *named).collect();
                gaps.push(Gap {
                    part,
                    fields: missing
                        .iter()
                        .map(|(input, _, _)| input.entity_id())
                        .collect(),
                    words: SharedString::from((said.channel_missing)(name, &named)),
                });
            } else if let Some(error) = shape(part) {
                gaps.push(Gap {
                    part,
                    fields: vec![owner.entity_id()],
                    words: SharedString::from(error),
                });
            }
        }
        gaps
    }

    pub(super) fn alarmed(&self, input: &Entity<TextInput>) -> bool {
        self.gaps
            .iter()
            .any(|gap| gap.fields.contains(&input.entity_id()))
    }

    pub(super) fn missing_note(&self, part: &str) -> Option<form::Note> {
        let gap = self.gaps.iter().find(|gap| gap.part == part)?;
        Some(form::alarm(prose(&gap.words)))
    }

    pub(super) fn missing_line(&self, theme: &Theme, part: &str) -> Option<Div> {
        let gap = self.gaps.iter().find(|gap| gap.part == part)?;
        Some(
            div()
                .text_xs()
                .text_color(theme.danger)
                .child(prose(&gap.words)),
        )
    }
}
