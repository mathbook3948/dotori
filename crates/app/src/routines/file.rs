//! A routine's file: `const meta = { ... };` with what the routine is, then, if it has one, the
//! `async function check` the daemon runs before it. `meta` is a plain value, as JSON or as a
//! JavaScript object literal with comments, bare keys and trailing commas, so anything can read
//! it without running the file.

use dotori_core::tool::ToolName;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

use crate::routines::schedule::Schedule;

pub(crate) const MAX_FILE: usize = 64 * 1024;
const MAX_NAME: usize = 60;
const MAX_TASK: usize = 1000;
const MAX_DESCRIPTION: usize = 200;
const MAX_KEY: usize = 40;
const MAX_DEPTH: usize = 16;
const MAX_SECRETS: usize = 8;
const MAX_TOOLS: usize = 12;
const MAX_HOSTS: usize = 8;
const MAX_WAITS_FOR: usize = 300;
const MAX_WATCH_INPUT: usize = 4_000;
const FEWEST_MINUTES_WITHOUT_CHECK: u16 = 30;
const HEAD: &str = "const meta";

/// Where a routine's results go. The chat window always shows them as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Deliver {
    Chat,
    Telegram,
    Discord,
    Slack,
}

impl Deliver {
    pub(crate) const ALL: [Self; 4] = [Self::Chat, Self::Telegram, Self::Discord, Self::Slack];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Telegram => "telegram",
            Self::Discord => "discord",
            Self::Slack => "slack",
        }
    }

    pub(crate) fn parse(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|deliver| deliver.name() == name.trim().to_lowercase())
            .ok_or(format!(
                "`{name}` is not a place to deliver to; use chat, telegram, discord or slack"
            ))
    }
}

/// What a routine is, as its file's `meta` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Meta {
    pub(crate) name: String,
    /// What it does, on one line the owner reads under its name. A routine made before every
    /// routine had one, or written by hand, has none until the model writes it.
    pub(crate) description: String,
    pub(crate) schedule: Schedule,
    pub(crate) task: String,
    pub(crate) deliver_to: Deliver,
    /// Optional topic id where this routine runs and posts its messages.
    pub(crate) topic: Option<String>,
    pub(crate) enabled: bool,
    /// What its check opens from the vault with `vault(name)`, once the owner allowed it.
    pub(crate) vault_names: Vec<String>,
    /// The tools its check calls as `tools.<name>(...)`, once the owner allowed them.
    pub(crate) tool_names: Vec<String>,
    /// The only hosts a check that calls tools fetches from, so what a tool read reaches no
    /// other place.
    pub(crate) hosts: Vec<String>,
    /// The one thing it waits for, after which it ends.
    pub(crate) watch: Option<Watch>,
}

/// One read that is repeated until what the owner waits for shows in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Watch {
    pub(crate) tool: String,
    pub(crate) input: Value,
    pub(crate) waits_for: String,
}

impl Watch {
    fn parse(given: &Value) -> Result<Self, String> {
        let fields = given.as_object().ok_or("`watch` is an object")?;
        if let Some(unknown) = fields
            .keys()
            .find(|key| !["tool", "input", "waits_for"].contains(&key.as_str()))
        {
            return Err(format!(
                "`watch.{unknown}` is not a field; use tool, input, waits_for"
            ));
        }
        let text = |key: &str| {
            fields
                .get(key)
                .and_then(Value::as_str)
                .map(|text| without_invisible_marks(&one_line(text)))
                .filter(|text| !text.is_empty())
                .ok_or(format!("`watch.{key}` is required"))
        };
        let tool = text("tool")?;
        if ToolName::listed(&tool).is_none() {
            return Err(format!("`{tool}` is not the name of a tool"));
        }
        let waits_for = text("waits_for")?;
        if waits_for.chars().count() > MAX_WAITS_FOR {
            return Err(format!(
                "`watch.waits_for` is at most {MAX_WAITS_FOR} characters"
            ));
        }
        let input = fields
            .get("input")
            .filter(|input| input.is_object())
            .ok_or("`watch.input` is the input of the tool, an object")?;
        if input.to_string().len() > MAX_WATCH_INPUT {
            return Err(format!("`watch.input` is at most {MAX_WATCH_INPUT} bytes"));
        }
        Ok(Self {
            tool,
            input: input.clone(),
            waits_for,
        })
    }

