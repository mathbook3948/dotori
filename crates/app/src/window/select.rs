//! Selecting the words of the conversation with the mouse, as a page lets the owner do, so they
//! can be copied. Every word the chat window draws is a piece with its place in the
//! conversation; a press fixes where the selection starts, a drag moves where it ends, two presses
//! take the word there and three its line, and copying joins the pieces in between the way they
//! were written.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::Bounds;
use gpui::Div;
use gpui::HighlightStyle;
use gpui::Hsla;
use gpui::Pixels;
use gpui::Point;
use gpui::SharedString;
use gpui::StyledText;
use gpui::TextLayout;
use gpui::canvas;
use gpui::div;
use gpui::prelude::*;
use gpui::relative;

use crate::query::Query;
use crate::query::joined;
use crate::window::spaced;

/// What goes between a piece and the one before it when the selection is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Joint {
    /// The same word, as a bold part next to a plain one.
    Joined,
    Space,
    /// The next cell of a table's row, copied as a tab so a pasted row keeps its columns.
    Cell,
    Newline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    line: usize,
    piece: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    key: Key,
    byte: usize,
}

struct Written {
    text: SharedString,
    joint: Joint,
}

struct Piece {
    key: Key,
    text: SharedString,
    layout: TextLayout,
}

#[derive(Default)]
struct State {
    written: BTreeMap<usize, Vec<Written>>,
    shown: Vec<Piece>,
    anchor: Option<Spot>,
    head: Option<Spot>,
    dragging: bool,
    marked: Option<Hsla>,
    sought: Query,
    #[cfg(test)]
    pens: usize,
}

impl State {
    fn ends(&self) -> Option<(Spot, Spot)> {
        let (anchor, head) = (self.anchor?, self.head?);
        (anchor != head).then(|| (anchor.min(head), anchor.max(head)))
    }

    fn marked_in(&self, key: Key, text: &str) -> Option<Range<usize>> {
        let (start, end) = self.ends()?;
        if key < start.key || key > end.key {
            return None;
        }
        let from = if key == start.key {
            text.floor_char_boundary(start.byte)
        } else {
            0
        };
        let to = if key == end.key {
            text.floor_char_boundary(end.byte)
        } else {
            text.len()
        };
        (from < to).then_some(from..to)
    }

    fn spot_at(&self, position: Point<Pixels>, between: bool) -> Option<(Spot, bool)> {
        let mut best: Option<(Pixels, Pixels, &Piece, Bounds<Pixels>)> = None;
        for piece in &self.shown {
            let bounds = piece.layout.bounds();
            let dy = distance(position.y, bounds.top(), bounds.bottom());
            let dx = distance(position.x, bounds.left(), bounds.right());
            if best.is_none_or(|(y, x, _, _)| (dy, dx) < (y, x)) {
                best = Some((dy, dx, piece, bounds));
            }
        }
        let (dy, dx, piece, bounds) = best?;
        let byte = if position.y < bounds.top() || position.x <= bounds.left() {
            0
        } else if position.y > bounds.bottom() || position.x >= bounds.right() {
            piece.text.len()
        } else if between {
            nearest_byte(piece, position)
        } else {
            byte_under(piece, position)
        };
        let on = dy == Pixels::ZERO && dx == Pixels::ZERO;
        Some((
            Spot {
                key: piece.key,
                byte,
            },
            on,
        ))
    }

    fn word_around(&self, at: Spot) -> (Spot, Spot) {
        let Some(line) = self
            .written
            .get(&at.key.line)
            .filter(|line| at.key.piece < line.len())
        else {
            return (at, at);
        };
        let text = |index: usize| line[index].text.as_ref();
        let joined = |index: usize| index > 0 && line[index].joint == Joint::Joined;
        let here = text(at.key.piece);
        let at = Spot {
            byte: here.floor_char_boundary(at.byte),
            ..at
        };
        let kind = match (
            here[at.byte..].chars().next(),
            here[..at.byte].chars().last(),
        ) {
            (Some(char), _) | (None, Some(char)) => Kind::of(char),
            (None, None) => return (at, at),
        };
        let (mut first, mut start) = (at.key.piece, at.byte);
        loop {
            match text(first)[..start].chars().last() {
                Some(char) if Kind::of(char) == kind => start -= char.len_utf8(),
                Some(_) => break,
                None if joined(first) => {
                    first -= 1;
                    start = text(first).len();
                }
                None => break,
            }
        }
        let (mut last, mut end) = (at.key.piece, at.byte);
        loop {
            match text(last)[end..].chars().next() {
                Some(char) if Kind::of(char) == kind => end += char.len_utf8(),
                Some(_) => break,
                None if last + 1 < line.len() && joined(last + 1) => {
                    last += 1;
                    end = 0;
                }
                None => break,
            }
        }
        let spot = |piece, byte| Spot {
            key: Key {
                line: at.key.line,
                piece,
            },
            byte,
        };
        (spot(first, start), spot(last, end))
    }

