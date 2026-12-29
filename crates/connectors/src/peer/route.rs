//! Which PCs this one reaches, and by which of its lines, from the lines each PC says it has. A
//! PC with no line of its own to another still reaches it through any PC between them that
//! passes messages on, so two PCs that cannot link, such as one at work and a laptop away from
//! home, still talk while a third links both.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;

const REMEMBERED: usize = 8192;

/// The lines each other PC said it has, and the messages already taken.
#[derive(Debug, Default)]
pub(crate) struct Routes {
    said: HashMap<String, Said>,
    taken: HashSet<(String, u64)>,
    order: VecDeque<(String, u64)>,
}

#[derive(Debug)]
struct Said {
    seq: u64,
    linked: BTreeSet<String>,
}

/// What a PC said its lines were, numbered so a later word wins over an earlier one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lines {
    pub(crate) pc: String,
    pub(crate) seq: u64,
    pub(crate) linked: BTreeSet<String>,
}

impl Routes {
    /// Takes what a PC said its lines are. Says whether it was news.
    pub(crate) fn heard(&mut self, lines: Lines) -> bool {
        if self
            .said
            .get(&lines.pc)
            .is_some_and(|said| said.seq >= lines.seq)
        {
            return false;
        }
        self.said.insert(
            lines.pc,
            Said {
                seq: lines.seq,
                linked: lines.linked,
            },
        );
        true
    }

    /// Everything the other PCs said, for a PC that just linked.
    pub(crate) fn all(&self) -> Vec<Lines> {
        self.said
            .iter()
            .map(|(pc, said)| Lines {
                pc: pc.clone(),
                seq: said.seq,
                linked: said.linked.clone(),
            })
            .collect()
    }

    /// Whether `pc` said it has a line to `other`.
    pub(crate) fn links(&self, pc: &str, other: &str) -> bool {
        self.said
            .get(pc)
            .is_some_and(|said| said.linked.contains(other))
    }

    /// Each PC reached from `own`, which has a line to each of `lines`, with the line that leads
    /// to it by the fewest PCs between. Two PCs count as linked only once both said so, so a PC
    /// that went away stops counting as soon as the PCs it had lines to say they lost it. A line
    /// whose PC last said it has none to `own` is likely dead without this PC knowing, or so new
    /// that its PC has yet to say so. It leads only where no other line does.
    pub(crate) fn reached(&self, own: &str, lines: &BTreeSet<String>) -> BTreeMap<String, String> {
        let (denied, held): (Vec<&String>, Vec<&String>) = lines
            .iter()
            .filter(|line| *line != own)
            .partition(|line| self.said.contains_key(*line) && !self.links(line, own));
        let mut reached: BTreeMap<String, String> = BTreeMap::new();
        for lines in [held, denied] {
            let mut next: VecDeque<String> = VecDeque::new();
            for line in lines {
                if !reached.contains_key(line) {
                    reached.insert(line.clone(), line.clone());
                    next.push_back(line.clone());
                }
            }
            while let Some(pc) = next.pop_front() {
                let by = reached[&pc].clone();
                let Some(said) = self.said.get(&pc) else {
                    continue;
                };
                for other in &said.linked {
                    if other == own || reached.contains_key(other) || !self.links(other, &pc) {
                        continue;
                    }
                    reached.insert(other.clone(), by.clone());
                    next.push_back(other.clone());
                }
            }
        }
        reached
    }

    /// Notes the message `id` from `pc` as taken. Says whether it is new, so a message that comes
    /// again by another way is taken once.
    pub(crate) fn first_time(&mut self, pc: &str, id: u64) -> bool {
        let taken = (pc.to_owned(), id);
        if !self.taken.insert(taken.clone()) {
            return false;
        }
        self.order.push_back(taken);
        if self.order.len() > REMEMBERED
            && let Some(oldest) = self.order.pop_front()
        {
            self.taken.remove(&oldest);
        }
        true
    }
}

#[cfg(test)]
#[path = "route.test.rs"]
mod tests;
