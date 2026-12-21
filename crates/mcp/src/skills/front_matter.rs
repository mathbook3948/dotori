use serde::Serialize;

use super::FENCE;
use super::Front;
use super::MAIN;

fn split(text: &str) -> Result<(&str, &str), String> {
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
        .ok_or_else(|| format!("{MAIN} must start with a `{FENCE}` line"))?;
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == FENCE {
            return Ok((&rest[..at], &rest[at + line.len()..]));
        }
        at += line.len();
    }
    Err(format!(
        "the front matter of {MAIN} has no closing `{FENCE}` line"
    ))
}

pub(super) fn front(text: &str) -> Result<(Front, &str), String> {
    let (yaml, body) = split(text)?;
    let front = serde_yaml_ng::from_str(yaml)
        .map_err(|error| format!("the front matter of {MAIN} is not a skill's: {error}"))?;
    Ok((front, body))
}

#[derive(Serialize)]
struct Header<'a> {
    name: &'a str,
    description: &'a str,
}

/// The text of a `SKILL.md` that has only a name and a description in its front matter, which
/// the description is written into as YAML, so no word of it can add a field.
pub fn compose(name: &str, description: &str, body: &str) -> Result<String, String> {
    let yaml = serde_yaml_ng::to_string(&Header {
        name,
        description: description.trim(),
    })
    .map_err(|error| error.to_string())?;
    Ok(format!("{FENCE}\n{yaml}{FENCE}\n\n{}\n", body.trim()))
}

/// The name `text`, a `SKILL.md`, says in its front matter.
pub fn name_in(text: &str) -> Result<String, String> {
    front(text).map(|(front, _)| front.name)
}

/// `text`, a `SKILL.md`, with `value` as its `metadata` entry `key`, and the rest as it was.
pub fn with_metadata(text: &str, key: &str, value: &str) -> Result<String, String> {
    let (yaml, body) = split(text)?;
    let mut front: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml)
        .map_err(|error| format!("the front matter of {MAIN} is not a skill's: {error}"))?;
    let fields = front
        .as_mapping_mut()
        .ok_or_else(|| format!("the front matter of {MAIN} is not a skill's"))?;
    let metadata = serde_yaml_ng::Value::from("metadata");
    let mut kept = match fields.remove(&metadata) {
        Some(serde_yaml_ng::Value::Mapping(kept)) => kept,
        _ => serde_yaml_ng::Mapping::new(),
    };
    kept.insert(
        serde_yaml_ng::Value::from(key),
        serde_yaml_ng::Value::from(value),
    );
    fields.insert(metadata, serde_yaml_ng::Value::Mapping(kept));
    let yaml = serde_yaml_ng::to_string(&front).map_err(|error| error.to_string())?;
    Ok(format!("{FENCE}\n{yaml}{FENCE}\n{body}"))
}

/// `text`, a `SKILL.md`, without the `metadata` entry `key`, and the rest as it was.
pub fn without_metadata(text: &str, key: &str) -> Result<String, String> {
    let (yaml, body) = split(text)?;
    let mut front: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml)
        .map_err(|error| format!("the front matter of {MAIN} is not a skill's: {error}"))?;
    let fields = front
        .as_mapping_mut()
        .ok_or_else(|| format!("the front matter of {MAIN} is not a skill's"))?;
    let metadata = serde_yaml_ng::Value::from("metadata");
    if let Some(serde_yaml_ng::Value::Mapping(kept)) = fields.get_mut(&metadata) {
        kept.remove(serde_yaml_ng::Value::from(key));
        if kept.is_empty() {
            fields.remove(&metadata);
        }
    }
    let yaml = serde_yaml_ng::to_string(&front).map_err(|error| error.to_string())?;
    Ok(format!("{FENCE}\n{yaml}{FENCE}\n{body}"))
}

/// `text`, a `SKILL.md`, with `description` and `body` in place of its own, and the rest of
/// its front matter as it was.
pub fn rewritten(text: &str, description: &str, body: &str) -> Result<String, String> {
    let (yaml, _) = split(text)?;
    let mut front: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml)
        .map_err(|error| format!("the front matter of {MAIN} is not a skill's: {error}"))?;
    front
        .as_mapping_mut()
        .ok_or_else(|| format!("the front matter of {MAIN} is not a skill's"))?
        .insert(
            serde_yaml_ng::Value::from("description"),
            serde_yaml_ng::Value::from(description.trim()),
        );
    let yaml = serde_yaml_ng::to_string(&front).map_err(|error| error.to_string())?;
    Ok(format!("{FENCE}\n{yaml}{FENCE}\n\n{}\n", body.trim()))
}
