//! The groups, sections and parts the settings window is made of, with their names and icons.

use gpui::Div;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::icons::BARS_ICON;
use crate::window::icons::BUBBLE_ICON;
use crate::window::icons::CHIP_ICON;
use crate::window::icons::INFO_ICON;
use crate::window::icons::LOCK_ICON;
use crate::window::icons::PERSON_ICON;
use crate::window::icons::PLUG_ICON;
use crate::window::icons::RUNNER_ICON;
use crate::window::icons::SCREEN_ICON;
use crate::window::icons::SLIDERS_ICON;
use crate::window::theme::Theme;
use crate::words::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Assistant,
    Ai,
    Connections,
    About,
}

impl Group {
    fn label(self) -> Option<String> {
        let said = &words().settings;
        match self {
            Self::Assistant => Some((said.group_assistant)()),
            Self::Ai => Some(said.group_ai.to_owned()),
            Self::Connections => Some(said.group_connections.to_owned()),
            Self::About => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Profile,
    General,
    Model,
    SubSessions,
    Usage,
    Messengers,
    Connectors,
    Vault,
    Pcs,
    About,
}

impl Section {
    pub(super) const ALL: [Self; 10] = [
        Self::Profile,
        Self::General,
        Self::Model,
        Self::SubSessions,
        Self::Usage,
        Self::Messengers,
        Self::Connectors,
        Self::Vault,
        Self::Pcs,
        Self::About,
    ];

    pub(super) fn group(self) -> Group {
        match self {
            Self::Profile | Self::General => Group::Assistant,
            Self::Model | Self::SubSessions | Self::Usage => Group::Ai,
            Self::Messengers | Self::Connectors | Self::Vault | Self::Pcs => Group::Connections,
            Self::About => Group::About,
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::General => "general",
            Self::Model => "model",
            Self::SubSessions => "sub-sessions",
            Self::Usage => "usage",
            Self::Messengers => "messengers",
            Self::Connectors => "connectors",
            Self::Pcs => "pcs",
            Self::Vault => "vault",
            Self::About => "about",
        }
    }

    pub(super) fn label(self) -> &'static str {
        let all = words();
        match self {
            Self::Profile => all.settings.profile,
            Self::General => all.settings.general,
            Self::Model => all.settings.models,
            Self::SubSessions => all.settings.sub_sessions,
            Self::Usage => all.usage.title,
            Self::Messengers => all.settings.messengers,
            Self::Connectors => all.settings.connectors_title,
            Self::Pcs => all.pcs.title,
            Self::Vault => all.settings.vault_title,
            Self::About => all.settings.about,
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Profile => PERSON_ICON,
            Self::General => SLIDERS_ICON,
            Self::Model => CHIP_ICON,
            Self::SubSessions => RUNNER_ICON,
            Self::Usage => BARS_ICON,
            Self::Messengers => BUBBLE_ICON,
            Self::Connectors => PLUG_ICON,
            Self::Pcs => SCREEN_ICON,
            Self::Vault => LOCK_ICON,
            Self::About => INFO_ICON,
        }
    }
}

/// One part of the settings, which a section shows as a block and a link can lead to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Identity,
    Look,
    Language,
    Zone,
    ChecksIn,
    Browser,
    Login,
    Commands,
    Backup,
    Model,
    SubSessions,
    Search,
    Slack,
    Telegram,
    Discord,
    Connectors,
    Instructions,
    Pcs,
    Apps,
    Vault,
    Usage,
    About,
}

impl Part {
    pub(super) const ALL: [Self; 22] = [
        Self::Identity,
        Self::Instructions,
        Self::Look,
        Self::Language,
        Self::Zone,
        Self::ChecksIn,
        Self::Browser,
        Self::Login,
        Self::Commands,
        Self::Backup,
        Self::Model,
        Self::SubSessions,
        Self::Usage,
        Self::Search,
        Self::Slack,
        Self::Telegram,
        Self::Discord,
        Self::Connectors,
        Self::Pcs,
        Self::Apps,
        Self::Vault,
        Self::About,
    ];

    pub(super) fn is_rows(self) -> bool {
        matches!(
            self,
            Self::Identity
                | Self::Instructions
                | Self::Look
                | Self::Language
                | Self::Zone
                | Self::ChecksIn
                | Self::Browser
                | Self::Login
                | Self::Commands
                | Self::Backup
                | Self::Slack
                | Self::Telegram
                | Self::Discord
        )
    }

    pub(super) fn draws_own(self) -> bool {
        matches!(
            self,
            Self::Model
                | Self::Search
                | Self::SubSessions
                | Self::Connectors
                | Self::Pcs
                | Self::Apps
                | Self::Vault
                | Self::Usage
                | Self::About
        )
    }

    pub(super) fn section(self) -> Section {
        match self {
            Self::Identity | Self::Instructions => Section::Profile,
            Self::Look
            | Self::Language
            | Self::Zone
            | Self::ChecksIn
            | Self::Browser
            | Self::Login
            | Self::Commands
            | Self::Backup => Section::General,
            Self::Model | Self::Search => Section::Model,
            Self::SubSessions => Section::SubSessions,
            Self::Usage => Section::Usage,
            Self::Slack | Self::Telegram | Self::Discord => Section::Messengers,
            Self::Connectors => Section::Connectors,
            Self::Pcs | Self::Apps => Section::Pcs,
            Self::Vault => Section::Vault,
            Self::About => Section::About,
        }
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Identity => "part-identity",
            Self::Look => "part-look",
            Self::Language => "part-language",
            Self::Zone => "part-zone",
            Self::ChecksIn => "part-checks-in",
            Self::Browser => "part-browser",
            Self::Model => "part-model",
            Self::SubSessions => "part-sub-sessions",
            Self::Slack => "part-slack",
            Self::Telegram => "part-telegram",
            Self::Discord => "part-discord",
            Self::Connectors => "part-connectors",
            Self::Search => "part-search",
            Self::Instructions => "part-instructions",
            Self::Pcs => "part-pcs",
            Self::Apps => "part-apps",
            Self::Vault => "part-vault",
            Self::Login => "part-login",
            Self::Commands => "part-commands",
            Self::Backup => "part-backup",
            Self::Usage => "part-usage",
            Self::About => "part-about",
        }
    }
}

pub(super) fn group_name(group: Group, theme: &Theme) -> Div {
    let named = div().debug_selector(move || format!("group-{group:?}"));
    match group.label() {
        Some(label) => named
            .px_3()
            .pt(px(12.))
            .pb_1()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(theme.muted)
            .child(label),
        None => named.mx_3().my(px(12.)).h(px(1.)).bg(theme.line),
    }
}
