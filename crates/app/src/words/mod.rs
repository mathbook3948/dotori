//! Every string the windows and the tray show, in each language. Each area keeps one table per
//! language of the same type, so a string missing from a language does not build. The rules the
//! strings follow are in Voice & Content Strategy of `DESIGN.md`.

mod chat;
mod common;
pub(crate) mod connectors;
mod memory;
mod onboarding;
mod pcs;
pub(crate) mod removals;
mod routines;
mod screen;
#[cfg(target_os = "linux")]
mod server;
mod settings;
mod skills;
pub(crate) mod usage;

use crate::language;
use crate::language::Language;

/// The strings of every area in one language.
#[derive(Debug)]
pub(crate) struct Words {
    pub(crate) common: common::Common,
    pub(crate) onboarding: onboarding::Onboarding,
    pub(crate) settings: settings::Settings,
    pub(crate) chat: chat::Chat,
    pub(crate) pcs: pcs::Pcs,
    pub(crate) screen: screen::Screen,
    #[cfg(target_os = "linux")]
    pub(crate) server: server::Server,
    pub(crate) routines: routines::Routines,
    pub(crate) connectors: connectors::Abouts,
    pub(crate) memory: memory::Memory,
    pub(crate) skills: skills::Skills,
    pub(crate) usage: usage::Usage,
    pub(crate) removals: removals::Removals,
}

static KOREAN: Words = Words {
    common: common::KOREAN,
    onboarding: onboarding::KOREAN,
    settings: settings::KOREAN,
    chat: chat::KOREAN,
    pcs: pcs::KOREAN,
    screen: screen::KOREAN,
    #[cfg(target_os = "linux")]
    server: server::KOREAN,
    routines: routines::KOREAN,
    connectors: connectors::KOREAN,
    memory: memory::KOREAN,
    skills: skills::KOREAN,
    usage: usage::KOREAN,
    removals: removals::KOREAN,
};

static ENGLISH: Words = Words {
    common: common::ENGLISH,
    onboarding: onboarding::ENGLISH,
    settings: settings::ENGLISH,
    chat: chat::ENGLISH,
    pcs: pcs::ENGLISH,
    screen: screen::ENGLISH,
    #[cfg(target_os = "linux")]
    server: server::ENGLISH,
    routines: routines::ENGLISH,
    connectors: connectors::ENGLISH,
    memory: memory::ENGLISH,
    skills: skills::ENGLISH,
    usage: usage::ENGLISH,
    removals: removals::ENGLISH,
};

/// A piece of [`Linked`] words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bit {
    Said(&'static str),
    /// An address written without `https://`, shown as written and opened as that page.
    Address(&'static str),
    /// A name the owner sees, such as `@BotFather`, that opens `page`.
    Named {
        shown: &'static str,
        page: &'static str,
    },
}

impl Bit {
    /// The words the owner sees.
    pub(crate) fn shown(self) -> &'static str {
        match self {
            Bit::Said(words) | Bit::Address(words) => words,
            Bit::Named { shown, .. } => shown,
        }
    }

    /// The page this piece opens, when it is a link.
    pub(crate) fn page(self) -> Option<String> {
        match self {
            Bit::Said(_) => None,
            Bit::Address(address) => Some(format!("https://{address}")),
            Bit::Named { page, .. } => Some(page.to_owned()),
        }
    }
}

/// Words that name pages the owner opens from them, such as where to make a bot.
pub(crate) type Linked = &'static [Bit];

/// What one line says about a thing: the `said` sentence, then the bare `values` it goes with,
/// such as a plan or a version, in parentheses. Empty pieces are left out.
pub(crate) fn facts(said: &str, values: &[&str]) -> String {
    let values: Vec<&str> = values
        .iter()
        .copied()
        .filter(|value| !value.is_empty())
        .collect();
    match (said.is_empty(), values.is_empty()) {
        (_, true) => said.to_owned(),
        (true, false) => values.join(", "),
        (false, false) => format!("{said} ({})", values.join(", ")),
    }
}

/// The strings in `language`.
pub(crate) fn of(language: Language) -> &'static Words {
    match language {
        Language::Korean => &KOREAN,
        Language::English => &ENGLISH,
    }
}

/// The strings in the language in use.
pub(crate) fn words() -> &'static Words {
    of(language::current())
}

/// Makes this test thread speak `language`, whatever the locale, and gives its strings.
#[cfg(test)]
pub(crate) fn speak(language: Language) -> &'static Words {
    language::choose(language);
    of(language)
}

#[cfg(test)]
#[path = "words.test.rs"]
mod tests;