    fn line_around(&self, at: Spot) -> (Spot, Spot) {
        let Some(line) = self
            .written
            .get(&at.key.line)
            .filter(|line| at.key.piece < line.len())
        else {
            return (at, at);
        };
        let starts = |index: usize| index == 0 || line[index].joint == Joint::Newline;
        let mut first = at.key.piece;
        while !starts(first) {
            first -= 1;
        }
        let mut last = at.key.piece;
        while last + 1 < line.len() && !starts(last + 1) {
            last += 1;
        }
        let spot = |piece, byte| Spot {
            key: Key {
                line: at.key.line,
                piece,
            },
            byte,
        };
        (spot(first, 0), spot(last, line[last].text.len()))
    }

    fn show(&mut self, line: usize, pieces: Vec<Piece>) {
        self.shown.retain(|piece| piece.key.line != line);
        let at = self.shown.partition_point(|piece| piece.key.line < line);
        self.shown.splice(at..at, pieces);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Blank,
    Mark,
}

impl Kind {
    fn of(char: char) -> Self {
        if char.is_alphanumeric() || char == '_' {
            Self::Word
        } else if char.is_whitespace() {
            Self::Blank
        } else {
            Self::Mark
        }
    }
}

fn byte_under(piece: &Piece, position: Point<Pixels>) -> usize {
    match piece.layout.index_for_position(position) {
        Ok(byte) | Err(byte) => byte.min(piece.text.len()),
    }
}

fn nearest_byte(piece: &Piece, position: Point<Pixels>) -> usize {
    let text = piece.text.as_ref();
    let under = byte_under(piece, position);
    let Some(after) = text[under..]
        .chars()
        .next()
        .map(|char| under + char.len_utf8())
    else {
        return under;
    };
    let x = |byte| piece.layout.position_for_index(byte).map(|at| at.x);
    match (x(under), x(after)) {
        (Some(from), Some(to)) if position.x - from > to - position.x => after,
        _ => under,
    }
}

fn distance(at: Pixels, from: Pixels, to: Pixels) -> Pixels {
    if at < from {
        from - at
    } else if at > to {
        at - to
    } else {
        Pixels::ZERO
    }
}

/// The selection of one chat window, shared by what draws the conversation and what takes the
/// mouse. It keeps the words of every line it was handed, so a selection copies lines that have
/// scrolled out of sight, and the places of only the words drawn in the last frame.
#[derive(Clone, Default)]
pub(crate) struct Selection(Rc<RefCell<State>>);

impl Selection {
    /// Starts a frame of the conversation, whose pieces are marked with `marked`.
    pub(crate) fn begin(&self, marked: Hsla) {
        let mut state = self.0.borrow_mut();
        state.shown.clear();
        state.marked = Some(marked);
    }

    /// What draws the pieces of the conversation's line `line`, from its first piece.
    pub(crate) fn pen(&self, line: usize) -> Pen {
        let mut state = self.0.borrow_mut();
        state.written.insert(line, Vec::new());
        #[cfg(test)]
        {
            state.pens += 1;
        }
        drop(state);
        Pen {
            selection: self.clone(),
            line,
            marked: Cell::new(None),
            next: Cell::new(0),
            drawn: Rc::default(),
        }
    }

    /// Forgets every line, for a conversation that starts over.
    pub(crate) fn forget(&self) {
        *self.0.borrow_mut() = State::default();
    }

    /// Marks the words of `query` wherever the conversation has them, until the next press.
    pub(crate) fn seek(&self, query: Query) {
        self.0.borrow_mut().sought = query;
    }

    /// Starts selecting at `position` if a word is there, and says whether one was. The second
    /// press in a row selects the word there and the third its whole line. A press anywhere else
    /// lets the selection go.
    pub(crate) fn press(&self, position: Point<Pixels>, presses: usize) -> bool {
        let mut state = self.0.borrow_mut();
        state.sought = Query::default();
        let pressed = state
            .spot_at(position, presses < 2)
            .filter(|(_, on)| *on)
            .map(|(spot, _)| spot);
        let ends = pressed.map(|spot| match presses {
            0 | 1 => (spot, spot),
            2 => state.word_around(spot),
            _ => state.line_around(spot),
        });
        state.anchor = ends.map(|(start, _)| start);
        state.head = ends.map(|(_, end)| end);
        state.dragging = pressed.is_some() && presses < 2;
        pressed.is_some()
    }

