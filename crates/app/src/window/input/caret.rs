//! Moving the caret and the selection by keys, and taking out or yanking text.

use std::ops::Range;

use gpui::Bounds;
use gpui::Context;
use gpui::EntityInputHandler;
use gpui::Pixels;
use gpui::Window;
use gpui::point;
use unicode_segmentation::UnicodeSegmentation;

use super::Down;
use super::Erase;
use super::Held;
use super::Kill;
use super::Lean;
use super::Motion;
use super::Move;
use super::Reach;
use super::Select;
use super::SelectAll;
use super::SelectDown;
use super::SelectUp;
use super::TextInput;
use super::Unit;
use super::Up;
use super::Yank;
use super::element::Shaped;

fn word_edge(text: &str, from: usize, reach: Reach) -> usize {
    let words = text
        .split_word_bound_indices()
        .filter(|(_, piece)| piece.chars().any(char::is_alphanumeric));
    match reach {
        Reach::Back => words
            .rev()
            .find(|(at, _)| *at < from)
            .map_or(0, |(at, _)| at),
        Reach::Forward => words
            .map(|(at, word)| at + word.len())
            .find(|end| *end > from)
            .unwrap_or(text.len()),
    }
}

pub(super) fn word_at(text: &str, at: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .map(|(start, piece)| start..start + piece.len())
        .find(|piece| at < piece.end || piece.end == text.len())
        .unwrap_or(0..0)
}

pub(super) fn paragraph_edge(text: &str, from: usize, reach: Reach) -> usize {
    match reach {
        Reach::Back => text[..from].rfind('\n').map_or(0, |at| at + 1),
        Reach::Forward => text[from..].find('\n').map_or(text.len(), |at| from + at),
    }
}

impl TextInput {
    pub(super) fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(-1.);
        self.move_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    pub(super) fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(1.);
        self.move_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    pub(super) fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(-1.);
        self.select_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    pub(super) fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(1.);
        self.select_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    fn vertical(&self, rows: f32) -> ((usize, Lean), Option<Pixels>) {
        let Some(shaped) = self.last_layout.as_ref() else {
            let cursor = self.cursor_offset();
            return ((cursor, self.lean_at(cursor)), None);
        };
        let cursor = self.cursor_offset();
        let at = shaped.position(self.shown(cursor), self.lean_at(cursor));
        let x = self.held.column.unwrap_or(at.x);
        let y = at.y + shaped.line_height * (rows + 0.5);
        let to = if y < Pixels::ZERO {
            (0, Lean::Down)
        } else if y >= shaped.height() {
            (self.content.len(), Lean::Down)
        } else {
            let (index, lean) = shaped.index(point(x, y));
            (self.within(self.hidden(index)), lean)
        };
        (to, Some(x))
    }

    pub(super) fn lean(&mut self, (offset, lean): (usize, Lean)) {
        self.held.leaning = (lean == Lean::Up).then_some(offset);
    }

    pub(super) fn within(&self, index: usize) -> usize {
        let mut index = index.min(self.content.len());
        while !self.content.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    pub(super) fn follow(&self, shaped: &Shaped, bounds: Bounds<Pixels>) -> bool {
        let view = self.scroll.bounds();
        if view.size.height <= Pixels::ZERO {
            return false;
        }
        let at = self.cursor_offset();
        let cursor = bounds.top() + shaped.position(self.shown(at), self.lean_at(at)).y;
        let mut offset = self.scroll.offset();
        if cursor < view.top() {
            offset.y += view.top() - cursor;
        } else if cursor + shaped.line_height > view.bottom() {
            offset.y -= cursor + shaped.line_height - view.bottom();
        }
        self.scroll.set_offset(offset);
        true
    }

    pub(super) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    pub(super) fn moved(&mut self, Move(motion): &Move, _: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            return;
        }
        let Motion(unit, reach) = *motion;
        let to = if self.selected_range.is_empty() {
            self.reach(self.cursor_offset(), *motion)
        } else {
            let edge = match reach {
                Reach::Back => self.selected_range.start,
                Reach::Forward => self.selected_range.end,
            };
            if unit == Unit::Grapheme {
                (edge, Lean::Down)
            } else {
                self.reach(edge, *motion)
            }
        };
        self.move_to(to.0, cx);
        self.lean(to);
    }

    pub(super) fn select(
        &mut self,
        Select(motion): &Select,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing() {
            return;
        }
        let to = self.reach(self.cursor_offset(), *motion);
        self.select_to(to.0, cx);
        self.lean(to);
    }

    pub(super) fn erase(
        &mut self,
        Erase(motion): &Erase,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing() {
            return;
        }
        self.take_out(*motion, window, cx);
    }

    pub(super) fn kill(&mut self, _: &Kill, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked || self.composing() {
            return;
        }
        let gone = self.take_out(Motion(Unit::Paragraph, Reach::Forward), window, cx);
        if !gone.is_empty() && !self.masked {
            self.killed = gone;
        }
    }

    pub(super) fn yank(&mut self, _: &Yank, window: &mut Window, cx: &mut Context<Self>) {
        if !self.killed.is_empty() && !self.composing() {
            let killed = self.killed.clone();
            self.run = None;
            self.replace_text_in_range(None, &killed, window, cx);
            self.run = None;
        }
    }

    fn take_out(&mut self, motion: Motion, window: &mut Window, cx: &mut Context<Self>) -> String {
        let range = if self.selected_range.is_empty() {
            let at = self.cursor_offset();
            let mut to = self.reach(at, motion).0;
            if to == at {
                to = self.reach(at, Motion(Unit::Grapheme, motion.1)).0;
            }
            at.min(to)..at.max(to)
        } else {
            self.selected_range.clone()
        };
        let gone = self.content[range.clone()].to_owned();
        self.replace_text_in_range(Some(self.range_to_utf16(&range)), "", window, cx);
        gone
    }

    fn reach(&self, from: usize, Motion(unit, reach): Motion) -> (usize, Lean) {
        let to = match (unit, reach) {
            (Unit::Row, _) => return self.row_edge(from, reach),
            (Unit::Grapheme, Reach::Back) => self.previous_boundary(from),
            (Unit::Grapheme, Reach::Forward) => self.next_boundary(from),
            (Unit::Word, _) if self.masked => return self.reach(from, Motion(Unit::Text, reach)),
            (Unit::Word, _) => word_edge(&self.content, from, reach),
            (Unit::Paragraph, _) => paragraph_edge(&self.content, from, reach),
            (Unit::ParagraphOver, _) => {
                let stepped = self.reach(from, Motion(Unit::Grapheme, reach)).0;
                paragraph_edge(&self.content, stepped, reach)
            }
            (Unit::Text, Reach::Back) => 0,
            (Unit::Text, Reach::Forward) => self.content.len(),
        };
        (to, Lean::Down)
    }

    fn row_edge(&self, from: usize, reach: Reach) -> (usize, Lean) {
        let Some(shaped) = self
            .last_layout
            .as_ref()
            .filter(|_| !self.content.is_empty())
        else {
            return (paragraph_edge(&self.content, from, reach), Lean::Down);
        };
        let y = shaped.position(self.shown(from), self.lean_at(from)).y + shaped.line_height * 0.5;
        let x = match reach {
            Reach::Back => Pixels::ZERO,
            Reach::Forward => Pixels::MAX,
        };
        let (edge, lean) = shaped.index(point(x, y));
        (self.within(self.hidden(edge)), lean)
    }

    pub(super) fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.held = Held::default();
        self.selected_range = range;
        self.selection_reversed = false;
        cx.notify()
    }
}
