use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

const SOURCES: &str = "crates";
const SKIPPED_CRATE: &str = "crates/xtask/";
const META: &str = "meta";
const STEPS: [&str; 2] = ["UPGRADES", "with_steps"];
const SHARED_TABLES: [&str; 1] = [META];
const TIME_WORDS: [&str; 4] = ["timestamp", "created", "updated", "date_time"];
const TIME_SUFFIXES: [&str; 2] = ["_at", "_time"];
const SPLIT_NAMES: [(&str, &str); 1] = [("sender", "sender_id or sender_name")];
const TYPED_NAMES: [(&str, &str); 3] = [("record", "TEXT"), ("seq", "INTEGER"), ("n", "INTEGER")];

#[derive(Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub columns: Vec<Column>,
    pub foreign: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub kind: String,
    pub primary: bool,
}

pub fn tables_in(source: &str) -> Vec<Table> {
    let code = source
        .replace("\\\n", " ")
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let words = identifiers(&code);
    let bare = |word: &str| word.to_ascii_uppercase();
    let mut tables = Vec::new();
    for (at, (_, word)) in words.iter().enumerate() {
        if bare(word) != "CREATE" {
            continue;
        }
        let mut next = at + 1;
        let mut virtual_table = false;
        while let Some((_, word)) = words.get(next) {
            match bare(word).as_str() {
                "TEMP" | "TEMPORARY" => next += 1,
                "VIRTUAL" => {
                    virtual_table = true;
                    next += 1;
                }
                _ => break,
            }
        }
        if words.get(next).map(|(_, word)| bare(word)).as_deref() != Some("TABLE") {
            continue;
        }
        let guard: Vec<String> = words
            .iter()
            .skip(next + 1)
            .take(3)
            .map(|(_, word)| bare(word))
            .collect();
        if guard == ["IF", "NOT", "EXISTS"] {
            next += 3;
        }
        let Some((start, word)) = words.get(next) else {
            continue;
        };
        let start = start + word.len();
        let after = &code[start..];
        let Some(open) = after.find('(') else {
            continue;
        };
        let name = after[..open]
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        let body = &after[open + 1..];
        let mut depth = 1usize;
        let mut end = body.len();
        for (index, c) in body.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = index;
                        break;
                    }
                }
                _ => {}
            }
        }
        let mut table = Table {
            name,
            columns: Vec::new(),
            foreign: false,
        };
        for part in split_top_level(&body[..end]) {
            let part = part.split_whitespace().collect::<Vec<_>>().join(" ");
            let upper = part.to_ascii_uppercase();
            if upper.contains("REFERENCES") || upper.starts_with("FOREIGN KEY") {
                table.foreign = true;
            }
            if part.is_empty()
                || (virtual_table && part.contains('='))
                || [
                    "PRIMARY KEY",
                    "UNIQUE",
                    "CHECK",
                    "FOREIGN KEY",
                    "CONSTRAINT",
                ]
                .iter()
                .any(|constraint| upper.starts_with(constraint))
            {
                continue;
            }
            let mut parts = part.split(' ');
            let name = parts.next().unwrap_or_default().to_owned();
            let kind = if virtual_table {
                String::new()
            } else {
                parts.next().unwrap_or_default().to_ascii_uppercase()
            };
            table.columns.push(Column {
                name,
                kind,
                primary: upper.contains("PRIMARY KEY"),
            });
        }
        tables.push(table);
    }
    tables
}

