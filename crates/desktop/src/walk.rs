use std::time::Duration;
use std::time::Instant;

use serde::Deserialize;
use serde::Serialize;

use crate::model::Limit;
use crate::model::Node;

const NAME: usize = 2000;
const VALUE_HEAD: usize = 2000;
const VALUE_TAIL: usize = 6000;
const NEARLY_EMPTY: u32 = 8;
const SETTLE: Duration = Duration::from_millis(800);

/// How much of a window one reading takes, past which it stops and says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    /// The most elements it reads.
    pub nodes: u32,
    /// The deepest it goes below the window.
    pub depth: u32,
    /// The most characters the summary shows.
    pub text: u32,
    /// The longest it reads, in milliseconds.
    pub millis: u32,
}

impl Budget {
    /// The budget a reading takes unless asked for less, and the most it may be asked for.
    pub const MOST: Self = Self {
        nodes: 4000,
        depth: 48,
        text: 40_000,
        millis: 10_000,
    };

    /// This budget with each part held to [`Budget::MOST`].
    #[must_use]
    pub fn held(self) -> Self {
        Self {
            nodes: self.nodes.min(Self::MOST.nodes),
            depth: self.depth.min(Self::MOST.depth),
            text: self.text.min(Self::MOST.text),
            millis: self.millis.min(Self::MOST.millis),
        }
    }
}

impl Default for Budget {
    fn default() -> Self {
        Self::MOST
    }
}

/// Where a window's elements come from: an operating system's accessibility tree.
pub(crate) trait Source {
    type Element;

    /// The element itself without its children, or nothing when it is gone.
    fn node(&mut self, element: &Self::Element) -> Option<Node>;

    /// The elements right inside it, in the order the operating system gives.
    fn children(&mut self, element: &Self::Element) -> Vec<Self::Element>;
}

struct Walk {
    left: u32,
    depth: u32,
    until: Instant,
    cut: Vec<Limit>,
}

impl Walk {
    fn cut(&mut self, limit: Limit) {
        if !self.cut.contains(&limit) {
            self.cut.push(limit);
        }
    }
}

/// Reads the tree under `root` within `budget`, and the limits that cut it. Nothing when the
/// root is gone. A tree that comes back nearly empty, as Chromium gives before it builds its
/// tree for the first reader, is read once more after a short wait.
pub(crate) fn read<S: Source>(
    source: &mut S,
    root: &S::Element,
    budget: Budget,
) -> Option<(Node, Vec<Limit>)> {
    let (node, cut, count) = walk_once(source, root, budget)?;
    if count >= NEARLY_EMPTY {
        return Some((node, cut));
    }
    std::thread::sleep(SETTLE);
    let (again, cut_again, count_again) = walk_once(source, root, budget)?;
    if count_again > count {
        Some((again, cut_again))
    } else {
        Some((node, cut))
    }
}

fn walk_once<S: Source>(
    source: &mut S,
    root: &S::Element,
    budget: Budget,
) -> Option<(Node, Vec<Limit>, u32)> {
    let budget = budget.held();
    let mut walk = Walk {
        left: budget.nodes.max(1),
        depth: budget.depth,
        until: Instant::now() + Duration::from_millis(u64::from(budget.millis)),
        cut: Vec::new(),
    };
    walk.left -= 1;
    let node = visit(source, root, 0, &mut walk)?;
    let count = budget.nodes.max(1) - walk.left;
    Some((node, walk.cut, count))
}

fn visit<S: Source>(
    source: &mut S,
    element: &S::Element,
    depth: u32,
    walk: &mut Walk,
) -> Option<Node> {
    let mut node = clipped(source.node(element)?);
    let children = source.children(element);
    if children.is_empty() {
        return Some(node);
    }
    if depth >= walk.depth {
        walk.cut(Limit::Depth);
        return Some(node);
    }
    for child in &children {
        if walk.left == 0 {
            walk.cut(Limit::Nodes);
            break;
        }
        if Instant::now() >= walk.until {
            walk.cut(Limit::Time);
            break;
        }
        walk.left -= 1;
        if let Some(read) = visit(source, child, depth + 1, walk) {
            node.children.push(read);
        }
    }
    Some(node)
}

fn clipped(mut node: Node) -> Node {
    node.children.clear();
    node.name = head(&node.name, NAME);
    if node.states.secret {
        node.value = None;
    }
    node.value = node.value.map(|value| ends(&value, VALUE_HEAD, VALUE_TAIL));
    node
}

fn head(text: &str, keep: usize) -> String {
    match text.char_indices().nth(keep) {
        Some((at, _)) => format!("{}[... cut]", &text[..at]),
        None => text.to_owned(),
    }
}

fn ends(text: &str, first: usize, last: usize) -> String {
    let count = text.chars().count();
    if count <= first + last {
        return text.to_owned();
    }
    let start: String = text.chars().take(first).collect();
    let end: String = text.chars().skip(count - last).collect();
    format!(
        "{start}\n[... {} characters cut ...]\n{end}",
        count - first - last
    )
}

#[cfg(test)]
#[path = "walk.test.rs"]
mod tests;
