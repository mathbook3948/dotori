use std::collections::BTreeSet;

pub(crate) struct WorkflowContract {
    pub(crate) scope_outputs: BTreeSet<String>,
    pub(crate) scope_output_refs: BTreeSet<String>,
    pub(crate) push_paths: Vec<String>,
    pub(crate) pull_request_paths: Vec<String>,
}

impl WorkflowContract {
    pub(crate) fn parse(yaml: &str) -> Self {
        let lines: Vec<&str> = yaml.lines().collect();
        let scope_outputs = mapping_block(&lines, &["jobs", "scope", "outputs"])
            .map(mapping_keys)
            .unwrap_or_default();
        let push_paths = mapping_block(&lines, &["on", "push", "paths"])
            .map(sequence_items)
            .unwrap_or_default();
        let pull_request_paths = mapping_block(&lines, &["on", "pull_request", "paths"])
            .map(sequence_items)
            .unwrap_or_default();
        let scope_output_refs = extract_scope_output_refs(yaml);

        Self {
            scope_outputs,
            scope_output_refs,
            push_paths,
            pull_request_paths,
        }
    }
}

pub(crate) enum TriggerPath<'a> {
    File(&'a str),
    Dir(&'a str),
}

impl TriggerPath<'_> {
    pub(crate) fn is_covered_by(&self, filters: &[String]) -> bool {
        filters.iter().any(|filter| self.matches(filter))
    }

    fn matches(&self, filter: &str) -> bool {
        match self {
            Self::File(file) => {
                filter == *file
                    || filter == "**"
                    || filter
                        .strip_suffix("/**")
                        .is_some_and(|prefix| file.starts_with(&format!("{prefix}/")))
            }
            Self::Dir(dir) => {
                let dir = dir.trim_end_matches('/');
                filter == "**"
                    || filter.strip_suffix("/**").is_some_and(|prefix| {
                        dir == prefix || dir.starts_with(&format!("{prefix}/"))
                    })
            }
        }
    }
}

pub(crate) fn output_keys(formatted: &str) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for line in formatted.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let (key, _) = line
            .split_once('=')
            .unwrap_or_else(|| panic!("expected key=value output line, got: {line}"));
        assert!(
            keys.insert(key.to_owned()),
            "duplicate output key emitted: {key}"
        );
    }
    keys
}

fn indent_of(line: &str) -> usize {
    line.bytes().take_while(|byte| *byte == b' ').count()
}

fn is_content_line(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

fn mapping_block<'a>(lines: &'a [&'a str], path: &[&str]) -> Option<&'a [&'a str]> {
    let mut slice = lines;
    for &target in path {
        let block_indent = slice
            .iter()
            .find(|line| is_content_line(line))
            .map(|line| indent_of(line))?;
        let header_index = slice.iter().position(|line| {
            if !is_content_line(line) || indent_of(line) != block_indent {
                return false;
            }
            line.trim()
                .split_once(':')
                .is_some_and(|(key, rest)| key.trim() == target && rest.trim().is_empty())
        })?;
        let body_start = header_index + 1;
        let body_end = slice[body_start..]
            .iter()
            .position(|line| {
                if !is_content_line(line) {
                    return false;
                }
                let indent = indent_of(line);
                indent < block_indent
                    || (indent == block_indent && !line.trim_start().starts_with('-'))
            })
            .map_or(slice.len(), |offset| body_start + offset);
        slice = &slice[body_start..body_end];
    }
    Some(slice)
}

fn mapping_keys(lines: &[&str]) -> BTreeSet<String> {
    let Some(block_indent) = lines
        .iter()
        .find(|line| is_content_line(line))
        .map(|line| indent_of(line))
    else {
        return BTreeSet::new();
    };
    lines
        .iter()
        .filter(|line| is_content_line(line) && indent_of(line) == block_indent)
        .filter_map(|line| {
            line.trim()
                .split_once(':')
                .map(|(key, _)| key.trim().to_owned())
        })
        .collect()
}

fn sequence_items(lines: &[&str]) -> Vec<String> {
    let Some(block_indent) = lines
        .iter()
        .find(|line| is_content_line(line))
        .map(|line| indent_of(line))
    else {
        return Vec::new();
    };
    lines
        .iter()
        .filter(|line| is_content_line(line) && indent_of(line) == block_indent)
        .filter_map(|line| {
            let item = line.trim().strip_prefix("- ")?.trim();
            Some(unquote(item).to_owned())
        })
        .collect()
}

fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .or_else(|| {
            value
                .strip_prefix('\'')
                .and_then(|inner| inner.strip_suffix('\''))
        })
        .unwrap_or(value)
}

fn extract_scope_output_refs(yaml: &str) -> BTreeSet<String> {
    const PREFIX: &str = "needs.scope.outputs.";
    let mut refs = BTreeSet::new();
    let mut rest = yaml;
    while let Some(pos) = rest.find(PREFIX) {
        let after = &rest[pos + PREFIX.len()..];
        let name: String = after
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_' || *ch == '-')
            .collect();
        if !name.is_empty() {
            refs.insert(name);
        }
        rest = after;
    }
    refs
}
