//! Undo and redo: snapshots of the text and caret, kept as the owner types.

use std::ops::Range;

use gpui::Context;
use gpui::Window;

use super::Change;
use super::Held;
use super::MAX_UNDO;
use super::Redo;
use super::Snapshot;
use super::TextInput;
use super::Undo;

impl TextInput {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            content: self.content.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        }
    }

    pub(super) fn restore(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.content = snapshot.content;
        self.selected_range = snapshot.selected_range;
        self.selection_reversed = snapshot.selection_reversed;
        self.marked_range = None;
        self.held = Held::default();
        self.run = None;
        cx.notify();
    }

    pub(super) fn record(&mut self, range: &Range<usize>, new_text: &str) {
        let change = if new_text.is_empty() {
            Change::Deleting
        } else {
            Change::Typing
        };
        let word_starts = new_text.starts_with(char::is_whitespace)
            && !self.content[..range.start].ends_with(char::is_whitespace);
        let continues = match (change, self.run) {
            (Change::Typing, Some((Change::Typing, at))) => {
                range.is_empty() && range.start == at && !word_starts
            }
            (Change::Deleting, Some((Change::Deleting, at))) => {
                range.start == at || range.end == at
            }
            _ => false,
        };
        if !continues {
            self.undo.push(self.snapshot());
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.run = Some((change, range.start + new_text.len()));
    }

    pub(super) fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked || self.marked_range.is_some() {
            return;
        }
        if let Some(before) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(before, cx);
        }
    }

    pub(super) fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked || self.marked_range.is_some() {
            return;
        }
        if let Some(after) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(after, cx);
        }
    }
}