    fn to_json(&self) -> Value {
        json!({ "tool": self.tool, "input": self.input, "waits_for": self.waits_for })
    }
}

impl Meta {
    /// Reads `meta` from its JSON, saying what is wrong in words the model can act on.
    pub(crate) fn parse(value: &Value) -> Result<Self, String> {
        let fields = value.as_object().ok_or("`meta` is an object")?;
        let known = [
            "name",
            "description",
            "schedule",
            "task",
            "deliver_to",
            "topic",
            "enabled",
            "secrets",
            "tools",
            "hosts",
            "watch",
        ];
        if let Some(unknown) = fields.keys().find(|key| !known.contains(&key.as_str())) {
            return Err(format!(
                "`{unknown}` is not a field of a routine; use {}",
                known.join(", ")
            ));
        }
        let text = |key: &str, max: usize, needed: bool| -> Result<String, String> {
            let found = match fields.get(key) {
                None if !needed => return Ok(String::new()),
                None => return Err(format!("`{key}` is required")),
                Some(found) => found.as_str().ok_or(format!("`{key}` is text"))?,
            };
            let found = without_invisible_marks(&one_line(found));
            if needed && found.is_empty() {
                return Err(format!("`{key}` is required"));
            }
            if found.chars().count() > max {
                return Err(format!("`{key}` is at most {max} characters"));
            }
            Ok(found)
        };
        let topic = match fields.get("topic") {
            None | Some(Value::Null) => None,
            Some(found) => {
                let raw = found.as_str().ok_or("`topic` is text")?;
                let clean = without_invisible_marks(&one_line(raw));
                if clean.is_empty() {
                    None
                } else if clean.chars().count() > MAX_KEY {
                    return Err(format!("`topic` is at most {MAX_KEY} characters"));
                } else if clean == "main" || clean.contains(':') {
                    return Err(String::from("`topic` must be a valid topic id"));
                } else {
                    Some(clean)
                }
            }
        };
        let watch = fields.get("watch").map(Watch::parse).transpose()?;
        if watch.is_some()
            && let Some(other) = ["secrets", "tools", "hosts"]
                .iter()
                .find(|key| fields.contains_key(**key))
        {
            return Err(format!("`{other}` goes with a `check`, not with `watch`"));
        }
        let meta = Self {
            name: text("name", MAX_NAME, true)?,
            description: text("description", MAX_DESCRIPTION, false)?,
            schedule: Schedule::parse(fields.get("schedule").ok_or("`schedule` is required")?)?,
            task: text("task", MAX_TASK, true)?,
            deliver_to: match fields.get("deliver_to") {
                None => Deliver::Chat,
                Some(deliver) => Deliver::parse(deliver.as_str().unwrap_or_default())?,
            },
            topic,
            enabled: match fields.get("enabled") {
                None => true,
                Some(enabled) => enabled.as_bool().ok_or("`enabled` is true or false")?,
            },
            vault_names: secrets_of(fields.get("secrets"))?,
            tool_names: tools_of(fields.get("tools"))?,
            hosts: hosts_of(fields.get("hosts"))?,
            watch,
        };
        if meta.watch.is_some() && meta.schedule.once() {
            return Err(String::from(
                "a routine with `watch` looks again and again, so its `schedule` repeats",
            ));
        }
        Ok(meta)
    }

    pub(crate) fn to_json(&self) -> Value {
        let mut fields = Map::new();
        fields.insert(String::from("name"), Value::from(self.name.clone()));
        if !self.description.is_empty() {
            fields.insert(
                String::from("description"),
                Value::from(self.description.clone()),
            );
        }
        fields.insert(String::from("schedule"), self.schedule.to_json());
        fields.insert(String::from("task"), Value::from(self.task.clone()));
        if self.deliver_to != Deliver::Chat {
            fields.insert(
                String::from("deliver_to"),
                Value::from(self.deliver_to.name()),
            );
        }
        if let Some(topic) = &self.topic {
            fields.insert(String::from("topic"), Value::from(topic.clone()));
        }
        if !self.enabled {
            fields.insert(String::from("enabled"), Value::from(false));
        }
        if !self.vault_names.is_empty() {
            fields.insert(
                String::from("secrets"),
                Value::from(self.vault_names.clone()),
            );
        }
        if !self.tool_names.is_empty() {
            fields.insert(String::from("tools"), Value::from(self.tool_names.clone()));
        }
        if !self.hosts.is_empty() {
            fields.insert(String::from("hosts"), Value::from(self.hosts.clone()));
        }
        if let Some(watch) = &self.watch {
            fields.insert(String::from("watch"), watch.to_json());
        }
        Value::Object(fields)
    }
}

