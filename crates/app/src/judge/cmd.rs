//! The rules for a command line of the Windows shell, `cmd`. Only its own commands count as
//! reading, since `cmd` looks for any other program in the folder it runs in first.

use std::borrow::Cow;
use std::path::Path;

use super::command::Place;
use super::command::Rule;

const DISK: &str = "it would erase a whole disk";
const SYSTEM: &str =
    "it would take away a system folder, the owner's home folder or everything in it";

pub(super) fn rule(line: &str, place: &Place) -> Rule {
    if let Some(why) = line
        .split(['&', '|', '\n', '(', ')'])
        .find_map(|part| wreck(part, place))
    {
        return Rule::Never(Cow::Borrowed(why));
    }
    if reads(line, place) {
        return Rule::Reads;
    }
    Rule::Unsure
}

fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn wreck(part: &str, place: &Place) -> Option<&'static str> {
    let words: Vec<String> = words(&part.to_ascii_lowercase());
    let (name, given) = words.split_first()?;
    let name = name.trim_start_matches('@');
    let drive = |word: &str| {
        let mut chars = word.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && chars.as_str() == ":"
    };
    if ["format", "format.com"].contains(&name) && given.iter().any(|word| drive(word)) {
        return Some(DISK);
    }
    let deep = part.to_ascii_lowercase().contains("/s");
    if !["rd", "rmdir", "del", "erase"].contains(&name) || !deep {
        return None;
    }
    let home = place
        .home
        .as_ref()
        .map(|home| home.to_string_lossy().to_ascii_lowercase());
    given
        .iter()
        .filter(|word| !word.starts_with('/'))
        .any(|word| {
            let named = word
                .trim_end_matches("*.*")
                .trim_end_matches('*')
                .trim_end_matches(['\\', '/']);
            drive(named)
                || word == "\\"
                || home.as_deref() == Some(named)
                || [
                    "%systemdrive%",
                    "%systemroot%",
                    "%windir%",
                    "%userprofile%",
                    "%homedrive%%homepath%",
                    "%programfiles%",
                ]
                .contains(&named)
                || named.split_once(':').is_some_and(|(_, inside)| {
                    [
                        "\\windows",
                        "\\windows\\system32",
                        "\\users",
                        "\\program files",
                    ]
                    .contains(&inside)
                })
        })
        .then_some(SYSTEM)
}

fn reads(line: &str, place: &Place) -> bool {
    let plain = line.chars().all(|c| {
        c.is_alphanumeric() || [' ', '.', ':', '\\', '/', '-', '_', '"', '*', '?'].contains(&c)
    });
    if !plain
        || line.contains("\\\\")
        || line.contains("//")
        || !line.matches('"').count().is_multiple_of(2)
    {
        return false;
    }
    let words = words(line);
    let Some((name, given)) = words.split_first() else {
        return false;
    };
    let paths: Vec<&str> = given
        .iter()
        .map(String::as_str)
        .filter(|word| !word.starts_with('/'))
        .collect();
    let reaches = |path: &str| {
        let plain = path.split(['*', '?']).next().unwrap_or_default();
        let folder = match plain.len() == path.len() {
            true => plain,
            false => plain.rfind('\\').map_or("", |slash| &plain[..=slash]),
        };
        place.real(Path::new(folder)).is_some()
    };
    match name.to_ascii_lowercase().as_str() {
        "ver" | "echo" => true,
        "vol" => given.is_empty(),
        "dir" => paths.iter().all(|path| reaches(path)),
        "type" => {
            paths.len() == given.len()
                && paths.iter().all(|path| match path.contains(['*', '?']) {
                    true => place.in_work(Path::new("")) && place.in_work(Path::new(path)),
                    false => place.real(Path::new(path)).is_some(),
                })
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "cmd.test.rs"]
mod tests;