    /// Moves where the selection ends to the word nearest `position`, while the mouse is held.
    /// Says whether the selection changed.
    pub(crate) fn drag(&self, position: Point<Pixels>) -> bool {
        let mut state = self.0.borrow_mut();
        if !state.dragging {
            return false;
        }
        let head = state.spot_at(position, true).map(|(spot, _)| spot);
        let moved = head.is_some() && head != state.head;
        if moved {
            state.head = head;
        }
        moved
    }

    /// Ends the drag; the selection stays.
    pub(crate) fn release(&self) {
        self.0.borrow_mut().dragging = false;
    }

    /// Whether the mouse is selecting now.
    pub(crate) fn dragging(&self) -> bool {
        self.0.borrow().dragging
    }

    /// Whether any word is selected.
    pub(crate) fn holds_words(&self) -> bool {
        self.0.borrow().ends().is_some()
    }

    /// Lets the selection go. Says whether there was one.
    pub(crate) fn clear(&self) -> bool {
        let mut state = self.0.borrow_mut();
        let had = state.ends().is_some();
        state.anchor = None;
        state.head = None;
        state.dragging = false;
        had
    }

    /// The selected words as they were written, or nothing when no word is selected. A line
    /// selected whole that was never drawn is copied as `unseen` gives it.
    pub(crate) fn copied(&self, unseen: impl Fn(usize) -> Option<String>) -> Option<String> {
        let state = self.0.borrow();
        let (start, end) = state.ends()?;
        let mut text = String::new();
        for line in start.key.line..=end.key.line {
            let Some(pieces) = state.written.get(&line) else {
                if let Some(whole) = unseen(line).filter(|_| line != start.key.line) {
                    text.push_str("\n\n");
                    text.push_str(&whole);
                }
                continue;
            };
            for (piece, written) in pieces.iter().enumerate() {
                let key = Key { line, piece };
                let within = written.text.is_empty() && key > start.key && key <= end.key;
                let Some(range) = state
                    .marked_in(key, &written.text)
                    .or(within.then_some(0..0))
                else {
                    continue;
                };
                if key != start.key {
                    text.push_str(match written.joint {
                        _ if piece == 0 => "\n\n",
                        Joint::Joined => "",
                        Joint::Space => " ",
                        Joint::Cell => "\t",
                        Joint::Newline => "\n",
                    });
                }
                text.push_str(&written.text[range]);
            }
        }
        (!text.is_empty()).then_some(text)
    }

    /// Selects every piece of the line `line`, as three presses on it would.
    #[cfg(test)]
    pub(crate) fn press_all(&self, line: usize) {
        let mut state = self.0.borrow_mut();
        let Some(pieces) = state.written.get(&line) else {
            return;
        };
        let end = Spot {
            key: Key {
                line,
                piece: pieces.len().saturating_sub(1),
            },
            byte: pieces.last().map_or(0, |piece| piece.text.len()),
        };
        state.anchor = Some(Spot {
            key: Key { line, piece: 0 },
            byte: 0,
        });
        state.head = Some(end);
    }

    #[cfg(test)]
    pub(crate) fn pieces(&self, line: usize) -> usize {
        self.0.borrow().written.get(&line).map_or(0, Vec::len)
    }

    #[cfg(test)]
    pub(crate) fn pens(&self) -> usize {
        self.0.borrow().pens
    }

    #[cfg(test)]
    pub(crate) fn sought(&self) -> Query {
        self.0.borrow().sought.clone()
    }

    #[cfg(test)]
    pub(crate) fn bounds_of(&self, word: &str) -> Option<Bounds<Pixels>> {
        self.0
            .borrow()
            .shown
            .iter()
            .find(|piece| piece.text.as_ref() == word)
            .map(|piece| piece.layout.bounds())
    }
}

/// Draws the selectable pieces of one line of the conversation, in the order they are read.
pub(crate) struct Pen {
    selection: Selection,
    line: usize,
    marked: Cell<Option<Hsla>>,
    next: Cell<usize>,
    drawn: Rc<RefCell<Vec<Piece>>>,
}

/// Pieces a pen took its place for and has not drawn. The owner can select and copy them all,
/// while only those in sight are ever laid out.
pub(crate) struct Unseen {
    selection: Selection,
    line: usize,
    first: usize,
    texts: Vec<SharedString>,
    marked: Option<Hsla>,
    drawn: Rc<RefCell<Vec<Piece>>>,
}

impl Unseen {
    pub(crate) fn count(&self) -> usize {
        self.texts.len()
    }

