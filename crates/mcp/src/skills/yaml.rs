//! The part of YAML a skill's front matter uses: one block mapping of plain keys, whose values
//! are scalars or, one level down, another such mapping of scalars. Anything else, such as an
//! anchor, an alias, a tag, a flow collection, a sequence, a quoted or complex key, or a key
//! given twice, is refused rather than read.

const MOST_BYTES: usize = 64 * 1024;
const INDICATORS: &str = "-?:,[]{}#&*!|>'\"%@`";

/// A value in front matter: nothing, text, or a mapping of keys to nothing or text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Value {
    Empty,
    Plain(String),
    Quoted(String),
    Map(Vec<(String, Value)>),
}

impl Value {
    pub(super) fn text(text: &str) -> Self {
        Self::Quoted(text.to_owned())
    }

    /// The text a string field reads, or nothing for a mapping.
    pub(super) fn string(&self) -> Option<String> {
        match self {
            Self::Empty => Some(String::new()),
            Self::Plain(text) | Self::Quoted(text) => Some(text.clone()),
            Self::Map(_) => None,
        }
    }

    /// The text an optional field reads: none for nothing or a plain null.
    pub(super) fn optional(&self) -> Option<Option<String>> {
        match self {
            Self::Empty => Some(None),
            Self::Plain(text) if null(text) => Some(None),
            _ => self.string().map(Some),
        }
    }
}

fn null(text: &str) -> bool {
    ["null", "Null", "NULL", "~"].contains(&text)
}

/// The mapping `yaml` holds, in its order.
pub(super) fn parse(yaml: &str) -> Result<Vec<(String, Value)>, String> {
    if yaml.len() > MOST_BYTES {
        return Err(format!("it is longer than {MOST_BYTES} bytes"));
    }
    let lines: Vec<&str> = yaml
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    let mut at = 0;
    let fields = mapping(&lines, &mut at, 0)?;
    match lines.get(at) {
        None => Ok(fields),
        Some(_) => Err(format!("line {} is indented where no value can go", at + 1)),
    }
}

fn mapping(lines: &[&str], at: &mut usize, indent: usize) -> Result<Vec<(String, Value)>, String> {
    let mut fields: Vec<(String, Value)> = Vec::new();
    while let Some(line) = next_content(lines, at) {
        let shown = *at + 1;
        let own = indentation(line)?;
        if own < indent {
            break;
        }
        if own > indent {
            return Err(format!("line {shown} is indented where no value can go"));
        }
        let (key, rest) = key(&line[own..])
            .ok_or_else(|| format!("line {shown} is not a plain `key: value` line"))?;
        if fields.iter().any(|(seen, _)| seen == key) {
            return Err(format!("`{key}` is given twice"));
        }
        *at += 1;
        let value = value(lines, at, indent, rest, shown)?;
        fields.push((key.to_owned(), value));
    }
    Ok(fields)
}

fn next_content<'a>(lines: &[&'a str], at: &mut usize) -> Option<&'a str> {
    while let Some(line) = lines.get(*at) {
        let trimmed = line.trim_start_matches(' ');
        if !(trimmed.is_empty() || trimmed.starts_with('#')) {
            return Some(line);
        }
        *at += 1;
    }
    None
}

fn indentation(line: &str) -> Result<usize, String> {
    let spaces = line.len() - line.trim_start_matches(' ').len();
    if line[spaces..].starts_with('\t') {
        return Err(String::from("a line is indented with a tab"));
    }
    Ok(spaces)
}

fn key(line: &str) -> Option<(&str, &str)> {
    let end = line.find(':')?;
    let key = &line[..end];
    let rest = &line[end + 1..];
    let plain = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !key.starts_with(['-', '.']);
    (plain && (rest.is_empty() || rest.starts_with(' '))).then_some((key, rest))
}

