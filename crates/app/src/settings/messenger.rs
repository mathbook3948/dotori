//! The messengers the owner can talk to the assistant through: what each one needs and how the
//! settings say it.

use crate::words::Linked;
use crate::words::words;

use super::DISCORD_KEY;
use super::DiscordForm;
use super::SLACK_APP_KEY;
use super::SLACK_BOT_KEY;
use super::Settings;
use super::SlackForm;
use super::TELEGRAM_KEY;
use super::TelegramForm;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Messenger {
    Slack,
    Telegram,
    Discord,
}

/// A token a messenger needs: what the vault keeps it under, its label, how it begins, and what
/// a sentence that asks for it calls it.
pub(crate) struct Token {
    pub(crate) name: &'static str,
    pub(crate) label: &'static str,
    pub(crate) example: &'static str,
    pub(crate) missing: &'static str,
}

impl Messenger {
    pub(crate) const ALL: [Self; 3] = [Self::Slack, Self::Telegram, Self::Discord];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Slack => "slack",
            Self::Telegram => "telegram",
            Self::Discord => "discord",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Slack => "Slack",
            Self::Telegram => "Telegram",
            Self::Discord => "Discord",
        }
    }

    pub(crate) fn about(self) -> String {
        let said = &words().settings;
        match self {
            Self::Slack => (said.slack_about)(),
            Self::Telegram => (said.telegram_about)(),
            Self::Discord => (said.discord_about)(),
        }
    }

    /// What the owner does in the messenger first.
    pub(crate) fn steps(self) -> &'static [Linked] {
        let said = &words().settings;
        match self {
            Self::Slack => said.slack_steps,
            Self::Telegram => said.telegram_steps,
            Self::Discord => said.discord_steps,
        }
    }

    pub(crate) fn owner_label(self) -> &'static str {
        let said = &words().settings;
        match self {
            Self::Slack => said.slack_owner,
            Self::Telegram => said.telegram_owner,
            Self::Discord => said.discord_owner,
        }
    }

    /// Where the owner finds their own id.
    pub(crate) fn owner_hint(self) -> Linked {
        let said = &words().settings;
        match self {
            Self::Slack => said.slack_owner_hint,
            Self::Telegram => said.telegram_owner_hint,
            Self::Discord => said.discord_owner_hint,
        }
    }

    pub(crate) fn owner_example(self) -> &'static str {
        match self {
            Self::Slack => "U012AB3CD",
            Self::Telegram => "123456789",
            Self::Discord => "123456789012345678",
        }
    }

    pub(crate) fn owner_missing(self) -> &'static str {
        let said = &words().settings;
        match self {
            Self::Slack => said.missing_member_id,
            Self::Telegram | Self::Discord => said.missing_user_id,
        }
    }

    pub(crate) fn tokens(self) -> Vec<Token> {
        let said = &words().settings;
        let bot = |name, example| Token {
            name,
            label: said.bot_token,
            example,
            missing: said.missing_bot_token,
        };
        match self {
            Self::Slack => vec![
                Token {
                    name: SLACK_APP_KEY,
                    label: said.app_token,
                    example: "xapp-…",
                    missing: said.missing_app_token,
                },
                bot(SLACK_BOT_KEY, "xoxb-…"),
            ],
            Self::Telegram => vec![bot(TELEGRAM_KEY, "")],
            Self::Discord => vec![bot(DISCORD_KEY, "")],
        }
    }

    /// The owner's id in `settings`, or `None` while the messenger is off.
    pub(crate) fn owner(self, settings: &Settings) -> Option<String> {
        let (on, owner) = match self {
            Self::Slack => {
                let form = SlackForm::of(settings.slack.as_ref());
                (form.on, form.owner)
            }
            Self::Telegram => {
                let form = TelegramForm::of(settings.telegram.as_ref());
                (form.on, form.owner)
            }
            Self::Discord => {
                let form = DiscordForm::of(settings.discord.as_ref());
                (form.on, form.owner)
            }
        };
        on.then(|| owner.unwrap_or_default())
    }

    /// Turns the messenger on for `owner` in `settings`, or off for none.
    pub(crate) fn turn(self, settings: &mut Settings, owner: Option<&str>) -> Result<(), String> {
        let on = owner.is_some();
        let owner = owner
            .filter(|owner| !owner.is_empty())
            .map(ToOwned::to_owned);
        match self {
            Self::Slack => settings.slack = SlackForm { on, owner }.settings()?,
            Self::Telegram => settings.telegram = TelegramForm { on, owner }.settings()?,
            Self::Discord => settings.discord = DiscordForm { on, owner }.settings()?,
        }
        Ok(())
    }
}
