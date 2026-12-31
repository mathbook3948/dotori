//! The owner's instructions: what the assistant always keeps, such as how it talks and what it
//! calls the owner. They are the `instructions` part of the settings, one block in the owner's
//! own words, and go to the other PCs like the other shared parts. The main session gets them
//! after its system prompt with every request, and after them the ones the owner wrote for the
//! topic it answers in. The owner changes the block in the settings window and a topic's own in the
//! topic's menu, and the main session changes one part of either only right after the owner spoke.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_core::lock::locked;
use serde::Deserialize;
use serde_json::Value;

use crate::settings;
use crate::settings::Settings;
use crate::topics::DEFAULT_PLACE;
use crate::topics::Topics;
use crate::words::words;

/// The name of the settings part the instructions are kept in.
pub(crate) const PART: &str = "instructions";
/// The most characters the instructions take.
pub(crate) const MAX_LENGTH: usize = 2000;

/// Why the instructions were not changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Empty,
    TooLong,
    NotFound,
    Ambiguous,
    /// The topic they are for is gone.
    NoTopic,
    /// The settings could not be read or written.
    Unsaved(String),
}

impl Refused {
    /// Why the owner's change did not take, in words for the owner.
    pub(crate) fn worded(&self) -> String {
        match self {
            Self::TooLong => (words().settings.instruction_too_long)(MAX_LENGTH),
            Self::Unsaved(error) => error.clone(),
            Self::Empty | Self::NotFound | Self::Ambiguous | Self::NoTopic => String::new(),
        }
    }

    fn told(&self) -> String {
        match self {
            Self::Empty => String::from("`to` is required"),
            Self::TooLong => {
                format!("the owner's instructions fit in {MAX_LENGTH} characters")
            }
            Self::NotFound => {
                String::from("no part of the owner's instructions reads exactly that")
            }
            Self::Ambiguous => String::from("that part appears more than once"),
            Self::NoTopic => String::from("that channel is not there any more"),
            Self::Unsaved(error) => error.clone(),
        }
    }
}

/// The instructions another dotori kept as one line each, read as one block.
pub(crate) fn from_json<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Block(String),
        Lines(Vec<String>),
    }
    Ok(match Option::<Kept>::deserialize(deserializer)? {
        Some(Kept::Block(block)) => block,
        Some(Kept::Lines(lines)) => lines.join("\n"),
        None => String::new(),
    })
}

/// `text` with the characters that open, close or quote markup written as entities, to set it
/// inside a prompt's tags.
pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `text` as one line: line breaks and other control characters become spaces, and the ends
/// are trimmed.
pub(crate) fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn clean(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect()
}

fn tidy(text: &str) -> String {
    clean(text).trim().to_owned()
}

/// `text` as it is kept, unless it is longer than instructions may be.
pub(crate) fn checked(text: &str) -> Result<String, Refused> {
    let block = tidy(text);
    if block.chars().count() > MAX_LENGTH {
        return Err(Refused::TooLong);
    }
    Ok(block)
}

fn change<T>(
    path: &Path,
    work: impl FnOnce(&mut String) -> Result<T, Refused>,
) -> Result<T, Refused> {
    Settings::change_part(path, PART, |settings| {
        let mut kept = settings.instructions.clone();
        let done = work(&mut kept)?;
        settings.instructions = kept;
        Ok(done)
    })
    .map_err(Refused::Unsaved)?
}

/// The instructions kept in the settings at `path`.
pub(crate) fn read(path: &Path) -> Result<String, String> {
    Settings::load(path).map(|settings| settings.instructions)
}

/// Keeps `text`, which the owner wrote from the instructions `base`, at `path`, and returns what
/// is kept. When the instructions there changed since `base`, the lines added there are kept
/// after `text`, and the lines removed there that the owner left as they were go.
pub(crate) fn save_from(path: &Path, base: &str, text: &str) -> Result<String, Refused> {
    checked(text)?;
    change(path, |kept| {
        let block = checked(&merged(base, kept, text))?;
        kept.clone_from(&block);
        Ok(block)
    })
}

/// What is kept once the owner wrote `typed` over `base` while the instructions became `now`: both
/// changes, or only what the owner wrote when the two together are too long.
pub(crate) fn rewritten(base: &str, now: &str, typed: &str) -> Result<String, Refused> {
    let typed = checked(typed)?;
    Ok(checked(&merged(base, now, &typed)).unwrap_or(typed))
}

fn merged(base: &str, now: &str, typed: &str) -> String {
    if now == base {
        return typed.to_owned();
    }
    let base: Vec<&str> = base.lines().collect();
    let now: Vec<&str> = now.lines().collect();
    let typed: Vec<&str> = typed.lines().collect();
    let mut lines: Vec<&str> = typed
        .iter()
        .copied()
        .filter(|line| line.trim().is_empty() || !base.contains(line) || now.contains(line))
        .collect();
    lines.extend(
        now.iter().copied().filter(|line| {
            !line.trim().is_empty() && !base.contains(line) && !typed.contains(line)
        }),
    );
    lines.join("\n")
}

#[derive(Clone, Copy, Debug)]
struct Edit<'a> {
    from: &'a str,
    to: &'a str,
}

impl<'a> Edit<'a> {
    fn asked(input: &'a Value) -> Result<Self, String> {
        let from = input
            .get("from")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let to = input
            .get("to")
            .and_then(Value::as_str)
            .ok_or("`to` is required")?;
        Ok(Self { from, to })
    }

