//! What the windows call the assistant and how its character is dressed, from the settings. Every
//! window of this process reads the same choice, and the windows, the tray and the daemon follow
//! the settings when they change.

use std::path::Path;
#[cfg(not(test))]
use std::sync::RwLock;

use dotori_link::window::Persona;

use crate::character::Character;
use crate::language::Language;
use crate::settings::AssistantSettings;
use crate::settings::Settings;
use crate::settings::WindowSettings;

/// The assistant as the windows show it, and how the windows themselves are dressed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) name: Option<String>,
    pub(crate) character: Character,
    pub(crate) window: WindowSettings,
}

/// A Korean particle after the assistant's name, which changes with the sound the name ends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Particle {
    Subject,
    Object,
    With,
    Of,
    Is,
}

#[cfg(not(test))]
static CHOSEN: RwLock<Option<Identity>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    static CHOSEN: std::cell::RefCell<Option<Identity>> = const { std::cell::RefCell::new(None) };
}

impl Identity {
    /// The assistant as the settings at `settings` name and dress it.
    pub(crate) fn read(settings: &Path) -> Self {
        Settings::load(settings)
            .map(Self::of)
            .unwrap_or_else(|_| Self::of(Settings::default()))
    }

    /// The assistant as `settings` name and dress it.
    pub(crate) fn of(settings: Settings) -> Self {
        let window = settings.window.unwrap_or_default();
        let assistant = settings.assistant;
        Self {
            name: Some(AssistantSettings::name_of(assistant.as_ref())),
            character: assistant
                .and_then(|assistant| assistant.character)
                .unwrap_or_default(),
            window,
        }
    }
}

impl Identity {
    /// The assistant as windows on other devices are told it, speaking `language`.
    pub(crate) fn persona(&self, language: Language) -> Persona {
        Persona {
            language: language.code().to_owned(),
            name: self
                .name
                .clone()
                .unwrap_or_else(|| AssistantSettings::name_of(None)),
            kind: self.character.kind.name().to_owned(),
            texture: self.character.texture.name().to_owned(),
            body: self.character.body.name().to_owned(),
            top: self.character.top.name().to_owned(),
            theme: self.window.theme.clone().unwrap_or_default(),
            look: self.window.look.clone().unwrap_or_default(),
        }
    }
}

#[cfg(not(test))]
fn chosen<T>(read: impl FnOnce(Option<&Identity>) -> T) -> T {
    read(CHOSEN.read().expect("unpoisoned").as_ref())
}

#[cfg(test)]
fn chosen<T>(read: impl FnOnce(Option<&Identity>) -> T) -> T {
    CHOSEN.with(|chosen| read(chosen.borrow().as_ref()))
}

#[cfg(not(test))]
fn keep(identity: Identity) {
    *CHOSEN.write().expect("unpoisoned") = Some(identity);
}

#[cfg(test)]
fn keep(identity: Identity) {
    CHOSEN.with(|chosen| *chosen.borrow_mut() = Some(identity));
}

/// Makes `identity` the one every window shows. Says whether it changed.
pub(crate) fn choose(identity: Identity) -> bool {
    if chosen(|chosen| chosen == Some(&identity)) {
        return false;
    }
    keep(identity);
    true
}

/// What the windows call the assistant.
pub(crate) fn name() -> String {
    chosen(|chosen| chosen.and_then(|chosen| chosen.name.clone()))
        .unwrap_or_else(|| AssistantSettings::name_of(None))
}

/// The assistant's character as the owner dressed it.
pub(crate) fn character() -> Character {
    chosen(|chosen| chosen.map(|chosen| chosen.character)).unwrap_or_default()
}

/// The assistant every window shows, as windows on other devices are told it.
pub(crate) fn persona() -> Persona {
    Identity {
        name: Some(name()),
        character: character(),
        window: chosen(|chosen| chosen.map(|chosen| chosen.window.clone())).unwrap_or_default(),
    }
    .persona(crate::language::chosen())
}

/// The assistant's name followed by `particle`, such as "Dotori가", "별을" or "Dotori예요".
pub(crate) fn called(particle: Particle) -> String {
    followed(&name(), particle)
}

/// `name` with `particle` after it, chosen by how the name ends when read aloud.
pub(crate) fn followed(name: &str, particle: Particle) -> String {
    let closed = ends_closed(name);
    let after = match (particle, closed) {
        (Particle::Subject, true) => "이",
        (Particle::Subject, false) => "가",
        (Particle::Object, true) => "을",
        (Particle::Object, false) => "를",
        (Particle::With, true) => "과",
        (Particle::With, false) => "와",
        (Particle::Of, _) => "의",
        (Particle::Is, true) => "이에요",
        (Particle::Is, false) => "예요",
    };
    format!("{name}{after}")
}

/// Whether `name`, read aloud in Korean, ends on a final consonant.
pub(crate) fn ends_closed(name: &str) -> bool {
    let lower = name
        .trim_end_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    let Some(last) = lower.chars().last() else {
        return false;
    };
    if lower.chars().count() == 1 && last.is_ascii_alphabetic() {
        return matches!(last, 'l' | 'm' | 'n' | 'r');
    }
    match last {
        '가'..='힣' => (u32::from(last) - u32::from('가')) % 28 != 0,
        '0' | '1' | '3' | '6' | '7' | '8' => true,
        'l' | 'm' | 'n' | 'b' | 'p' | 't' | 'k' => true,
        'g' => lower.ends_with("ng"),
        'e' => lower.ends_with("ne") || lower.ends_with("me"),
        _ => false,
    }
}

#[cfg(test)]
#[path = "identity.test.rs"]
mod tests;