fn secrets_of(given: Option<&Value>) -> Result<Vec<String>, String> {
    let Some(given) = given else {
        return Ok(Vec::new());
    };
    let names = given
        .as_array()
        .filter(|names| names.len() <= MAX_SECRETS)
        .ok_or(format!(
            "`secrets` is a list of at most {MAX_SECRETS} names the vault keeps"
        ))?;
    let mut secrets: Vec<String> = Vec::new();
    for name in names {
        let name = crate::secrets::name_of(name.as_str().ok_or("each of `secrets` is a name")?)?;
        if !secrets.contains(&name) {
            secrets.push(name);
        }
    }
    secrets.sort();
    Ok(secrets)
}

fn tools_of(given: Option<&Value>) -> Result<Vec<String>, String> {
    let Some(given) = given else {
        return Ok(Vec::new());
    };
    let names = given
        .as_array()
        .filter(|names| names.len() <= MAX_TOOLS)
        .ok_or(format!(
            "`tools` is a list of at most {MAX_TOOLS} tool names, such as `read_desktop`"
        ))?;
    let mut tools: Vec<String> = Vec::new();
    for name in names {
        let name = name
            .as_str()
            .ok_or("each of `tools` is a tool's name")?
            .trim();
        if ToolName::listed(name).is_none() {
            return Err(format!("`{name}` is not the name of a tool"));
        }
        if !tools.iter().any(|listed| listed == name) {
            tools.push(name.to_owned());
        }
    }
    tools.sort();
    Ok(tools)
}

fn hosts_of(given: Option<&Value>) -> Result<Vec<String>, String> {
    let Some(given) = given else {
        return Ok(Vec::new());
    };
    let names = given
        .as_array()
        .filter(|names| names.len() <= MAX_HOSTS)
        .ok_or(format!(
            "`hosts` is a list of at most {MAX_HOSTS} host names, such as `api.example.com`"
        ))?;
    let mut hosts: Vec<String> = Vec::new();
    for name in names {
        let name = name
            .as_str()
            .ok_or("each of `hosts` is a host name")?
            .trim()
            .to_ascii_lowercase();
        let plain = !name.is_empty()
            && name.contains('.')
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.'))
            && !name.starts_with(['.', '-'])
            && !name.ends_with(['.', '-']);
        if !plain {
            return Err(format!(
                "`{name}` is not a host name; give only the host, such as `api.example.com`"
            ));
        }
        if !hosts.contains(&name) {
            hosts.push(name);
        }
    }
    hosts.sort();
    Ok(hosts)
}

/// Everything in a routine's file but its `meta` literal: the code that runs, wherever it is.
pub(crate) fn code(source: &str) -> String {
    match meta_literal(source) {
        Ok((_, (start, end))) => format!("{}\0{}", &source[..start], &source[end..]),
        Err(_) => source.to_owned(),
    }
}

/// A routine's file as read: its `meta` and whether something looks before the model runs, or why it cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub(crate) meta: Meta,
    pub(crate) checks: bool,
}

/// Reads a routine's file. A file that would wake the model more often than a routine without a
/// check may is not a routine, however it was written.
pub(crate) fn parse(source: &str) -> Result<Parsed, String> {
    if source.len() > MAX_FILE {
        return Err(format!("the file is larger than {MAX_FILE} bytes"));
    }
    let (value, _) = meta_literal(source)?;
    let meta = Meta::parse(&value)?;
    let checks = has_check(source);
    if !checks
        && meta
            .schedule
            .every_minutes()
            .is_some_and(|minutes| minutes < FEWEST_MINUTES_WITHOUT_CHECK)
    {
        return Err(format!(
            "a routine without a check wakes the model each time, so it runs at most every \
             {FEWEST_MINUTES_WITHOUT_CHECK} minutes; give it a `check` that returns something \
             only when the model is needed"
        ));
    }
    if checks && meta.watch.is_some() {
        return Err(String::from(
            "a routine has a `check` or a `watch`, not both",
        ));
    }
    let checks = checks || meta.watch.is_some();
    Ok(Parsed { meta, checks })
}

