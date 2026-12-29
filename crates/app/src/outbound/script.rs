//! What a page script plainly does, read from its text alone. A script only reads when each name
//! in it is one it made itself or one known to read, and each address it opens is written out.
//! Anything else is left to the judge.

use std::collections::HashSet;

const KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "const",
    "continue",
    "default",
    "do",
    "else",
    "false",
    "finally",
    "for",
    "function",
    "if",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "switch",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "while",
];
const BEFORE_A_PATTERN: &[&str] = &["case", "return", "typeof"];
const HOSTS: &[&str] = &[
    "Promise", "console", "document", "location", "page", "window",
];
const CALLS_BACK: &[&str] = &[
    "every",
    "filter",
    "find",
    "findIndex",
    "flatMap",
    "forEach",
    "from",
    "map",
    "parse",
    "reduce",
    "replace",
    "replaceAll",
    "some",
    "sort",
    "stringify",
];
const CALLED_UNSEEN: &[&str] = &["then", "toJSON", "toString", "valueOf"];
const PLACE: &[&str] = &[
    "hash", "host", "hostname", "href", "origin", "pathname", "search",
];
const MAKERS: &[&str] = &[
    "Array",
    "Boolean",
    "Date",
    "Error",
    "JSON",
    "Map",
    "Math",
    "Number",
    "Object",
    "RegExp",
    "Set",
    "String",
    "URL",
    "getComputedStyle",
    "isNaN",
    "parseFloat",
    "parseInt",
];
const READS: &[&str] = &[
    "abs",
    "add",
    "all",
    "allInnerTexts",
    "allTextContents",
    "alt",
    "and",
    "ariaSnapshot",
    "at",
    "body",
    "boundingBox",
    "ceil",
    "charAt",
    "checked",
    "childElementCount",
    "children",
    "className",
    "closest",
    "concat",
    "contains",
    "content",
    "count",
    "dataset",
    "disabled",
    "documentElement",
    "endsWith",
    "entries",
    "error",
    "evaluate",
    "evaluateAll",
    "every",
    "filter",
    "find",
    "findIndex",
    "first",
    "firstChild",
    "firstElementChild",
    "flat",
    "flatMap",
    "floor",
    "forEach",
    "from",
    "fromEntries",
    "get",
    "getAttribute",
    "getBoundingClientRect",
    "getByAltText",
    "getByLabel",
    "getByPlaceholder",
    "getByRole",
    "getByTestId",
    "getByText",
    "getByTitle",
    "getElementById",
    "getElementsByClassName",
    "getElementsByTagName",
    "getTime",
    "goto",
    "has",
    "hasAttribute",
    "hash",
    "head",
    "height",
    "host",
    "hostname",
    "hover",
    "href",
    "id",
    "includes",
    "index",
    "indexOf",
    "innerHTML",
    "innerHeight",
    "innerText",
    "innerWidth",
    "inputValue",
    "isArray",
    "isChecked",
    "isDisabled",
    "isEditable",
    "isEnabled",
    "isHidden",
    "isInteger",
    "isVisible",
    "join",
    "keys",
    "last",
    "lastElementChild",
    "lastIndexOf",
    "left",
    "length",
    "localeCompare",
    "location",
    "locator",
    "log",
    "map",
    "match",
    "matchAll",
    "matches",
    "max",
    "message",
    "min",
    "name",
    "nextElementSibling",
    "nodeName",
    "nodeType",
    "normalize",
    "now",
    "nth",
    "offsetHeight",
    "offsetWidth",
    "or",
    "origin",
    "outerHTML",
    "padEnd",
    "padStart",
    "parentElement",
    "parentNode",
    "parse",
    "pathname",
    "placeholder",
    "pop",
    "previousElementSibling",
    "push",
    "querySelector",
    "querySelectorAll",
    "readyState",
    "reduce",
    "replace",
    "replaceAll",
    "reverse",
    "right",
    "round",
    "rows",
    "cells",
    "screenshot",
    "scrollBy",
    "scrollHeight",
    "scrollIntoView",
    "scrollIntoViewIfNeeded",
    "scrollTo",
    "scrollTop",
    "scrollY",
    "search",
    "searchParams",
    "set",
    "size",
    "slice",
    "some",
    "sort",
    "splice",
    "split",
    "src",
    "startsWith",
    "stringify",
    "substring",
    "tagName",
    "test",
    "textContent",
    "title",
    "toFixed",
    "toISOString",
    "toLocaleString",
    "toLowerCase",
    "toString",
    "toUpperCase",
    "top",
    "trim",
    "trimEnd",
    "trimStart",
    "type",
    "unshift",
    "url",
    "value",
    "values",
    "waitFor",
    "waitForLoadState",
    "waitForSelector",
    "waitForTimeout",
    "waitForURL",
    "warn",
    "width",
];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Word {
    Name(String),
    Text(String),
    Pattern,
    Mark(char),
}

