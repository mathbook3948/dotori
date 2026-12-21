use std::collections::BTreeMap;

use super::FENCE;
use super::Front;
use super::MAIN;
use super::yaml;
use super::yaml::Value;

const METADATA: &str = "metadata";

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

fn fields(yaml: &str) -> Result<Vec<(String, Value)>, String> {
    yaml::parse(yaml)
        .map_err(|error| format!("the front matter of {MAIN} is not a skill's: {error}"))
}

pub(super) fn front(text: &str) -> Result<(Front, &str), String> {
    let (yaml, body) = split(text)?;
    let front = typed(fields(yaml)?)
        .map_err(|error| format!("the front matter of {MAIN} is not a skill's: {error}"))?;
    Ok((front, body))
}

fn typed(fields: Vec<(String, Value)>) -> Result<Front, String> {
    let mut name = None;
    let mut description = None;
    let mut license = None;
    let mut compatibility = None;
    let mut allowed_tools = None;
    let mut metadata = BTreeMap::new();
    for (key, value) in fields {
        let text = || format!("`{key}` must be text");
        match key.as_str() {
            "name" => name = Some(value.string().ok_or_else(text)?),
            "description" => description = Some(value.string().ok_or_else(text)?),
            "license" => license = value.optional().ok_or_else(text)?,
            "compatibility" => compatibility = value.optional().ok_or_else(text)?,
            "allowed-tools" => allowed_tools = value.optional().ok_or_else(text)?,
            METADATA => {
                metadata = match value {
                    Value::Empty => BTreeMap::new(),
                    Value::Map(entries) => entries
                        .into_iter()
                        .map(|(key, value)| {
                            value
                                .string()
                                .map(|value| (key.clone(), value))
                                .ok_or_else(|| format!("`metadata.{key}` must be text"))
                        })
                        .collect::<Result<_, _>>()?,
                    _ => return Err(String::from("`metadata` must be a mapping")),
                };
            }
            other => return Err(format!("unknown field `{other}`")),
        }
    }
    Ok(Front {
        name: name.ok_or("missing field `name`")?,
        description: description.ok_or("missing field `description`")?,
        license,
        compatibility,
        metadata,
        allowed_tools,
    })
}

/// The text of a `SKILL.md` that has only a name and a description in its front matter, which
/// the description is written into as YAML, so no word of it can add a field.
pub fn compose(name: &str, description: &str, body: &str) -> Result<String, String> {
    let yaml = yaml::emit(&[
        (String::from("name"), Value::text(name)),
        (String::from("description"), Value::text(description.trim())),
    ])?;
    Ok(format!("{FENCE}\n{yaml}{FENCE}\n\n{}\n", body.trim()))
}

/// The name `text`, a `SKILL.md`, says in its front matter.
pub fn name_in(text: &str) -> Result<String, String> {
    front(text).map(|(front, _)| front.name)
}

/// `text`, a `SKILL.md`, with `value` as its `metadata` entry `key`, and the rest as it was.
pub fn with_metadata(text: &str, key: &str, value: &str) -> Result<String, String> {
    let (yaml, body) = split(text)?;
    let mut fields = fields(yaml)?;
    let mut kept = match fields
        .iter()
        .position(|(name, _)| name == METADATA)
        .map(|at| fields.remove(at).1)
    {
        Some(Value::Map(kept)) => kept,
        _ => Vec::new(),
    };
    kept.retain(|(name, _)| name != key);
    kept.push((key.to_owned(), Value::text(value)));
    fields.push((String::from(METADATA), Value::Map(kept)));
    let yaml = yaml::emit(&fields)?;
    Ok(format!("{FENCE}\n{yaml}{FENCE}\n{body}"))
}

/// `text`, a `SKILL.md`, without the `metadata` entry `key`, and the rest as it was.
pub fn without_metadata(text: &str, key: &str) -> Result<String, String> {
    let (yaml, body) = split(text)?;
    let mut fields = fields(yaml)?;
    if let Some(at) = fields.iter().position(|(name, _)| name == METADATA)
        && let Value::Map(kept) = &mut fields[at].1
    {
        kept.retain(|(name, _)| name != key);
        if kept.is_empty() {
            fields.remove(at);
        }
    }
    let yaml = yaml::emit(&fields)?;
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
    let mut fields = fields(yaml)?;
    let described = Value::text(description.trim());
    match fields.iter_mut().find(|(name, _)| name == "description") {
        Some((_, value)) => *value = described,
        None => fields.push((String::from("description"), described)),
    }
    let yaml = yaml::emit(&fields)?;
    Ok(format!("{FENCE}\n{yaml}{FENCE}\n\n{}\n", body.trim()))
}
