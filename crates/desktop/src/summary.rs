use serde::Deserialize;
use serde::Serialize;

use crate::model::Limit;
use crate::model::Node;
use crate::model::Role;
use crate::model::Target;
use crate::model::Tree;

const LABEL: usize = 300;
const VALUE_LINE: usize = 300;

/// A window as the model reads it: its elements as lines of text, with an `[n]` on each element
/// the owner can act on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub text: String,
    /// Element `[n]`, at `refs[n - 1]`.
    pub refs: Vec<Target>,
}

struct Writer {
    lines: Vec<String>,
    refs: Vec<Target>,
    used: usize,
    room: usize,
    full: bool,
}

impl Writer {
    fn push(&mut self, line: String) -> bool {
        if self.full {
            return false;
        }
        let size = line.chars().count() + 1;
        if self.used + size > self.room {
            self.full = true;
            return false;
        }
        if self.lines.last() == Some(&line) {
            return true;
        }
        self.used += size;
        self.lines.push(line);
        true
    }
}

/// Writes `tree` as the model reads it, in at most `room` characters before the notes on what
/// was cut. Interactive elements are numbered in reading order, text is kept, containers that
/// hold nothing to show leave no line, and a password field never shows its value.
#[must_use]
pub fn summarize(tree: &Tree, room: usize) -> Summary {
    let mut writer = Writer {
        lines: Vec::new(),
        refs: Vec::new(),
        used: 0,
        room,
        full: false,
    };
    let mut path = Vec::new();
    visit(&tree.root, &mut path, false, &mut writer);
    let mut notes: Vec<&str> = tree
        .cut
        .iter()
        .map(|limit| match limit {
            Limit::Nodes => "[cut: the window has more elements than one reading takes]",
            Limit::Depth => "[cut: some elements sit deeper than one reading goes]",
            Limit::Time => "[cut: reading the window took all the time it may]",
        })
        .collect();
    if writer.full {
        notes.push("[cut: the rest of the window is longer than one reading shows]");
    }
    if writer.lines.is_empty() {
        writer
            .lines
            .push(String::from("(the window shows no text or controls)"));
    }
    let mut text = writer.lines.join("\n");
    for note in notes {
        text.push('\n');
        text.push_str(note);
    }
    Summary {
        text,
        refs: writer.refs,
    }
}

fn visit(node: &Node, path: &mut Vec<u32>, controls_only: bool, writer: &mut Writer) {
    if writer.full {
        return;
    }
    if node.role.interactive() {
        control(node, path, writer);
        children(node, path, true, writer);
        return;
    }
    if !controls_only {
        let text = shown_text(node);
        match node.role {
            Role::Heading => {
                let label = label_of(node);
                if !label.is_empty() {
                    writer.push(format!("# {label}"));
                }
                children(node, path, true, writer);
                return;
            }
            Role::Text => {
                if !text.is_empty() {
                    writer.push(text);
                }
                children(node, path, true, writer);
                return;
            }
            Role::Image => {
                if !text.is_empty() {
                    writer.push(format!("image: {text}"));
                }
                children(node, path, true, writer);
                return;
            }
            Role::Group | Role::Other => {
                if let Some(value) = node.value.as_deref().filter(|value| !value.is_empty()) {
                    writer.push(value.to_owned());
                } else if node.children.is_empty() && !text.is_empty() {
                    writer.push(text);
                }
            }
            _ => {}
        }
    }
    children(node, path, controls_only, writer);
}

fn children(node: &Node, path: &mut Vec<u32>, controls_only: bool, writer: &mut Writer) {
    for (index, child) in node.children.iter().enumerate() {
        path.push(u32::try_from(index).unwrap_or(u32::MAX));
        visit(child, path, controls_only, writer);
        path.pop();
    }
}

fn control(node: &Node, path: &[u32], writer: &mut Writer) {
    let label = label_of(node);
    let number = writer.refs.len() + 1;
    let mut line = format!("[{number}] {}", node.role.label());
    if !label.is_empty() {
        line.push_str(": ");
        line.push_str(&label);
    }
    let mut block = None;
    if node.states.secret {
        line.push_str(" (password, not shown)");
    } else if let Some(value) = node.value.as_deref().filter(|value| *value != label) {
        if value.contains('\n') || value.chars().count() > VALUE_LINE {
            block = Some(value);
        } else if !value.is_empty() {
            line.push_str(" = ");
            line.push_str(value);
        }
    }
    line.push_str(&states(node));
    let mut whole = line;
    if let Some(value) = block {
        for row in value.lines() {
            whole.push_str("\n  ");
            whole.push_str(row);
        }
    }
    if writer.push(whole) {
        writer.refs.push(Target {
            path: path.to_vec(),
            role: node.role,
            name: own_name(node),
            label,
        });
    }
}

fn states(node: &Node) -> String {
    let states = &node.states;
    let mut shown = String::new();
    match states.checked {
        Some(true) => shown.push_str(" [checked]"),
        Some(false) => shown.push_str(" [ ]"),
        None => {}
    }
    match states.expanded {
        Some(true) => shown.push_str(" [expanded]"),
        Some(false) => shown.push_str(" [collapsed]"),
        None => {}
    }
    if states.selected {
        shown.push_str(" [selected]");
    }
    if states.focused {
        shown.push_str(" [focused]");
    }
    if states.disabled {
        shown.push_str(" [disabled]");
    }
    shown
}

fn shown_text(node: &Node) -> String {
    let name = one_line(&node.name);
    if name.is_empty() {
        node.value.as_deref().map(one_line).unwrap_or_default()
    } else {
        name
    }
}

/// The part of an element's own name a reading keeps to know the element again, the same each
/// time the element is read.
pub(crate) fn own_name(node: &Node) -> String {
    let own = one_line(&node.name);
    match own.char_indices().nth(LABEL) {
        Some((at, _)) => own[..at].to_owned(),
        None => own,
    }
}

fn label_of(node: &Node) -> String {
    let own = one_line(&node.name);
    let label = if own.is_empty() {
        let mut words = String::new();
        inner_text(node, &mut words);
        words
    } else {
        own
    };
    match label.char_indices().nth(LABEL) {
        Some((at, _)) => format!("{}...", &label[..at]),
        None => label,
    }
}

fn inner_text(node: &Node, words: &mut String) {
    for child in &node.children {
        if words.chars().count() > LABEL {
            return;
        }
        if child.role.interactive() {
            continue;
        }
        let text = shown_text(child);
        if !text.is_empty() {
            if !words.is_empty() {
                words.push(' ');
            }
            words.push_str(&text);
        }
        inner_text(child, words);
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "summary.test.rs"]
mod tests;
