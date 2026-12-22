use std::time::Duration;
use std::time::Instant;

use dotori_native::desktop::Ends;
use dotori_native::desktop::Text;
use serde::Deserialize;
use serde::Serialize;

use crate::model::Action;
use crate::model::Limit;
use crate::model::Node;
use crate::model::Role;
use crate::model::States;
use crate::protocol::Failure;

const NAME: usize = 2000;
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

/// How much of a long value a reading takes and shows: its head and its tail.
pub(crate) const VALUE: Ends = Ends {
    head: 2000,
    tail: 6000,
};

/// Where a window's elements come from: an operating system's accessibility tree.
pub(crate) trait Source {
    type Element;
    /// Why an element could not be read: [`Failure::Gone`] when it is gone, [`Failure::Busy`]
    /// when its app did not answer in time.
    type Error;

    /// The element itself without its children. Of a long value it takes only what `keep`
    /// keeps, written as [`shown`] writes it.
    fn node(&mut self, element: &Self::Element, keep: Ends) -> Result<Node, Self::Error>;

    /// The first `most` elements right inside it, in the order the operating system gives, the
    /// rest never asked for.
    fn children(
        &mut self,
        element: &Self::Element,
        most: usize,
    ) -> Result<Vec<Self::Element>, Self::Error>;
}

/// A source whose elements can be acted on.
pub(crate) trait Hands: Source<Error = Failure> {
    /// Does `action` to the element, through the operating system's accessibility API and never
    /// through the keyboard or the mouse.
    fn act(&mut self, element: &Self::Element, action: &Action) -> Result<(), Failure>;
}

/// The time a reading has taken so far, and a way to wait.
pub(crate) trait Clock {
    fn elapsed(&mut self) -> Duration;

    fn wait(&mut self, time: Duration);
}

/// The clock on the wall, from when the reading started.
pub(crate) struct Wall(Instant);

impl Wall {
    pub(crate) fn start() -> Self {
        Self(Instant::now())
    }
}

impl Clock for Wall {
    fn elapsed(&mut self) -> Duration {
        self.0.elapsed()
    }

    fn wait(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// A value as a reading shows it: whole, or its head and tail with what was cut between them.
pub(crate) fn shown(text: Text) -> String {
    match text {
        Text::Whole(text) => text,
        Text::Ends {
            head,
            cut: Some(cut),
            tail,
        } => format!("{head}\n[... {cut} characters cut ...]\n{tail}"),
        Text::Ends {
            head,
            cut: None,
            tail,
        } => format!("{head}\n[... characters cut ...]\n{tail}"),
    }
}

struct Walk<'c, C> {
    left: u32,
    depth: u32,
    until: Duration,
    clock: &'c mut C,
    cut: Vec<Limit>,
}

impl<C: Clock> Walk<'_, C> {
    fn cut(&mut self, limit: Limit) {
        if !self.cut.contains(&limit) {
            self.cut.push(limit);
        }
    }
}

/// Reads the tree under `root` within `budget`, timed by `clock`, and the limits that cut it.
/// A tree that comes back whole but nearly empty, as Chromium gives before it builds its tree
/// for the first reader, is read once more after a short wait, within the same time.
///
/// An element that went away while it was read keeps its place as an empty one, so each element
/// after it stays where the window lists it.
/// When the app does not answer for any element, the reading fails rather than leave the
/// element out, since a tree missing it puts each element after it in the wrong place.
pub(crate) fn read<S: Source<Error = Failure>>(
    source: &mut S,
    root: &S::Element,
    budget: Budget,
    clock: &mut impl Clock,
) -> Result<(Node, Vec<Limit>), Failure> {
    let budget = budget.held();
    let until = Duration::from_millis(u64::from(budget.millis));
    let (node, cut, count) = walk_once(source, root, budget, until, clock)?;
    if count >= NEARLY_EMPTY || !cut.is_empty() || clock.elapsed() + SETTLE >= until {
        return Ok((node, cut));
    }
    clock.wait(SETTLE);
    let (again, cut_again, count_again) = walk_once(source, root, budget, until, clock)?;
    if count_again > count {
        Ok((again, cut_again))
    } else {
        Ok((node, cut))
    }
}

fn walk_once<S: Source<Error = Failure>, C: Clock>(
    source: &mut S,
    root: &S::Element,
    budget: Budget,
    until: Duration,
    clock: &mut C,
) -> Result<(Node, Vec<Limit>, u32), Failure> {
    let mut walk = Walk {
        left: budget.nodes.max(1),
        depth: budget.depth,
        until,
        clock,
        cut: Vec::new(),
    };
    walk.left -= 1;
    let node = visit(source, root, 0, &mut walk)?;
    let count = budget.nodes.max(1) - walk.left;
    Ok((node, walk.cut, count))
}

fn visit<S: Source<Error = Failure>, C: Clock>(
    source: &mut S,
    element: &S::Element,
    depth: u32,
    walk: &mut Walk<'_, C>,
) -> Result<Node, Failure> {
    let mut node = clipped(source.node(element, VALUE)?);
    if depth >= walk.depth {
        if !source.children(element, 1)?.is_empty() {
            walk.cut(Limit::Depth);
        }
        return Ok(node);
    }
    let most = usize::try_from(walk.left).map_or(usize::MAX, |left| left.saturating_add(1));
    for child in &source.children(element, most)? {
        if walk.left == 0 {
            walk.cut(Limit::Nodes);
            break;
        }
        if walk.clock.elapsed() >= walk.until {
            walk.cut(Limit::Time);
            break;
        }
        walk.left -= 1;
        match visit(source, child, depth + 1, walk) {
            Ok(read) => node.children.push(read),
            Err(Failure::Gone) => node.children.push(gone()),
            Err(failure) => return Err(failure),
        }
    }
    Ok(node)
}

fn gone() -> Node {
    Node {
        role: Role::Other,
        name: String::new(),
        value: None,
        states: States::default(),
        children: Vec::new(),
    }
}

fn clipped(mut node: Node) -> Node {
    node.children.clear();
    node.name = head(&node.name, NAME);
    if node.states.secret {
        node.value = None;
    }
    node
}

fn head(text: &str, keep: usize) -> String {
    match text.char_indices().nth(keep) {
        Some((at, _)) => format!("{}[... cut]", &text[..at]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
#[path = "walk.test.rs"]
mod tests;