fn value(
    lines: &[&str],
    at: &mut usize,
    indent: usize,
    rest: &str,
    shown: usize,
) -> Result<Value, String> {
    let rest = rest.trim_start_matches(' ');
    let Some(first) = rest.chars().next().filter(|_| !rest.starts_with('#')) else {
        return nested(lines, at, indent, shown);
    };
    match first {
        '|' | '>' => block(lines, at, indent, rest, shown).map(Value::Quoted),
        '\'' | '"' => quoted(lines, at, indent, rest, shown).map(Value::Quoted),
        '&' | '*' | '!' => Err(format!(
            "line {shown} has an anchor, alias or tag, which a skill does not use"
        )),
        '[' | '{' => Err(format!(
            "line {shown} has a flow collection, which a skill does not use"
        )),
        '-' | '?' | ':' if rest.len() == 1 || rest[1..].starts_with(' ') => Err(format!(
            "line {shown} has a sequence or complex key, which a skill does not use"
        )),
        '%' | '@' | '`' | ',' | ']' | '}' | '#' => {
            Err(format!("line {shown} starts a value with `{first}`"))
        }
        _ => plain(lines, at, indent, rest, shown).map(Value::Plain),
    }
}

fn nested(lines: &[&str], at: &mut usize, indent: usize, shown: usize) -> Result<Value, String> {
    let mut look = *at;
    let Some(line) = next_content(lines, &mut look) else {
        return Ok(Value::Empty);
    };
    let own = indentation(line)?;
    if own <= indent {
        return Ok(Value::Empty);
    }
    if line[own..].starts_with(['"', '\'', '?']) {
        return Err(format!(
            "line {} has a quoted or complex key, which a skill does not use",
            look + 1
        ));
    }
    if key(&line[own..]).is_some() {
        if indent > 0 {
            return Err(format!(
                "line {} nests a mapping deeper than a skill's metadata",
                look + 1
            ));
        }
        *at = look;
        return mapping(lines, at, own).map(Value::Map);
    }
    plain(lines, at, indent, "", shown).map(Value::Plain)
}

fn continuation<'a>(lines: &[&'a str], at: usize, indent: usize) -> Option<&'a str> {
    let line = lines.get(at)?;
    let trimmed = line.trim_start_matches(' ');
    let more = line.len() - trimmed.len() > indent;
    (trimmed.is_empty() || more).then_some(line)
}

fn plain(
    lines: &[&str],
    at: &mut usize,
    indent: usize,
    first: &str,
    shown: usize,
) -> Result<String, String> {
    let take = |text: &str, parts: &mut Vec<String>| -> Result<bool, String> {
        let (text, ended) = match text.find(" #") {
            Some(cut) => (&text[..cut], true),
            None => (text, false),
        };
        let text = text.trim_matches([' ', '\t']);
        if text.contains(": ") || text.ends_with(':') {
            return Err(format!(
                "line {shown} has a `: ` inside a plain value; quote it"
            ));
        }
        parts.push(text.to_owned());
        Ok(ended)
    };
    let mut parts: Vec<String> = Vec::new();
    let first = first.trim();
    let mut ended = !first.is_empty() && take(first, &mut parts)?;
    while !ended && let Some(line) = continuation(lines, *at, indent) {
        let trimmed = line.trim_start_matches(' ');
        if trimmed.starts_with('#') {
            break;
        }
        if trimmed.starts_with('\t') {
            return Err(String::from("a line is indented with a tab"));
        }
        ended = take(trimmed, &mut parts)?;
        *at += 1;
    }
    Ok(fold(parts))
}

fn fold(parts: Vec<String>) -> String {
    let mut text = String::new();
    let mut breaks = 0;
    for part in parts {
        if part.is_empty() {
            breaks += 1;
            continue;
        }
        if !text.is_empty() {
            text.push_str(&fold_breaks(breaks + 1));
        }
        breaks = 0;
        text.push_str(&part);
    }
    text
}

fn quoted(
    lines: &[&str],
    at: &mut usize,
    indent: usize,
    first: &str,
    shown: usize,
) -> Result<String, String> {
    let double = first.starts_with('"');
    let mut source = first[1..].to_owned();
    loop {
        if let Some((text, after)) = closed(&source, double) {
            let after = after.trim_start_matches([' ', '\t']);
            if !(after.is_empty() || after.starts_with('#')) {
                return Err(format!("line {shown} has text after a quoted value"));
            }
            return Ok(text);
        }
        let Some(line) = continuation(lines, *at, indent) else {
            return Err(format!("line {shown} opens a quote that never closes"));
        };
        source.push('\n');
        source.push_str(line);
        *at += 1;
    }
}

