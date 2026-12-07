use std::error::Error;
use std::path::Path;

const WORDS: &str = "guards/secret-words.txt";
const RULE: &str = "guards/secrets.yml";
const SNAKE: &str = "secret-field-name:";
const CAMEL: &str = "secret-type-name:";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub prefixes: Vec<String>,
    pub words: Vec<String>,
}

pub fn parse(text: &str) -> Result<Words, String> {
    let mut found = Words::default();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (kind, word) = line
            .split_once(' ')
            .ok_or_else(|| format!("`{line}` is not `prefix <word>` or `word <word>`"))?;
        if word.is_empty()
            || !word
                .split('_')
                .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase()))
        {
            return Err(format!("`{word}` is not a lowercase snake_case word"));
        }
        match kind {
            "prefix" => found.prefixes.push(word.to_owned()),
            "word" => found.words.push(word.to_owned()),
            _ => return Err(format!("`{kind}` is neither `prefix` nor `word`")),
        }
    }
    if found.words.is_empty() {
        return Err(String::from("no secret words are listed"));
    }
    Ok(found)
}

fn snake(word: &str) -> String {
    word.replace('_', "_?")
}

fn camel(word: &str) -> String {
    word.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

fn upper(word: &str) -> String {
    word.replace('_', "").to_ascii_uppercase()
}

fn either(forms: impl Iterator<Item = String>) -> String {
    forms.collect::<Vec<_>>().join("|")
}

pub fn snake_regex(words: &Words) -> String {
    format!(
        "(?i)(^|_)({})?_?({})s?(_|$)",
        either(words.prefixes.iter().map(|word| snake(word))),
        either(words.words.iter().map(|word| snake(word))),
    )
}

pub fn camel_regex(words: &Words) -> String {
    let both = |list: &[String]| {
        either(
            list.iter()
                .map(|word| camel(word))
                .chain(list.iter().map(|word| upper(word))),
        )
    };
    format!(
        "(^|[a-z0-9])({})?({})s?([A-Z]|$)",
        both(&words.prefixes),
        both(&words.words),
    )
}

pub fn rewritten(rule: &str, words: &Words) -> Result<String, String> {
    let mut lines: Vec<String> = rule.lines().map(str::to_owned).collect();
    for (key, regex) in [(SNAKE, snake_regex(words)), (CAMEL, camel_regex(words))] {
        let at = lines
            .iter()
            .position(|line| line.trim() == key)
            .ok_or_else(|| format!("{RULE} has no `{key}` rule"))?;
        let line = lines
            .iter_mut()
            .skip(at)
            .find(|line| line.trim_start().starts_with("regex:"))
            .ok_or_else(|| format!("the `{key}` rule in {RULE} has no regex"))?;
        let indent = &line[..line.len() - line.trim_start().len()];
        *line = format!("{indent}regex: {regex}");
    }
    Ok(lines.join("\n") + "\n")
}

fn wanted(workspace_root: &Path) -> Result<(String, String), Box<dyn Error>> {
    let words = parse(&std::fs::read_to_string(workspace_root.join(WORDS))?)?;
    let rule = std::fs::read_to_string(workspace_root.join(RULE))?;
    let wanted = rewritten(&rule, &words)?;
    Ok((rule, wanted))
}

pub fn check(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let (rule, wanted) = wanted(workspace_root)?;
    Ok(if rule == wanted {
        Vec::new()
    } else {
        vec![format!(
            "the secret names in {RULE} do not match {WORDS}; run `mise run secret-words`"
        )]
    })
}

pub fn write(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let (_, wanted) = wanted(workspace_root)?;
    std::fs::write(workspace_root.join(RULE), wanted)?;
    Ok(Vec::new())
}

#[cfg(test)]
#[path = "secret_words.test.rs"]
mod tests;
