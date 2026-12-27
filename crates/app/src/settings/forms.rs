//! What the settings window's Slack, Telegram, Discord and model fields hold, checked and turned
//! into the settings they describe.

use dotori_connectors::llm::anthropic;
use dotori_connectors::llm::anthropic::DEFAULT_MAX_TOKENS;
use dotori_connectors::llm::anthropic::DEFAULT_MODEL;
use dotori_connectors::llm::anthropic::DEFAULT_SUMMARY_MODEL;
use dotori_core::carried::DEFAULT_CONTEXT_WINDOW;
use dotori_http::WebAddress;

use crate::words::words;

use super::DiscordSettings;
use super::ModelSettings;
use super::Provider;
use super::SlackSettings;
use super::TelegramSettings;

/// The Slack part of the settings window, each field already trimmed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SlackForm {
    pub(crate) on: bool,
    pub(crate) owner: Option<String>,
}

impl SlackForm {
    pub(crate) fn of(slack: Option<&SlackSettings>) -> Self {
        match slack {
            Some(slack) => Self {
                on: true,
                owner: slack.owner.clone(),
            },
            None => Self::default(),
        }
    }

    /// The Slack part this form asks for, or `None` when Slack is off.
    pub(crate) fn settings(&self) -> Result<Option<SlackSettings>, String> {
        if !self.on {
            return Ok(None);
        }
        let owner = self
            .owner
            .as_deref()
            .map(str::to_ascii_uppercase)
            .ok_or_else(|| {
                let said = &words().settings;
                (said.channel_missing)("Slack", &[said.missing_member_id])
            })?;
        if !(owner.starts_with('U') || owner.starts_with('W'))
            || owner.len() < 3
            || !owner
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Err(String::from(words().settings.slack_owner_shape));
        }
        Ok(Some(SlackSettings { owner: Some(owner) }))
    }
}

/// The Telegram part of the settings window, each field already trimmed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TelegramForm {
    pub(crate) on: bool,
    pub(crate) owner: Option<String>,
}

impl TelegramForm {
    pub(crate) fn of(telegram: Option<&TelegramSettings>) -> Self {
        match telegram {
            Some(telegram) => Self {
                on: true,
                owner: telegram.owner.map(|owner| owner.to_string()),
            },
            None => Self::default(),
        }
    }

    /// The Telegram part this form asks for, or `None` when Telegram is off.
    pub(crate) fn settings(&self) -> Result<Option<TelegramSettings>, String> {
        if !self.on {
            return Ok(None);
        }
        let owner = self
            .owner
            .as_deref()
            .ok_or_else(|| {
                let said = &words().settings;
                (said.channel_missing)("Telegram", &[said.missing_user_id])
            })?
            .parse::<i64>()
            .ok()
            .filter(|owner| *owner > 0)
            .ok_or(words().settings.telegram_owner_shape)?;
        Ok(Some(TelegramSettings { owner: Some(owner) }))
    }
}

/// The Discord part of the settings window, each field already trimmed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DiscordForm {
    pub(crate) on: bool,
    pub(crate) owner: Option<String>,
}

impl DiscordForm {
    pub(crate) fn of(discord: Option<&DiscordSettings>) -> Self {
        match discord {
            Some(discord) => Self {
                on: true,
                owner: discord.owner.clone(),
            },
            None => Self::default(),
        }
    }

    /// The Discord part this form asks for, or `None` when Discord is off.
    pub(crate) fn settings(&self) -> Result<Option<DiscordSettings>, String> {
        if !self.on {
            return Ok(None);
        }
        let owner = self.owner.as_deref().ok_or_else(|| {
            let said = &words().settings;
            (said.channel_missing)("Discord", &[said.missing_user_id])
        })?;
        if !discord_id(owner) {
            return Err(String::from(words().settings.discord_owner_shape));
        }
        Ok(Some(DiscordSettings {
            owner: Some(owner.to_owned()),
        }))
    }
}

pub(super) fn discord_id(id: &str) -> bool {
    (15..=21).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// What the settings window holds, each field already trimmed. A blank field means the default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Form {
    pub(crate) provider: Provider,
    pub(crate) model: Option<String>,
    pub(crate) summary_model: Option<String>,
    pub(crate) base_url: Option<String>,
    pub(crate) max_tokens: Option<u32>,
    pub(crate) context_window: Option<u32>,
    pub(crate) summary_context_window: Option<u32>,
    pub(crate) effort: Option<String>,
}

