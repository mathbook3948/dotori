//! Which conversations have lines the owner has not seen. A line of a topic that the default
//! conversation shows too waits there, not on the topic, and is seen in either.

use std::collections::HashMap;

/// How many lines wait to be seen, by the topic they were said in.
#[derive(Debug, Default)]
pub(super) struct Unread(HashMap<Option<String>, Waiting>);

#[derive(Debug, Default)]
struct Waiting {
    in_main: bool,
    only_here: usize,
}

impl Unread {
    /// Adds a line of `topic`. Returns whether a dot may have changed.
    pub(super) fn add(&mut self, topic: Option<&str>, in_main: bool) -> bool {
        let waiting = self.0.entry(topic.map(str::to_owned)).or_default();
        if in_main {
            return !std::mem::replace(&mut waiting.in_main, true);
        }
        waiting.only_here += 1;
        waiting.only_here == 1
    }

    /// Takes the last line of `topic` as one the default conversation shows too. Returns whether
    /// a dot may have changed.
    pub(super) fn shown_in_main(&mut self, topic: Option<&str>) -> bool {
        let Some(waiting) = self
            .0
            .get_mut(&topic.map(str::to_owned))
            .filter(|waiting| waiting.only_here > 0)
        else {
            return false;
        };
        waiting.only_here -= 1;
        waiting.only_here == 0
    }

    /// Clears what the owner sees in `topic`, or in the default conversation. Returns whether a
    /// dot may have changed.
    pub(super) fn seen(&mut self, topic: Option<&str>) -> bool {
        let mut changed = self.0.remove(&topic.map(str::to_owned)).is_some();
        if topic.is_none() {
            for waiting in self.0.values_mut() {
                changed |= std::mem::take(&mut waiting.in_main);
            }
        }
        changed
    }

    /// Whether `topic`, or the default conversation, has a line waiting there.
    pub(super) fn dots(&self, topic: Option<&str>) -> bool {
        self.0
            .get(&topic.map(str::to_owned))
            .is_some_and(|waiting| waiting.only_here > 0)
            || (topic.is_none() && self.0.values().any(|waiting| waiting.in_main))
    }

    /// Drops the lines of topics `known` does not hold.
    pub(super) fn keep(&mut self, known: impl Fn(&str) -> bool) {
        self.0
            .retain(|topic, _| topic.as_deref().is_none_or(&known));
    }
}