struct Script(Vec<Word>);

/// The addresses `code` opens when all it does is open pages and read them, or `None` when it may
/// do more.
pub(crate) fn only_reads(code: &str) -> Option<Vec<String>> {
    let script = Script(words(code)?);
    let made = script.made();
    let mut opened = Vec::new();
    for at in 0..script.0.len() {
        match &script.0[at] {
            Word::Name(name) if !script.reads(at, name, &made, &mut opened) => return None,
            Word::Mark('[') if script.indexes(at) && !script.numbered(at) => return None,
            Word::Text(text) if CALLED_UNSEEN.contains(&text.as_str()) => return None,
            Word::Mark(']') if script.mark(at + 1, "(:") || script.assigned(at + 1) => return None,
            Word::Mark(')') if script.mark(at + 1, "(") => return None,
            Word::Mark('?') if script.mark(at + 1, ".") && (script.mark(at + 2, "([")) => {
                return None;
            }
            Word::Text(_)
                if at > 0
                    && match &script.0[at - 1] {
                        Word::Name(name) => !KEYWORDS.contains(&name.as_str()),
                        Word::Mark(mark) => ")]".contains(*mark),
                        Word::Text(_) | Word::Pattern => true,
                    } =>
            {
                return None;
            }
            _ => {}
        }
    }
    Some(opened)
}

impl Script {
    fn mark(&self, at: usize, any: &str) -> bool {
        matches!(self.0.get(at), Some(Word::Mark(mark)) if any.contains(*mark))
    }

    fn name(&self, at: usize) -> Option<&str> {
        match self.0.get(at) {
            Some(Word::Name(name)) => Some(name),
            _ => None,
        }
    }

    fn reads(
        &self,
        at: usize,
        name: &str,
        made: &HashSet<String>,
        opened: &mut Vec<String>,
    ) -> bool {
        let called = self.mark(at + 1, "(");
        let member = at > 0 && self.mark(at - 1, ".") && !(at > 1 && self.mark(at - 2, "."));
        if member {
            return READS.contains(&name)
                && !self.assigned(at + 1)
                && match name {
                    "location" => self.reads_place(at),
                    "goto" => called && self.opens(at, opened),
                    "evaluate" | "evaluateAll" => called && self.function(at + 2),
                    "screenshot" => called && self.mark(at + 2, ")"),
                    _ => !called || !CALLS_BACK.contains(&name) || self.tells_what_runs(at + 1),
                };
        }
        if name.starts_with(|letter: char| letter.is_ascii_digit()) {
            return true;
        }
        if KEYWORDS.contains(&name) {
            return true;
        }
        if at > 0 && self.mark(at - 1, "{,") && self.mark(at + 1, ":") {
            return !CALLED_UNSEEN.contains(&name);
        }
        if HOSTS.contains(&name) {
            return !made.contains(name)
                && self.mark(at + 1, ".")
                && (name != "location" || self.reads_place(at));
        }
        if MAKERS.contains(&name) {
            let passed = self.mark(at + 1, ")") && !self.mark(at + 2, "={");
            return !made.contains(name) && (called || passed || self.mark(at + 1, "."));
        }
        made.contains(name) && !called
    }