    /// The piece `n` of these, to be drawn in this frame.
    pub(crate) fn draw(&self, n: usize) -> StyledText {
        let key = Key {
            line: self.line,
            piece: self.first + n,
        };
        let text = self.texts[n].clone();
        let state = self.selection.0.borrow();
        let marked = state.marked_in(key, &text);
        let color = self.marked.or(state.marked);
        let styled = highlighted(&state, &text, marked, color);
        self.drawn.borrow_mut().push(Piece {
            key,
            text,
            layout: styled.layout().clone(),
        });
        styled
    }
}

fn highlighted(
    state: &State,
    text: &SharedString,
    marked: Option<Range<usize>>,
    color: Option<Hsla>,
) -> StyledText {
    let marks = joined(state.sought.places(text).into_iter().chain(marked));
    StyledText::new(text.clone()).with_highlights(marks.into_iter().filter_map(|range| {
        Some((
            range,
            HighlightStyle {
                background_color: Some(color?),
                ..HighlightStyle::default()
            },
        ))
    }))
}

impl Pen {
    /// Marks the selected words this pen draws with `color` instead of the conversation's,
    /// for words on a fill the conversation's mark would not show on.
    pub(crate) fn mark_with(&self, color: Hsla) {
        self.marked.set(Some(color));
    }

    /// The selection whose words this pen draws.
    pub(crate) fn selection(&self) -> &Selection {
        &self.selection
    }

    /// The conversation's line this pen draws, and which piece of it comes next.
    pub(crate) fn place(&self) -> (usize, usize) {
        (self.line, self.next.get())
    }

    /// A piece of text that `joint` separates from the piece before it. When `spaced`, the row
    /// puts the gap between words after it, and a piece selected through to the next one is
    /// marked over that gap too, so a selection reads as one band and not as words apart.
    pub(crate) fn word(&self, text: impl Into<SharedString>, joint: Joint, spaced: bool) -> Div {
        let text = text.into();
        let key = Key {
            line: self.line,
            piece: self.next.get(),
        };
        self.next.set(key.piece + 1);
        let mut state = self.selection.0.borrow_mut();
        let len = text.len();
        let range = state.marked_in(key, &text);
        let goes_on = state.ends().is_some_and(|(_, end)| end.key > key);
        let through = spaced && goes_on && range == Some(0..len);
        let color = self.marked.get().or(state.marked);
        let styled = if through {
            StyledText::new(text.clone())
        } else {
            highlighted(&state, &text, range, color)
        };
        state.written.entry(self.line).or_default().push(Written {
            text: text.clone(),
            joint,
        });
        self.drawn.borrow_mut().push(Piece {
            key,
            text,
            layout: styled.layout().clone(),
        });
        div().min_w_0().cursor_text().child(styled).when_some(
            color.filter(|_| through),
            |word, color| {
                word.relative().bg(color).child(
                    spaced::space()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(relative(1.))
                        .bg(color),
                )
            },
        )
    }

    /// Takes the place of `pieces`, each with what separates it from the one before it, so they can
    /// be drawn once it is known which of them are in sight.
    pub(crate) fn unseen(&self, pieces: impl IntoIterator<Item = (SharedString, Joint)>) -> Unseen {
        let first = self.next.get();
        let mut state = self.selection.0.borrow_mut();
        let written = state.written.entry(self.line).or_default();
        let texts: Vec<SharedString> = pieces
            .into_iter()
            .map(|(text, joint)| {
                written.push(Written {
                    text: text.clone(),
                    joint,
                });
                text
            })
            .collect();
        self.next.set(first + texts.len());
        Unseen {
            selection: self.selection.clone(),
            line: self.line,
            first,
            texts,
            marked: self.marked.get(),
            drawn: Rc::clone(&self.drawn),
        }
    }

    /// The line's row, whose words the mouse finds once the row is drawn. A row only measured
    /// and never drawn leaves the words of the last frame in place.
    pub(crate) fn seal(self, row: impl IntoElement) -> Div {
        let Self {
            selection,
            line,
            drawn,
            ..
        } = self;
        div().relative().child(row).child(
            canvas(
                move |_, _, _| selection.0.borrow_mut().show(line, drawn.take()),
                |_, _, _, _| {},
            )
            .absolute()
            .size_0(),
        )
    }
}

#[cfg(test)]
#[path = "select.test.rs"]
mod tests;