impl Form {
    pub(crate) fn of(settings: &ModelSettings) -> Self {
        match settings.clone() {
            ModelSettings::Anthropic {
                model,
                base_url,
                max_tokens,
                context_window,
                summary_context_window,
                effort,
                summary_model,
            } => Self {
                provider: Provider::Anthropic,
                model,
                summary_model,
                base_url,
                max_tokens,
                context_window,
                summary_context_window,
                effort,
            },
            ModelSettings::Openai {
                model,
                base_url,
                max_tokens,
                context_window,
                summary_context_window,
                effort,
                summary_model,
            } => Self {
                provider: Provider::Openai,
                model: Some(model),
                summary_model,
                base_url,
                max_tokens,
                context_window,
                summary_context_window,
                effort,
            },
            ModelSettings::OpenaiCompatible {
                base_url,
                model,
                max_tokens,
                context_window,
                summary_context_window,
                effort,
                summary_model,
            } => Self {
                provider: Provider::OpenaiCompatible,
                model: Some(model),
                summary_model,
                base_url: Some(base_url),
                max_tokens,
                context_window,
                summary_context_window,
                effort,
            },
        }
    }

    /// The context window the chat model takes while the setting is left unset.
    pub(crate) fn default_context_window(&self) -> u32 {
        match self.provider {
            Provider::Anthropic => {
                let chat = self.model.as_deref().unwrap_or(DEFAULT_MODEL);
                anthropic::default_context_window(chat).unwrap_or(DEFAULT_CONTEXT_WINDOW)
            }
            Provider::Openai | Provider::OpenaiCompatible => DEFAULT_CONTEXT_WINDOW,
        }
    }

    /// The context window the summary model takes while its setting is left unset.
    pub(crate) fn default_summary_context_window(&self) -> u32 {
        let chat = match self.provider {
            Provider::Anthropic => self.model.as_deref().unwrap_or(DEFAULT_MODEL),
            Provider::Openai | Provider::OpenaiCompatible => self.model.as_deref().unwrap_or(""),
        };
        let summary = match self.provider {
            Provider::Anthropic => self
                .summary_model
                .as_deref()
                .unwrap_or(DEFAULT_SUMMARY_MODEL),
            Provider::Openai | Provider::OpenaiCompatible => {
                self.summary_model.as_deref().unwrap_or(chat)
            }
        };
        if summary == chat {
            return self
                .context_window
                .unwrap_or_else(|| self.default_context_window());
        }
        match self.provider {
            Provider::Anthropic => {
                anthropic::default_context_window(summary).unwrap_or(DEFAULT_CONTEXT_WINDOW)
            }
            Provider::Openai | Provider::OpenaiCompatible => DEFAULT_CONTEXT_WINDOW,
        }
    }

    /// Whether the reply limit, or the one Anthropic applies when none is named, is larger than
    /// the context window.
    pub(crate) fn reply_exceeds_window(&self) -> bool {
        let reply = self
            .max_tokens
            .or((self.provider == Provider::Anthropic).then_some(DEFAULT_MAX_TOKENS));
        matches!((reply, self.context_window), (Some(reply), Some(window)) if reply > window)
    }

    /// The settings this form describes. A reply limit equal to the one Anthropic applies anyway
    /// is not kept.
    pub(crate) fn settings(self) -> Result<ModelSettings, String> {
        if self.provider != Provider::OpenaiCompatible
            && let Some(address) = &self.base_url
            && WebAddress::parse(address).is_err()
        {
            return Err(String::from(words().settings.key_address_not_https));
        }
        match self.provider {
            Provider::Anthropic => Ok(ModelSettings::Anthropic {
                model: self.model,
                base_url: self.base_url,
                max_tokens: self
                    .max_tokens
                    .filter(|tokens| *tokens != DEFAULT_MAX_TOKENS),
                context_window: self.context_window,
                summary_context_window: self.summary_context_window,
                effort: self.effort,
                summary_model: self.summary_model,
            }),
            Provider::Openai => match self.model {
                Some(model) => Ok(ModelSettings::Openai {
                    model,
                    base_url: self.base_url,
                    max_tokens: self.max_tokens,
                    context_window: self.context_window,
                    summary_context_window: self.summary_context_window,
                    effort: self.effort,
                    summary_model: self.summary_model,
                }),
                None => Err(String::from(words().settings.openai_needs_model)),
            },
            Provider::OpenaiCompatible => match (self.base_url, self.model) {
                (Some(base_url), Some(model)) => Ok(ModelSettings::OpenaiCompatible {
                    base_url,
                    model,
                    max_tokens: self.max_tokens,
                    context_window: self.context_window,
                    summary_context_window: self.summary_context_window,
                    effort: self.effort,
                    summary_model: self.summary_model,
                }),
                _ => Err(String::from(words().settings.openai_needs_address)),
            },
        }
    }
}