    fn reads_place(&self, at: usize) -> bool {
        self.mark(at + 1, ".") && self.name(at + 2).is_some_and(|name| PLACE.contains(&name))
    }

    fn opens(&self, at: usize, opened: &mut Vec<String>) -> bool {
        let Some(Word::Text(address)) = self.0.get(at + 2) else {
            return false;
        };
        opened.push(address.clone());
        self.mark(at + 3, "),") && !address.contains('\\')
    }

    fn tells_what_runs(&self, open: usize) -> bool {
        let closing = self.closing(open);
        (open + 1..closing).all(|at| {
            !(self.mark(at - 1, "(,") && self.mark(at + 1, "),"))
                || self.name(at).is_none_or(|name| {
                    MAKERS.contains(&name)
                        || name.starts_with(|letter: char| letter.is_ascii_digit())
                        || self.arrow(self.closing_after(at) + 1)
                })
        })
    }

    fn closing_after(&self, at: usize) -> usize {
        let mut depth = 0usize;
        for at in at..self.0.len() {
            if self.mark(at, "([{") {
                depth += 1;
            } else if self.mark(at, ")]}") {
                if depth == 0 {
                    return at;
                }
                depth -= 1;
            }
        }
        self.0.len()
    }

    fn function(&self, at: usize) -> bool {
        self.mark(at, "(")
            || matches!(self.name(at), Some("async" | "function"))
            || self.arrow(at + 1)
    }

    fn arrow(&self, at: usize) -> bool {
        self.mark(at, "=") && self.mark(at + 1, ">")
    }

    fn assigned(&self, at: usize) -> bool {
        if self.mark(at, "=") {
            return !self.mark(at + 1, "=>");
        }
        let after = (at..at + 4)
            .find(|at| !self.mark(*at, "+-*/%|&^?<>"))
            .unwrap_or(at);
        let doubled = |mark: &str| self.mark(at, mark) && self.mark(at + 1, mark);
        doubled("+")
            || doubled("-")
            || after > at && self.mark(after, "=") && !self.mark(at, "<>") && !self.arrow(after)
            || (doubled("<") || doubled(">")) && self.mark(after, "=")
    }

    fn indexes(&self, at: usize) -> bool {
        at > 0
            && match &self.0[at - 1] {
                Word::Name(name) => !KEYWORDS.contains(&name.as_str()),
                Word::Text(_) | Word::Pattern => true,
                Word::Mark(mark) => ")]".contains(*mark),
            }
    }

    fn numbered(&self, at: usize) -> bool {
        self.mark(at + 2, "]")
            && self
                .name(at + 1)
                .is_some_and(|name| name.chars().all(|letter| letter.is_ascii_digit()))
    }

    fn made(&self) -> HashSet<String> {
        let mut made = HashSet::new();
        for at in 0..self.0.len() {
            match self.name(at) {
                Some("const" | "let" | "var" | "function") => match self.name(at + 1) {
                    Some(name) => {
                        made.insert(name.to_owned());
                    }
                    None => self.listed(at + 1, &mut made),
                },
                Some("catch") => self.listed(at + 1, &mut made),
                Some(name) if self.arrow(at + 1) => {
                    made.insert(name.to_owned());
                }
                _ => {}
            }
            if self.mark(at, "(") && self.arrow(self.closing(at) + 1) {
                self.listed(at, &mut made);
            }
        }
        made
    }

    fn closing(&self, open: usize) -> usize {
        self.closing_after(open + 1)
    }

    fn listed(&self, open: usize, made: &mut HashSet<String>) {
        if !self.mark(open, "([") {
            return;
        }
        let closing = self.closing(open);
        let plain = (open..closing).all(|at| self.name(at).is_some() || self.mark(at, "([,])"));
        if plain {
            made.extend((open..closing).filter_map(|at| self.name(at).map(str::to_owned)));
        }
    }
}