fn closed(source: &str, double: bool) -> Option<(String, &str)> {
    let mut text = String::new();
    let mut spaces = String::new();
    let mut breaks = 0;
    let mut line_start = false;
    let mut chars = source.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if line_start && matches!(c, ' ' | '\t') {
            continue;
        }
        if c == '\n' {
            spaces.clear();
            breaks += 1;
            line_start = true;
            continue;
        }
        if line_start {
            line_start = false;
            if breaks > 0 {
                text.push_str(&fold_breaks(breaks));
                breaks = 0;
            }
        }
        match c {
            ' ' | '\t' => spaces.push(c),
            '\'' if !double && chars.peek().map(|(_, next)| *next) == Some('\'') => {
                chars.next();
                text.push_str(&spaces);
                spaces.clear();
                text.push('\'');
            }
            '\'' if !double => {
                text.push_str(&spaces);
                return Some((text, &source[index + 1..]));
            }
            '"' if double => {
                text.push_str(&spaces);
                return Some((text, &source[index + 1..]));
            }
            '\\' if double => {
                text.push_str(&spaces);
                spaces.clear();
                let (_, escaped) = chars.next()?;
                if escaped == '\n' {
                    line_start = true;
                    continue;
                }
                text.push(escape(escaped, &mut chars)?);
            }
            _ => {
                text.push_str(&spaces);
                spaces.clear();
                text.push(c);
            }
        }
    }
    None
}

fn fold_breaks(breaks: usize) -> String {
    if breaks == 1 {
        String::from(" ")
    } else {
        "\n".repeat(breaks - 1)
    }
}

fn escape(
    escaped: char,
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
) -> Option<char> {
    let hex = |count: usize, chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>| {
        let digits: String = (0..count)
            .filter_map(|_| chars.next().map(|(_, c)| c))
            .collect();
        (digits.len() == count)
            .then(|| u32::from_str_radix(&digits, 16).ok())
            .flatten()
            .and_then(char::from_u32)
    };
    Some(match escaped {
        '0' => '\0',
        'a' => '\u{7}',
        'b' => '\u{8}',
        't' | '\t' => '\t',
        'n' => '\n',
        'v' => '\u{b}',
        'f' => '\u{c}',
        'r' => '\r',
        'e' => '\u{1b}',
        ' ' => ' ',
        '"' => '"',
        '/' => '/',
        '\\' => '\\',
        'N' => '\u{85}',
        '_' => '\u{a0}',
        'L' => '\u{2028}',
        'P' => '\u{2029}',
        'x' => hex(2, chars)?,
        'u' => hex(4, chars)?,
        'U' => hex(8, chars)?,
        _ => return None,
    })
}