fn identifiers(code: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut start = None;
    for (index, c) in code.char_indices() {
        let part = c.is_ascii_alphanumeric() || c == '_';
        match (part, start) {
            (true, None) => start = Some(index),
            (false, Some(from)) => {
                found.push((from, &code[from..index]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        found.push((from, &code[from..]));
    }
    found
}

fn split_top_level(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (index, c) in body.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&body[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    parts
}

fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The test file next to the source at `path`, and the folder under the crate's `formats` that
/// keeps the schema of each of its formats.
pub fn format_check(path: &str) -> Option<(String, String)> {
    let (krate, inside) = path.split_once("/src/")?;
    let module = inside.strip_suffix(".rs")?;
    let test = format!("{krate}/src/{module}.test.rs");
    let module = module.strip_suffix("/mod").unwrap_or(module);
    Some((test, format!("formats/{module}")))
}

pub fn violations(files: &[(String, String)], tests: &BTreeMap<String, String>) -> Vec<String> {
    let mut found = Vec::new();
    let mut defined: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, source) in files {
        let tables = tables_in(source);
        if tables.is_empty() {
            continue;
        }
        let steps = |code: &str| STEPS.iter().any(|steps| code.contains(steps));
        let checks = format_check(path).filter(|(test, folder)| {
            steps(source)
                && tests.get(test).is_some_and(|test| {
                    test.contains("versioned::frozen(")
                        && test.contains(&format!("\"{folder}\""))
                        && steps(test)
                })
        });
        if checks.is_none() {
            let folder = format_check(path).map_or_else(String::new, |(_, folder)| folder);
            found.push(format!(
                "{path}: makes tables but its test does not check them with \
                 `versioned::frozen` against \"{folder}\", which keeps every format's schema, \
                 with the same steps the file opens with (`UPGRADES` or `with_steps`)"
            ));
        }
        for table in tables {
            defined
                .entry(table.name.clone())
                .or_default()
                .push(path.clone());
            found.extend(
                table_violations(&table)
                    .into_iter()
                    .map(|problem| format!("{path}: table {}: {problem}", table.name)),
            );
        }
    }
    for (table, paths) in defined {
        let mut paths = paths;
        paths.dedup();
        if paths.len() > 1 && !SHARED_TABLES.contains(&table.as_str()) {
            found.push(format!(
                "table {table} is made in more than one file: {}",
                paths.join(", ")
            ));
        }
    }
    found
}

fn table_violations(table: &Table) -> Vec<String> {
    let mut found = Vec::new();
    if !is_name(&table.name) {
        found.push(String::from("name is not lowercase snake_case"));
    }
    if table.foreign {
        found.push(String::from(
            "uses a foreign key; refer to records by their id",
        ));
    }
    if table.name == META {
        let shape: Vec<(&str, bool)> = table
            .columns
            .iter()
            .map(|column| (column.name.as_str(), column.primary))
            .collect();
        if shape != [("key", true), ("value", false)]
            || table.columns.first().map(|column| column.kind.as_str()) != Some("TEXT")
        {
            found.push(String::from("must be (key TEXT PRIMARY KEY, value ...)"));
        }
    }
    for column in &table.columns {
        let name = column.name.as_str();
        if !is_name(name) {
            found.push(format!("column {name} is not lowercase snake_case"));
        }
        if name.ends_with("_ms") && column.kind != "INTEGER" && !column.kind.is_empty() {
            found.push(format!(
                "column {name} holds milliseconds and must be INTEGER"
            ));
        }
        if TIME_WORDS.contains(&name) || TIME_SUFFIXES.iter().any(|suffix| name.ends_with(suffix)) {
            found.push(format!(
                "column {name} holds a time; name it with `_ms` and keep Unix milliseconds"
            ));
        }
        if let Some((_, instead)) = SPLIT_NAMES.iter().find(|(split, _)| *split == name) {
            found.push(format!("column {name} is ambiguous; use {instead}"));
        }
        if let Some((_, kind)) = TYPED_NAMES.iter().find(|(typed, _)| *typed == name)
            && !column.kind.is_empty()
            && column.kind != *kind
        {
            found.push(format!("column {name} must be {kind}"));
        }
    }
    found
}

pub fn run(workspace_root: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let mut files = Vec::new();
    collect(&workspace_root.join(SOURCES), workspace_root, &mut files)?;
    let mut tests = BTreeMap::new();
    for (path, _) in &files {
        if let Some((test, _)) = format_check(path)
            && let Ok(source) = std::fs::read_to_string(workspace_root.join(&test))
        {
            tests.insert(test, source);
        }
    }
    Ok(violations(&files, &tests))
}

/// Whether the source at `relative` is held to the rules. Tests are not: a test may make the
/// tables of the file it reads, as the end-to-end test does for the daemon's settings.
pub fn checked(relative: &str) -> bool {
    relative.ends_with(".rs") && !relative.ends_with(".test.rs") && !relative.contains("/tests/")
}

fn collect(
    folder: &Path,
    workspace_root: &Path,
    files: &mut Vec<(String, String)>,
) -> Result<(), Box<dyn Error>> {
    let mut entries = std::fs::read_dir(folder)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        let path = entry.path();
        let relative = path
            .strip_prefix(workspace_root)?
            .to_string_lossy()
            .replace('\\', "/");
        if entry.file_type()?.is_dir() {
            if relative != SKIPPED_CRATE.trim_end_matches('/') && !relative.ends_with("/target") {
                collect(&path, workspace_root, files)?;
            }
            continue;
        }
        if checked(&relative) {
            files.push((relative, std::fs::read_to_string(&path)?));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "sql_schema.test.rs"]
mod tests;
