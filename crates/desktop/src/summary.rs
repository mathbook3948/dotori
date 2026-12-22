use serde::Deserialize;
use serde::Serialize;

use std::convert::Infallible;
use std::marker::PhantomData;

use dotori_native::desktop::Ends;

use crate::model::Limit;
use crate::model::Near;
use crate::model::Node;
use crate::model::Role;
use crate::model::Step;
use crate::model::Target;
use crate::model::Tree;
use crate::walk::Source;
use crate::walk::VALUE;

const LABEL: usize = 300;
const GATHERED: u32 = 400;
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
    short: Short,
    last: Vec<bool>,
}

struct Short {
    late: bool,
    deepest: Option<usize>,
}

impl Short {
    fn of(tree: &Tree) -> Self {
        Self {
            late: tree
                .cut
                .iter()
                .any(|limit| matches!(limit, Limit::Nodes | Limit::Time)),
            deepest: tree
                .cut
                .contains(&Limit::Depth)
                .then(|| depth_of(&tree.root)),
        }
    }

    fn reads(&self, node: &Node, depth: usize, last: bool) -> bool {
        (self.late && last)
            || self
                .deepest
                .is_some_and(|deepest| depth + depth_of(node) >= deepest)
    }
}

fn depth_of(node: &Node) -> usize {
    node.children
        .iter()
        .map(|child| depth_of(child) + 1)
        .max()
        .unwrap_or(0)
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
/// hold nothing to show leave no line, and a password field never shows its value. A reading cut
/// short leaves the last element of each level, or the deepest ones, with less inside than the
/// window holds, so a control named only by such text gets no number, and such text is not what
/// tells a control from others like it: acting reads the window whole and would find another.
#[must_use]
pub fn summarize(tree: &Tree, room: usize) -> Summary {
    let mut writer = Writer {
        lines: Vec::new(),
        refs: Vec::new(),
        used: 0,
        room,
        full: false,
        short: Short::of(tree),
        last: Vec::new(),
    };
    let mut path = Vec::new();
    let mut above = Vec::new();
    visit(
        &tree.root,
        &mut path,
        &mut above,
        (false, true),
        &mut writer,
    );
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

fn visit<'n>(
    node: &'n Node,
    path: &mut Vec<u32>,
    above: &mut Vec<&'n Node>,
    (controls_only, last): (bool, bool),
    writer: &mut Writer,
) {
    if writer.full {
        return;
    }
    if node.role.interactive() {
        control(node, path, above, last, writer);
        children(node, path, above, (true, last), writer);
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
                children(node, path, above, (true, last), writer);
                return;
            }
            Role::Text => {
                if !text.is_empty() {
                    writer.push(text);
                }
                children(node, path, above, (true, last), writer);
                return;
            }
            Role::Image => {
                if !text.is_empty() {
                    writer.push(format!("image: {text}"));
                }
                children(node, path, above, (true, last), writer);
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
    children(node, path, above, (controls_only, last), writer);
}

fn children<'n>(
    node: &'n Node,
    path: &mut Vec<u32>,
    above: &mut Vec<&'n Node>,
    (controls_only, last): (bool, bool),
    writer: &mut Writer,
) {
    above.push(node);
    writer.last.push(last);
    for (index, child) in node.children.iter().enumerate() {
        path.push(u32::try_from(index).unwrap_or(u32::MAX));
        let last = last && index + 1 == node.children.len();
        visit(child, path, above, (controls_only, last), writer);
        path.pop();
    }
    writer.last.pop();
    above.pop();
}

fn control(node: &Node, path: &[u32], above: &[&Node], last: bool, writer: &mut Writer) {
    let Ok((label, whole)) = labeled(&mut Read(PhantomData), &node, node);
    let unsure = whole && writer.short.reads(node, path.len(), last);
    let mut line = if unsure {
        node.role.label().to_owned()
    } else {
        format!("[{}] {}", writer.refs.len() + 1, node.role.label())
    };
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
    let near = near(node, above, writer);
    if writer.push(whole) && !unsure {
        writer.refs.push(Target {
            path: path.to_vec(),
            steps: above
                .iter()
                .map(|step| Step {
                    role: step.role,
                    name: own_name(step),
                })
                .collect(),
            role: node.role,
            name: own_name(node),
            label,
            near,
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

fn near(node: &Node, above: &[&Node], writer: &Writer) -> Option<Near> {
    let read = &mut Read(PhantomData);
    let Ok(own) = context(read, &node);
    above.iter().enumerate().rev().find_map(|(depth, holder)| {
        let Ok((text, whole)) = gathered(read, holder);
        let last = writer.last.get(depth).copied().unwrap_or(true);
        let unsure = whole && writer.short.reads(holder, depth, last);
        (!unsure && !text.is_empty() && text != own).then(|| Near {
            depth: u32::try_from(depth).unwrap_or(u32::MAX),
            text,
        })
    })
}

struct Read<'n>(PhantomData<&'n Node>);

impl<'n> Source for Read<'n> {
    type Element = &'n Node;
    type Error = Infallible;

    fn node(&mut self, element: &&'n Node, _: Ends) -> Result<Node, Infallible> {
        Ok(Node {
            role: element.role,
            name: element.name.clone(),
            value: element.value.clone(),
            states: element.states.clone(),
            children: Vec::new(),
        })
    }

    fn children(&mut self, element: &&'n Node, most: usize) -> Result<Vec<&'n Node>, Infallible> {
        Ok(element.children.iter().take(most).collect())
    }
}

fn label_of(node: &Node) -> String {
    let Ok(label) = label(&mut Read(PhantomData), &node, node);
    label
}

/// What the summary calls `element`, whose node without children is `own`: its name, or the
/// text inside it when it has none.
pub(crate) fn label<S: Source>(
    source: &mut S,
    element: &S::Element,
    own: &Node,
) -> Result<String, S::Error> {
    labeled(source, element, own).map(|(label, _)| label)
}

fn labeled<S: Source>(
    source: &mut S,
    element: &S::Element,
    own: &Node,
) -> Result<(String, bool), S::Error> {
    let name = one_line(&own.name);
    let (label, whole) = if name.is_empty() {
        let mut words = Words {
            text: String::new(),
            left: GATHERED,
        };
        inner_text(source, element, &mut words)?;
        let whole = !words.full();
        (words.text, whole)
    } else {
        (name, false)
    };
    Ok((
        match label.char_indices().nth(LABEL) {
            Some((at, _)) => format!("{}...", &label[..at]),
            None => label,
        },
        whole,
    ))
}

struct Words {
    text: String,
    left: u32,
}

impl Words {
    fn full(&self) -> bool {
        self.left == 0 || self.text.chars().count() > LABEL
    }

    fn add(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if !self.text.is_empty() {
            self.text.push(' ');
        }
        self.text.push_str(text);
    }

    fn room(&self) -> usize {
        usize::try_from(self.left).unwrap_or(usize::MAX)
    }

    fn take<S: Source>(
        &mut self,
        source: &mut S,
        element: &S::Element,
    ) -> Result<Option<Node>, S::Error> {
        let Some(left) = self.left.checked_sub(1) else {
            return Ok(None);
        };
        self.left = left;
        source.node(element, VALUE).map(Some)
    }
}

fn inner_text<S: Source>(
    source: &mut S,
    element: &S::Element,
    words: &mut Words,
) -> Result<(), S::Error> {
    for child in source.children(element, words.room())? {
        if words.full() {
            return Ok(());
        }
        let Some(node) = words.take(source, &child)? else {
            continue;
        };
        if node.role.interactive() {
            continue;
        }
        words.add(&shown_text(&node));
        inner_text(source, &child, words)?;
    }
    Ok(())
}

/// The text `element` and everything inside it show, the names of text fields but not what
/// they hold, which the owner may be typing, in at most a label's length.
pub(crate) fn context<S: Source>(source: &mut S, element: &S::Element) -> Result<String, S::Error> {
    gathered(source, element).map(|(text, _)| text)
}

fn gathered<S: Source>(source: &mut S, element: &S::Element) -> Result<(String, bool), S::Error> {
    let mut words = Words {
        text: String::new(),
        left: GATHERED,
    };
    gather(source, element, &mut words)?;
    let whole = !words.full();
    Ok((
        match words.text.char_indices().nth(LABEL) {
            Some((at, _)) => words.text[..at].to_owned(),
            None => words.text,
        },
        whole,
    ))
}

fn gather<S: Source>(
    source: &mut S,
    element: &S::Element,
    words: &mut Words,
) -> Result<(), S::Error> {
    let Some(node) = words.take(source, element)? else {
        return Ok(());
    };
    if node.role == Role::TextField {
        words.add(&one_line(&node.name));
    } else {
        words.add(&shown_text(&node));
    }
    for child in source.children(element, words.room())? {
        if words.full() {
            return Ok(());
        }
        gather(source, &child, words)?;
    }
    Ok(())
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "summary.test.rs"]
mod tests;