fn block(
    lines: &[&str],
    at: &mut usize,
    indent: usize,
    header: &str,
    shown: usize,
) -> Result<String, String> {
    let folded = header.starts_with('>');
    let header = header[1..]
        .split(" #")
        .next()
        .unwrap_or_default()
        .trim_end();
    let mut keep = None;
    let mut given = None;
    for c in header.chars() {
        match c {
            '-' if keep.is_none() => keep = Some(false),
            '+' if keep.is_none() => keep = Some(true),
            '1'..='9' if given.is_none() => given = c.to_digit(10).map(|digit| digit as usize),
            _ => {
                return Err(format!(
                    "line {shown} has a block header a skill does not use"
                ));
            }
        }
    }
    let mut body: Vec<&str> = Vec::new();
    while let Some(line) = continuation(lines, *at, indent) {
        body.push(line);
        *at += 1;
    }
    let content = match given {
        Some(given) => indent + given,
        None => body
            .iter()
            .find(|line| !line.trim_start_matches(' ').is_empty())
            .map_or(indent + 1, |line| {
                line.len() - line.trim_start_matches(' ').len()
            }),
    };
    let mut kept: Vec<&str> = Vec::new();
    for line in &body {
        let spaces = line.len() - line.trim_start_matches(' ').len();
        if line.trim_start_matches(' ').is_empty() {
            kept.push("");
        } else if spaces < content {
            return Err(format!(
                "line {shown} has a block value indented less than its first line"
            ));
        } else {
            kept.push(&line[content..]);
        }
    }
    let trailing = kept.iter().rev().take_while(|line| line.is_empty()).count();
    let lines_kept = &kept[..kept.len() - trailing];
    let mut text = String::new();
    let mut previous_more = false;
    let mut blank_run = 0;
    for (n, line) in lines_kept.iter().enumerate() {
        if line.is_empty() {
            blank_run += 1;
            continue;
        }
        let more = line.starts_with([' ', '\t']);
        if n > 0 {
            if folded && !more && !previous_more {
                if blank_run == 0 {
                    text.push(' ');
                } else {
                    text.push_str(&"\n".repeat(blank_run));
                }
            } else {
                text.push_str(&"\n".repeat(blank_run + 1));
            }
        }
        blank_run = 0;
        previous_more = more;
        text.push_str(line);
    }
    match keep {
        Some(false) => {}
        None if !text.is_empty() => text.push('\n'),
        None => {}
        Some(true) => text.push_str(&"\n".repeat(trailing + usize::from(!text.is_empty()))),
    }
    Ok(text)
}

/// `fields` written as YAML that [`parse`] reads back to the same fields.
pub(super) fn emit(fields: &[(String, Value)]) -> Result<String, String> {
    let mut yaml = String::new();
    for (key, value) in fields {
        write_key(&mut yaml, key)?;
        match value {
            Value::Map(entries) if !entries.is_empty() => {
                yaml.push('\n');
                for (key, value) in entries {
                    yaml.push_str("  ");
                    write_key(&mut yaml, key)?;
                    write_scalar(&mut yaml, value)?;
                }
            }
            Value::Map(_) | Value::Empty => yaml.push('\n'),
            scalar => write_scalar(&mut yaml, scalar)?,
        }
    }
    Ok(yaml)
}

fn write_key(yaml: &mut String, name: &str) -> Result<(), String> {
    if key(&format!("{name}:")).is_none() {
        return Err(format!(
            "`{name}` cannot be a key in a skill's front matter"
        ));
    }
    yaml.push_str(name);
    yaml.push(':');
    Ok(())
}

fn write_scalar(yaml: &mut String, value: &Value) -> Result<(), String> {
    let text = match value {
        Value::Empty => {
            yaml.push('\n');
            return Ok(());
        }
        Value::Plain(text) | Value::Quoted(text) => text,
        Value::Map(_) => return Err(String::from("a mapping cannot nest here")),
    };
    yaml.push(' ');
    if plain_safe(text) || matches!(value, Value::Plain(text) if null(text)) {
        yaml.push_str(text);
    } else if text.chars().all(|c| !c.is_control())
        && !text.contains(['\u{2028}', '\u{2029}', '\u{feff}', '\u{85}'])
    {
        yaml.push('\'');
        yaml.push_str(&text.replace('\'', "''"));
        yaml.push('\'');
    } else {
        yaml.push('"');
        for c in text.chars() {
            match c {
                '"' => yaml.push_str("\\\""),
                '\\' => yaml.push_str("\\\\"),
                '\n' => yaml.push_str("\\n"),
                '\t' => yaml.push_str("\\t"),
                '\r' => yaml.push_str("\\r"),
                c if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}') => {
                    yaml.push_str(&format!("\\u{:04x}", u32::from(c)));
                }
                c => yaml.push(c),
            }
        }
        yaml.push('"');
    }
    yaml.push('\n');
    Ok(())
}

fn plain_safe(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    let reserved = ["null", "~", "true", "false", "yes", "no", "on", "off"]
        .contains(&text.to_lowercase().as_str())
        || text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E' | '_'))
        || text.starts_with("0x")
        || text.starts_with("0o");
    !reserved
        && !INDICATORS.contains(first)
        && text.trim() == text
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{85}'))
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with(':')
}

#[cfg(test)]
#[path = "yaml.test.rs"]
mod tests;