fn words(code: &str) -> Option<Vec<Word>> {
    if code.contains("<!--") || code.contains("-->") {
        return None;
    }
    let letters: Vec<char> = code.chars().collect();
    let mut words = Vec::new();
    let mut braces = Vec::new();
    let mut at = 0;
    while let Some(&letter) = letters.get(at) {
        let next = letters.get(at + 1).copied();
        match letter {
            '/' if next == Some('/') => {
                while letters.get(at).is_some_and(|letter| !ends_line(*letter)) {
                    at += 1;
                }
            }
            '/' if next == Some('*') => {
                at += 2;
                while !(*letters.get(at)? == '*' && letters.get(at + 1) == Some(&'/')) {
                    at += 1;
                }
                at += 2;
            }
            '/' if starts_pattern(&words)? => {
                at = after_pattern(&letters, at)?;
                words.push(Word::Pattern);
            }
            '\'' | '"' => {
                let (text, end) = quoted(&letters, at + 1, letter)?;
                at = end + 1;
                words.push(Word::Text(text));
            }
            '`' => at = template(&letters, at + 1, &mut words, &mut braces)?,
            '}' if braces.last() == Some(&true) => {
                braces.pop();
                words.extend([Word::Mark(')'), Word::Mark('+')]);
                at = template(&letters, at + 1, &mut words, &mut braces)?;
            }
            '\\' | '#' | '@' => return None,
            _ if in_name(letter) => {
                let end = letters[at..]
                    .iter()
                    .position(|letter| !in_name(*letter))
                    .map_or(letters.len(), |length| at + length);
                words.push(Word::Name(letters[at..end].iter().collect()));
                at = end;
            }
            _ => {
                match letter {
                    '{' => braces.push(false),
                    '}' => {
                        braces.pop()?;
                    }
                    _ => {}
                }
                if !letter.is_whitespace() {
                    words.push(Word::Mark(letter));
                }
                at += 1;
            }
        }
    }
    braces.is_empty().then_some(words)
}

fn in_name(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || letter == '$'
}

fn ends_line(letter: char) -> bool {
    matches!(letter, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn starts_pattern(words: &[Word]) -> Option<bool> {
    match words.last() {
        None => Some(true),
        Some(Word::Text(_) | Word::Pattern | Word::Mark(']')) => Some(false),
        Some(Word::Name(name)) if BEFORE_A_PATTERN.contains(&name.as_str()) => Some(true),
        Some(Word::Name(name)) if KEYWORDS.contains(&name.as_str()) => None,
        Some(Word::Name(_)) => Some(false),
        Some(Word::Mark(')' | '}' | '+' | '-')) => None,
        Some(Word::Mark(_)) => Some(true),
    }
}

fn after_pattern(letters: &[char], start: usize) -> Option<usize> {
    let mut at = start + 1;
    let mut listing = false;
    loop {
        match *letters.get(at)? {
            letter if ends_line(letter) => return None,
            '\\' => at += 1,
            '[' => listing = true,
            ']' => listing = false,
            '/' if !listing => break,
            _ => {}
        }
        at += 1;
    }
    at += 1;
    while letters.get(at).is_some_and(|letter| in_name(*letter)) {
        at += 1;
    }
    Some(at)
}

fn quoted(letters: &[char], start: usize, quote: char) -> Option<(String, usize)> {
    let mut text = String::new();
    let mut at = start;
    loop {
        match *letters.get(at)? {
            '\\' => {
                text.extend(['\\', *letters.get(at + 1)?]);
                at += 1;
            }
            letter if letter == quote => return Some((text, at)),
            '$' if quote == '`' && letters.get(at + 1) == Some(&'{') => return Some((text, at)),
            letter if quote != '`' && ends_line(letter) => return None,
            letter => text.push(letter),
        }
        at += 1;
    }
}

fn template(
    letters: &[char],
    start: usize,
    words: &mut Vec<Word>,
    braces: &mut Vec<bool>,
) -> Option<usize> {
    let (text, end) = quoted(letters, start, '`')?;
    words.push(Word::Text(text));
    if letters.get(end) == Some(&'`') {
        return Some(end + 1);
    }
    braces.push(true);
    words.extend([Word::Mark('+'), Word::Mark('(')]);
    Some(end + 2)
}

#[cfg(test)]
#[path = "script.test.rs"]
mod tests;