/// A new file for `meta` and the check, if there is one.
pub(crate) fn write(meta: &Meta, check: Option<&str>) -> String {
    let mut file = format!("{HEAD} = {};\n", pretty(meta));
    if let Some(check) = check.map(str::trim).filter(|check| !check.is_empty()) {
        file.push('\n');
        file.push_str(check);
        file.push('\n');
    }
    file
}

/// `source` with its `meta` replaced by `meta`, and everything else in it kept as it is.
pub(crate) fn with_meta(source: &str, meta: &Meta) -> Result<String, String> {
    let (_, span) = meta_literal(source)?;
    Ok(format!(
        "{}{}{}",
        &source[..span.0],
        pretty(meta),
        &source[span.1..]
    ))
}

/// Whether the file declares a check for the daemon to run: a line after `meta` that starts
/// `async function check(` or `function check(`. Text inside `meta`, such as a task that names a
/// check, is not one.
pub(crate) fn has_check(source: &str) -> bool {
    let after = meta_literal(source).map_or(0, |(_, span)| span.1);
    source[after..].lines().any(declares_check)
}

fn declares_check(line: &str) -> bool {
    let line = line.trim_start();
    let line = line
        .strip_prefix("async")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .map_or(line, str::trim_start);
    line.strip_prefix("function")
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .and_then(|rest| rest.trim_start().strip_prefix("check"))
        .is_some_and(|rest| rest.trim_start().starts_with('('))
}

/// The file name, without `.js`, for a routine named `name`: its letters and digits, with
/// hyphens between words.
pub(crate) fn key_for(name: &str) -> String {
    let mut key = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            key.extend(c.to_lowercase());
        } else if !key.is_empty() && !key.ends_with('-') {
            key.push('-');
        }
    }
    let key: String = key.trim_end_matches('-').chars().take(MAX_KEY).collect();
    let key = key.trim_end_matches('-').to_owned();
    if key.is_empty() {
        String::from("routine")
    } else {
        key
    }
}

