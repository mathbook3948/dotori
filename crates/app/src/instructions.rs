//! The owner's instructions: rules the assistant always keeps, such as how it talks and what it
//! calls the owner. They are the `instructions` part of the settings, one rule per line, and go
//! to the other PCs like the other shared parts. The main session gets them after its system
//! prompt with every request. The owner changes them in the settings window, and the main session
//! changes them only right after the owner spoke.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::Value;

use crate::settings;
use crate::settings::Settings;

/// The name of the settings part the instructions are kept in.
pub(crate) const PART: &str = "instructions";
/// The most instructions kept.
pub(crate) const MAX_LINES: usize = 30;
/// The most characters one instruction takes.
pub(crate) const MAX_LENGTH: usize = 300;

/// Why the instructions were not changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    Empty,
    TooLong,
    Full,
    /// The settings could not be read or written.
    Unsaved(String),
}

impl Refused {
    fn told(&self) -> String {
        match self {
            Self::Empty => String::from("`text` is required"),
            Self::TooLong => format!("an instruction is at most {MAX_LENGTH} characters"),
            Self::Full => format!(
                "the owner keeps at most {MAX_LINES} instructions; ask the owner which to drop"
            ),
            Self::Unsaved(error) => error.clone(),
        }
    }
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

fn checked(text: &str) -> Result<String, Refused> {
    let line = one_line(text);
    if line.is_empty() {
        return Err(Refused::Empty);
    }
    if line.chars().count() > MAX_LENGTH {
        return Err(Refused::TooLong);
    }
    Ok(line)
}

fn change<T>(
    path: &Path,
    work: impl FnOnce(&mut Vec<String>) -> Result<T, Refused>,
) -> Result<T, Refused> {
    Settings::change_part(path, PART, |settings| {
        let mut lines = settings.instructions.clone();
        let done = work(&mut lines)?;
        settings.instructions = lines;
        Ok(done)
    })
    .map_err(Refused::Unsaved)?
}

/// The instructions kept in the settings at `path`.
pub(crate) fn read(path: &Path) -> Result<Vec<String>, String> {
    Settings::load(path).map(|settings| settings.instructions)
}

/// Adds `text` as the last instruction in the settings at `path`. An instruction already kept
/// stays where it is.
pub(crate) fn add(path: &Path, text: &str) -> Result<(), Refused> {
    let line = checked(text)?;
    change(path, |lines| {
        if lines.contains(&line) {
            return Ok(());
        }
        if lines.len() >= MAX_LINES {
            return Err(Refused::Full);
        }
        lines.push(line);
        Ok(())
    })
}

/// Puts `text` in place of the instruction that reads `was`, or removes it when `text` is
/// empty. When no instruction reads `was` any more, `text` is added instead.
pub(crate) fn replace(path: &Path, was: &str, text: &str) -> Result<(), Refused> {
    let line = match checked(text) {
        Ok(line) => line,
        Err(Refused::Empty) => return remove(path, was).map(|_| ()),
        Err(refused) => return Err(refused),
    };
    change(path, |lines| {
        let at = lines.iter().position(|kept| kept == was);
        match at {
            Some(at) if lines.contains(&line) && lines[at] != line => {
                lines.remove(at);
            }
            Some(at) => lines[at] = line,
            None if lines.contains(&line) => {}
            None if lines.len() >= MAX_LINES => return Err(Refused::Full),
            None => lines.push(line),
        }
        Ok(())
    })
}

/// Removes the instruction that reads `text` from the settings at `path`. Says whether one did.
pub(crate) fn remove(path: &Path, text: &str) -> Result<bool, Refused> {
    let line = one_line(text);
    change(path, |lines| {
        let before = lines.len();
        lines.retain(|kept| *kept != line);
        Ok(lines.len() < before)
    })
}

/// Adds the instruction a tool call gives as `text`. Says what came of it, for the model.
pub(crate) fn add_told(path: &Path, input: &Value) -> Result<String, String> {
    let text = input
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    add(path, text).map_err(|refused| refused.told())?;
    Ok(String::from("Kept as an instruction."))
}

/// Removes the instruction a tool call gives as `text`. When none reads so, the refusal lists
/// the instructions there are, for the model to try again.
pub(crate) fn remove_told(path: &Path, input: &Value) -> Result<String, String> {
    let text = input
        .get("text")
        .and_then(Value::as_str)
        .map(one_line)
        .filter(|text| !text.is_empty())
        .ok_or("`text` is required")?;
    if remove(path, &text).map_err(|refused| refused.told())? {
        return Ok(String::from("Removed the instruction."));
    }
    let lines = read(path)?;
    if lines.is_empty() {
        return Err(String::from("The owner has no instructions."));
    }
    Err(format!(
        "No instruction reads exactly that. Give one of these as it is written:\n{}",
        listed(&lines)
    ))
}

fn listed(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| format!("- {}", one_line(line)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What the main session is told after its system prompt, or `None` while there are no
/// instructions.
pub(crate) fn attached(lines: &[String]) -> Option<String> {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| one_line(line))
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "The owner's instructions, one per line, in the owner's own words. Keep them in every \
         reply. To change one, use `remove_instruction` and `add_instruction` when the owner \
         asks.\n{}",
        listed(&lines)
    ))
}

/// Reads the instructions for each request of the main session, again only after the settings
/// changed, so a request carries the same words until the instructions change.
#[derive(Debug)]
pub(crate) struct Attach {
    settings: PathBuf,
    shown: Mutex<Option<(i64, Option<String>)>>,
}

impl Attach {
    pub(crate) fn new(settings: PathBuf) -> Self {
        Self {
            settings,
            shown: Mutex::new(None),
        }
    }

    /// The instructions as the main session is told them. While the settings do not read, the
    /// last ones read stay.
    pub(crate) fn context(&self) -> Option<String> {
        let changes = settings::changes(&self.settings);
        let mut shown = self
            .shown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((seen, context)) = shown.as_ref()
            && changes == Some(*seen)
        {
            return context.clone();
        }
        match read(&self.settings) {
            Ok(lines) => {
                let context = attached(&lines);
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
