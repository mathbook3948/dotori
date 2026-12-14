//! Every string the windows and the tray show, in each language. Each area keeps one table per
//! language of the same type, so a string missing from a language does not build. The rules the
//! strings follow are in Voice & Content Strategy of `DESIGN.md`.

mod chat;
mod common;
pub(crate) mod connectors;
mod memory;
mod onboarding;
mod pcs;
mod routines;
mod screen;
mod settings;
mod skills;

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
    pub(crate) routines: routines::Routines,
    pub(crate) connectors: connectors::Abouts,
    pub(crate) memory: memory::Memory,
    pub(crate) skills: skills::Skills,
}

static KOREAN: Words = Words {
    common: common::KOREAN,
    onboarding: onboarding::KOREAN,
    settings: settings::KOREAN,
    chat: chat::KOREAN,
    pcs: pcs::KOREAN,
    screen: screen::KOREAN,
    routines: routines::KOREAN,
    connectors: connectors::KOREAN,
    memory: memory::KOREAN,
    skills: skills::KOREAN,
};

static ENGLISH: Words = Words {
    common: common::ENGLISH,
    onboarding: onboarding::ENGLISH,
    settings: settings::ENGLISH,
    chat: chat::ENGLISH,
    pcs: pcs::ENGLISH,
    screen: screen::ENGLISH,
    routines: routines::ENGLISH,
    connectors: connectors::ENGLISH,
    memory: memory::ENGLISH,
    skills: skills::ENGLISH,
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

/// What one line says about a thing: its `sentences` one after another, then the bare `values`
/// they go with, such as a plan or a version, in parentheses. Empty pieces are left out.
pub(crate) fn facts(sentences: &[&str], values: &[&str]) -> String {
    let kept = |pieces: &[&str]| -> Vec<String> {
        pieces
            .iter()
            .filter(|piece| !piece.is_empty())
            .map(|piece| (*piece).to_owned())
            .collect()
    };
    let (sentences, values) = (kept(sentences).join(". "), kept(values).join(", "));
    match (sentences.is_empty(), values.is_empty()) {
        (_, true) => sentences,
        (true, false) => values,
        (false, false) => format!("{sentences} ({values})"),
    }
}

/// The strings in `language`.
pub(crate) fn of(language: Language) -> &'static Words {
    match language {
        Language::Korean => &KOREAN,
        Language::English => &ENGLISH,
    }
}

#[cfg(test)]
thread_local! {
    static SPOKEN: std::cell::Cell<Option<Language>> = const { std::cell::Cell::new(None) };
}

/// The strings in the language in use.
pub(crate) fn words() -> &'static Words {
    #[cfg(test)]
    if let Some(language) = SPOKEN.with(std::cell::Cell::get) {
        return of(language);
    }
    of(language::current())
}

/// Makes this test thread speak `language`, whatever the locale, and gives its strings.
#[cfg(test)]
pub(crate) fn speak(language: Language) -> &'static Words {
    SPOKEN.with(|spoken| spoken.set(Some(language)));
    of(language)
}

#[cfg(test)]
#[path = "words.test.rs"]
mod tests;