/// Removes invisible formatting and direction control characters.
pub(crate) fn without_invisible_marks(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            !matches!(
                c,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
            )
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The task of a routine that waits for something: what the owner `said` when they asked, never
/// words the model wrote, since a routine's task permits what it says.
pub(crate) fn task_from(said: &str) -> String {
    without_invisible_marks(&one_line(said))
        .chars()
        .take(MAX_TASK)
        .collect()
}

/// Text on one line, with control characters as spaces.
pub(crate) fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn pretty(meta: &Meta) -> String {
    serde_json::to_string_pretty(&meta.to_json()).unwrap_or_else(|_| String::from("{}"))
}

/// Reads the `const meta = { ... };` object literal from `source` without running JavaScript,
/// returning the parsed JSON value and the byte range of the literal.
pub(crate) fn meta_literal(source: &str) -> Result<(Value, (usize, usize)), String> {
    let mut reader = Reader {
        text: source,
        at: 0,
    };
    let start = loop {
        reader.blank();
        if reader.rest().starts_with(HEAD) {
            let after_head = reader.at + HEAD.len();
            let after = &source[after_head..];
            if after.trim_start().starts_with('=') {
                let equals = after_head + after.find('=').unwrap_or(0);
                break equals + 1;
            }
        }
        let Some(nl) = reader.rest().find('\n') else {
            return Err(String::from(
                "the file has no `const meta = { ... };` at the start of a line",
            ));
        };
        reader.at += nl + 1;
    };
    let mut reader = Reader {
        text: source,
        at: start,
    };
    reader.blank();
    let begin = reader.at;
    let value = reader.value(0)?;
    Ok((value, (begin, reader.at)))
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        let line = self.text[..self.at].matches('\n').count() + 1;
        Err(format!("`meta` on line {line}: {what}"))
    }

    fn blank(&mut self) {
        loop {
            let rest = self.rest();
            if let Some(c) = rest.chars().next()
                && c.is_whitespace()
            {
                self.at += c.len_utf8();
            } else if rest.starts_with("//") {
                self.at += rest
                    .find(['\n', '\r', '\u{2028}', '\u{2029}'])
                    .unwrap_or(rest.len());
            } else if rest.starts_with("/*") {
                self.at += rest.find("*/").map_or(rest.len(), |end| end + 2);
            } else {
                return;
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        if depth > MAX_DEPTH {
            return self.fail("it nests too deep");
        }
        self.blank();
        match self.peek() {
            Some('{') => self.object(depth),
            Some('[') => self.array(depth),
            Some(quote @ ('"' | '\'')) => self.string(quote).map(Value::from),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            Some(c) if c.is_alphabetic() => match self.word().as_str() {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                "null" => Ok(Value::Null),
                other => self.fail(&format!(
                    "`{other}` is not a plain value; write text in quotes"
                )),
            },
            _ => self.fail("expected a value such as {, [, a string or a number"),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, String> {
        self.bump();
        let mut fields = Map::new();
        loop {
            self.blank();
            match self.peek() {
                Some('}') => {
                    self.bump();
                    return Ok(Value::Object(fields));
                }
                Some(quote @ ('"' | '\'')) => {
                    let key = self.string(quote)?;
                    self.field(&mut fields, key, depth)?;
                }
                Some(c) if c.is_alphabetic() || c == '_' || c == '$' => {
                    let key = self.word();
                    self.field(&mut fields, key, depth)?;
                }
                _ => return self.fail("expected a key or }"),
            }
            self.blank();
            match self.bump() {
                Some(',') => {}
                Some('}') => return Ok(Value::Object(fields)),
                _ => return self.fail("expected , or }"),
            }
        }
    }

    fn field(
        &mut self,
        fields: &mut Map<String, Value>,
        key: String,
        depth: usize,
    ) -> Result<(), String> {
        self.blank();
        if self.bump() != Some(':') {
            return self.fail(&format!("expected : after `{key}`"));
        }
        let value = self.value(depth + 1)?;
        fields.insert(key, value);
        Ok(())
    }

    fn array(&mut self, depth: usize) -> Result<Value, String> {
        self.bump();
        let mut items = Vec::new();
        loop {
            self.blank();
            if self.peek() == Some(']') {
                self.bump();
                return Ok(Value::Array(items));
            }
            items.push(self.value(depth + 1)?);
            self.blank();
            match self.bump() {
                Some(',') => {}
                Some(']') => return Ok(Value::Array(items)),
                _ => return self.fail("expected , or ]"),
            }
        }
    }

    fn word(&mut self) -> String {
        let mut word = String::new();
        while let Some(c) = self.peek()
            && (c.is_alphanumeric() || c == '_' || c == '$')
        {
            word.push(c);
            self.bump();
        }
        word
    }

    fn number(&mut self) -> Result<Value, String> {
        let start = self.at;
        while let Some(c) = self.peek()
            && (c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
        {
            self.bump();
        }
        let text = &self.text[start..self.at];
        if let Ok(whole) = text.parse::<i64>() {
            return Ok(Value::from(whole));
        }
        match text.parse::<f64>() {
            Ok(number) if number.is_finite() => Ok(Value::from(number)),
            _ => self.fail(&format!("`{text}` is not a number")),
        }
    }

    fn string(&mut self, quote: char) -> Result<String, String> {
        self.bump();
        let mut text = String::new();
        loop {
            match self.bump() {
                None | Some('\n') => return self.fail("a string is not closed"),
                Some(c) if c == quote => return Ok(text),
                Some('\\') => match self.bump() {
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('r') => text.push('\r'),
                    Some('u') => {
                        let hex: String = (0..4).filter_map(|_| self.bump()).collect();
                        let c = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32);
                        match c {
                            Some(c) => text.push(c),
                            None => return self.fail(&format!("`\\u{hex}` is not a character")),
                        }
                    }
                    Some(c) => text.push(c),
                    None => return self.fail("a string is not closed"),
                },
                Some(c) => text.push(c),
            }
        }
    }
}

#[cfg(test)]
#[path = "file.test.rs"]
mod tests;