    fn made(self, kept: &str) -> Result<String, Refused> {
        let (from, to) = (clean(self.from), clean(self.to));
        let next = if from.trim().is_empty() {
            if to.trim().is_empty() {
                return Err(Refused::Empty);
            }
            if kept.is_empty() {
                to
            } else {
                format!("{kept}\n{to}")
            }
        } else {
            match kept.matches(from.as_str()).count() {
                0 => return Err(Refused::NotFound),
                1 => replaced(kept, &from, &to),
                _ => return Err(Refused::Ambiguous),
            }
        };
        checked(&next)
    }
}

fn replaced(kept: &str, from: &str, to: &str) -> String {
    let alone = to.trim().is_empty()
        && !from.contains('\n')
        && kept.lines().any(|line| line.trim() == from.trim());
    if alone {
        return kept
            .lines()
            .filter(|line| !line.contains(from))
            .collect::<Vec<_>>()
            .join("\n");
    }
    kept.replacen(from, to, 1)
}

/// Changes the one part of the instructions at `path` that reads `from` into `to`. An empty
/// `from` adds `to` after what is there, and an empty `to` removes the part, with its line when
/// the part was all the line held.
pub(crate) fn edit(path: &Path, from: &str, to: &str) -> Result<(), Refused> {
    let edit = Edit { from, to };
    change(path, |kept| {
        *kept = edit.made(kept)?;
        Ok(())
    })
}

/// Changes the instructions for every topic as a tool call asks. Says what came of it, for the
/// model. When the part to change is not there or is there more than once, the refusal lists the
/// instructions, for the model to try again.
pub(crate) fn edit_told(path: &Path, input: &Value) -> Result<String, String> {
    let Edit { from, to } = Edit::asked(input)?;
    match edit(path, from, to) {
        Ok(()) => Ok(String::from("Kept as the owner's instructions.")),
        Err(refused) => Err(refused_told(
            &refused,
            || read(path),
            "The owner has no instructions that hold in every channel.",
        )),
    }
}

/// [`edit_told`] for the instructions of the topic `here` alone, which the owner knows as `name`.
pub(crate) fn edit_topic_told(
    topics: &Topics,
    here: Option<&str>,
    name: &str,
    input: &Value,
    now: i64,
) -> Result<String, String> {
    let edit = Edit::asked(input)?;
    let name = Value::from(name);
    match topics.change_instructions(here, now, |kept| edit.made(kept)) {
        Ok(_) => Ok(format!(
            "Kept as the instructions of the channel {name} alone."
        )),
        Err(refused) => Err(refused_told(
            &refused,
            || topics.instructions(here),
            &format!("The channel {name} has no instructions of its own."),
        )),
    }
}

fn refused_told(
    refused: &Refused,
    read: impl FnOnce() -> Result<String, String>,
    none: &str,
) -> String {
    let said = match refused {
        Refused::NotFound => "No part reads exactly that. Give one of its parts as it is written:",
        Refused::Ambiguous => {
            "That part appears more than once. Give more of the words around it, as they are \
             written:"
        }
        _ => return refused.told(),
    };
    match read() {
        Ok(kept) if kept.is_empty() => none.to_owned(),
        Ok(kept) => format!("{said}\n{kept}"),
        Err(error) => error,
    }
}

/// What the main session is told after its system prompt, or `None` while there are no
/// instructions.
pub(crate) fn attached(block: &str) -> Option<String> {
    let block = tidy(block);
    if block.is_empty() {
        return None;
    }
    Some(format!(
        "The owner's instructions, in the owner's own words. They hold until the owner changes \
         them. To change them, use `edit_instructions` without `topic` when the owner asks.\n{block}"
    ))
}

fn attached_here(block: &str, here: Option<&str>) -> Option<String> {
    let block = tidy(block);
    if block.is_empty() {
        return None;
    }
    Some(format!(
        "The owner's instructions for this channel alone, in the owner's own words. They add to \
         the owner's instructions for every channel and win where the two differ. \
         To change them, use `edit_instructions` with `topic` {} when the owner asks.\n{block}",
        Value::from(here.unwrap_or(DEFAULT_PLACE))
    ))
}

/// Reads the instructions for each request of the main session, again only after the settings
/// changed, so a request carries the same words until the instructions change.
#[derive(Debug)]
pub(crate) struct Attach {
    settings: PathBuf,
    topics: Arc<Topics>,
    shown: Mutex<Option<(i64, Option<String>)>>,
}

impl Attach {
    pub(crate) fn new(settings: PathBuf, topics: Arc<Topics>) -> Self {
        Self {
            settings,
            topics,
            shown: Mutex::new(None),
        }
    }

    /// The name of the channel `named` by its name or id.
    pub(crate) fn channel_named(&self, named: &str) -> Option<String> {
        self.topics.target(named).ok().map(|(_, name)| name)
    }

    /// The instructions as the main session answering in the topic `here` is told them: the ones
    /// for every topic, then the ones for that topic alone.
    pub(crate) fn context(&self, here: Option<&str>) -> Option<String> {
        let own = self.topics.instructions(here).unwrap_or_else(|error| {
            eprintln!("dotori: a topic's instructions could not be read: {error}");
            String::new()
        });
        let parts: Vec<String> = [self.everywhere(), attached_here(&own, here)]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join("\n\n"))
    }

    fn everywhere(&self) -> Option<String> {
        let changes = settings::changes(&self.settings);
        let mut shown = locked(&self.shown);
        if let Some((seen, context)) = shown.as_ref()
            && changes == Some(*seen)
        {
            return context.clone();
        }
        match read(&self.settings) {
            Ok(block) => {
                let context = attached(&block);
                *shown = changes.map(|changes| (changes, context.clone()));
                context
            }
            Err(error) => {
                eprintln!("dotori: the owner's instructions could not be read: {error}");
                shown.as_ref().and_then(|(_, context)| context.clone())
            }
        }
    }
}

#[cfg(test)]
#[path = "instructions.test.rs"]
mod tests;
