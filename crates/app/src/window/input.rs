//! A text field of one line or several, adapted from gpui's `examples/input.rs`
//! (Apache-2.0, Copyright Zed Industries). Changed: public constructors and text access,
//! a `Submit` action in place of `Quit`, `Save` and `Cancel` actions for the view that holds
//! the field, the project's import style, colors and size taken
//! from the theme and the parent instead of fixed ones, a field that grows with its page,
//! and wrapped lines with a line break
//! on Shift+Enter, moving up and down, scrolling to the cursor, undo and redo, and one keymap
//! per platform that moves, selects and deletes by character, word, row, paragraph and the
//! whole text the way the platform's own text fields do, with a word or paragraph picked by a
//! double or triple click.

use std::ops::Range;
use std::rc::Rc;

use gpui::Action;
use gpui::App;
use gpui::AvailableSpace;
use gpui::Bounds;
use gpui::ClipboardEntry;
use gpui::ClipboardItem;
use gpui::ContentMask;
use gpui::Context;
use gpui::CursorStyle;
use gpui::DummyKeyboardMapper;
use gpui::ElementId;
use gpui::ElementInputHandler;
use gpui::Entity;
use gpui::EntityInputHandler;
use gpui::EventEmitter;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::GlobalElementId;
use gpui::Image;
use gpui::KeyBinding;
use gpui::KeyBindingContextPredicate;
use gpui::LayoutId;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::PaintQuad;
use gpui::Pixels;
use gpui::Point;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Style;
use gpui::Subscription;
use gpui::TextAlign;
use gpui::TextRun;
use gpui::UTF16Selection;
use gpui::UnderlineStyle;
use gpui::Window;
use gpui::WrappedLine;
use gpui::actions;
use gpui::div;
use gpui::fill;
use gpui::point;
use gpui::prelude::*;
use gpui::relative;
use gpui::size;
use gpui::svg;
use unicode_segmentation::UnicodeSegmentation;

use crate::window::line::Elide;
use crate::window::line::fitted;
use crate::window::parts::EYE_ICON;
use crate::window::parts::EYE_OFF_ICON;
use crate::window::parts::tip;
use crate::window::password::PlainKeys;
use crate::window::password::plain_keys;
use crate::window::theme::Theme;
use crate::window::wheel::Wheel;
use crate::window::wheel::scroller;
use crate::words::words;
use gpui::px;

actions!(
    text_input,
    [
        Up,
        Down,
        SelectUp,
        SelectDown,
        SelectAll,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        Submit,
        Save,
        Cancel,
        Newline,
        Undo,
        Redo,
        Kill,
        Yank,
    ]
);

/// How far a key takes the caret: a character as the eye sees it, a word, a row as wrapped on
/// screen, a paragraph up to a line break, or the whole text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unit {
    Grapheme,
    Word,
    Row,
    Paragraph,
    ParagraphOver,
    Text,
}

/// Which way a key takes the caret.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    Back,
    Forward,
}

/// Which row a place at a soft wrap belongs to, as it is both the end of one row and the start
/// of the next. The caret leans up when End, a click or a move up or down put it past the end of
/// the upper row, and down otherwise. A selection starts on the lower row and ends on the upper.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lean {
    Up,
    Down,
}

/// A unit and a way, such as one word back.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Motion(Unit, Reach);

/// Moves the caret by a motion and drops the selection.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = text_input, no_json)]
pub(crate) struct Move(Motion);

/// Stretches the selection by a motion.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = text_input, no_json)]
pub(crate) struct Select(Motion);

/// Takes out the selection, or the text a motion passes over.
#[derive(Clone, PartialEq, Action)]
#[action(namespace = text_input, no_json)]
pub(crate) struct Erase(Motion);

const MAX_ROWS: f32 = 8.;
const DOT: char = '•';
const EYE_ICON_SIZE: f32 = 16.;
const MAX_UNDO: usize = 200;

#[derive(Clone)]
struct Snapshot {
    content: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
}

#[derive(Default)]
struct Held {
    column: Option<Pixels>,
    leaning: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Typing,
    Deleting,
}

/// A text field, of one line or of several.
pub(crate) struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<Shaped>,
    last_bounds: Option<Bounds<Pixels>>,
    shift: Pixels,
    is_selecting: bool,
    multiline: bool,
    grows: bool,
    masked: bool,
    revealed: bool,
    plain_keys: Option<PlainKeys>,
    watching: Vec<Subscription>,
    locked: bool,
    scroll: Wheel<ScrollHandle>,
    followed: Option<(SharedString, usize, Pixels)>,
    held: Held,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    run: Option<(Change, usize)>,
    killed: String,
    pictures: bool,
    elide: Elide,
}

/// A picture the owner pasted into a field that takes pictures, instead of any text that came
/// with it.
pub(crate) struct PastedPicture(pub(crate) Image);

impl EventEmitter<PastedPicture> for TextInput {}

impl TextInput {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            content: self.content.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        }
    }

    fn restore(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        self.content = snapshot.content;
        self.selected_range = snapshot.selected_range;
        self.selection_reversed = snapshot.selection_reversed;
        self.marked_range = None;
        self.held = Held::default();
        self.run = None;
        cx.notify();
    }

    fn record(&mut self, range: &Range<usize>, new_text: &str) {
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

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked || self.marked_range.is_some() {
            return;
        }
        if let Some(before) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(before, cx);
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.locked || self.marked_range.is_some() {
            return;
        }
        if let Some(after) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(after, cx);
        }
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(-1.);
        self.move_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(1.);
        self.move_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(-1.);
        self.select_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let (to, column) = self.vertical(1.);
        self.select_to(to.0, cx);
        self.lean(to);
        self.held.column = column;
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        self.line_break(window, cx);
    }

    /// Takes a line break at the cursor, as Enter does in a field that holds several lines.
    pub(crate) fn line_break(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline && self.marked_range.is_none() {
            self.replace_text_in_range(None, "\n", window, cx);
        }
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

    fn lean_at(&self, offset: usize) -> Lean {
        if self.held.leaning == Some(offset) {
            Lean::Up
        } else {
            Lean::Down
        }
    }

    fn lean(&mut self, (offset, lean): (usize, Lean)) {
        self.held.leaning = (lean == Lean::Up).then_some(offset);
    }

    fn within(&self, index: usize) -> usize {
        let mut index = index.min(self.content.len());
        while !self.content.is_char_boundary(index) {
            index -= 1;
        }
        index
    }

    fn follow(&self, shaped: &Shaped, bounds: Bounds<Pixels>) -> bool {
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

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

    fn moved(&mut self, Move(motion): &Move, _: &mut Window, cx: &mut Context<Self>) {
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

    fn select(&mut self, Select(motion): &Select, _: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            return;
        }
        let to = self.reach(self.cursor_offset(), *motion);
        self.select_to(to.0, cx);
        self.lean(to);
    }

    fn erase(&mut self, Erase(motion): &Erase, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            return;
        }
        self.take_out(*motion, window, cx);
    }

    fn kill(&mut self, _: &Kill, window: &mut Window, cx: &mut Context<Self>) {
        if self.locked || self.composing() {
            return;
        }
        let gone = self.take_out(Motion(Unit::Paragraph, Reach::Forward), window, cx);
        if !gone.is_empty() && !self.masked {
            self.killed = gone;
        }
    }

    fn yank(&mut self, _: &Yank, window: &mut Window, cx: &mut Context<Self>) {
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

    fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.held = Held::default();
        self.selected_range = range;
        self.selection_reversed = false;
        cx.notify()
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.index_for_mouse_position(event.position);
        let at = place.0;
        self.is_selecting = event.click_count == 1;
        match event.click_count {
            2 if self.masked => self.select_range(0..self.content.len(), cx),
            2 => self.select_range(word_at(&self.content, at), cx),
            3.. => self.select_range(
                paragraph_edge(&self.content, at, Reach::Back)
                    ..paragraph_edge(&self.content, at, Reach::Forward),
                cx,
            ),
            _ if event.modifiers.shift => {
                self.select_to(at, cx);
                self.lean(place);
            }
            _ => {
                self.move_to(at, cx);
                self.lean(place);
            }
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_selecting {
            let place = self.index_for_mouse_position(event.position);
            self.select_to(place.0, cx);
            self.lean(place);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let picture = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(picture) if self.pictures => Some(picture.clone()),
            _ => None,
        });
        if let Some(picture) = picture {
            cx.emit(PastedPicture(picture));
            return;
        }
        if let Some(text) = item.text() {
            let text = text.replace("\r\n", "\n");
            let text = if self.multiline {
                text
            } else {
                text.replace('\n', " ")
            };
            self.run = None;
            self.replace_text_in_range(None, &text, window, cx);
            self.run = None;
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.held = Held::default();
        self.selected_range = offset..offset;
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> (usize, Lean) {
        let (Some(bounds), Some(shaped)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return (0, Lean::Down);
        };
        if self.content.is_empty() || position.y < bounds.top() {
            return (0, Lean::Down);
        }
        if position.y > bounds.bottom() {
            return (self.content.len(), Lean::Down);
        }
        let (index, lean) =
            shaped.index(position - bounds.origin + point(self.shift, Pixels::ZERO));
        (self.within(self.hidden(index)), lean)
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.held = Held::default();
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        utf16_to_byte(&self.content, offset)
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }

    /// A field of one line.
    pub(crate) fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle().tab_stop(true),
            content: SharedString::default(),
            placeholder: placeholder.into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            shift: Pixels::ZERO,
            is_selecting: false,
            multiline: false,
            grows: false,
            masked: false,
            revealed: false,
            plain_keys: None,
            watching: Vec::new(),
            locked: false,
            scroll: Wheel::new(),
            followed: None,
            held: Held::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            run: None,
            killed: String::new(),
            pictures: false,
            elide: Elide::End,
        }
    }

    /// Where a field of one line loses letters to "…" while it does not hold the focus and its
    /// text is wider than the field. Holding the focus, it scrolls to the caret instead.
    pub(crate) fn eliding(self, elide: Elide) -> Self {
        Self { elide, ..self }
    }

    /// A field of one line that shows a dot for each character, for a password, with an eye that
    /// shows what was typed while the field holds the focus and some text. It never hands the input method the real
    /// text, nor copies it. Like a browser's password field, it takes what the keys type: while it
    /// holds the focus, the OS input method that composes letters gives way where the OS allows,
    /// and it refuses the letters of a script only an input method writes, such as Hangul, that
    /// still reach it. A dead key's accent still lands.
    pub(crate) fn masked(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            masked: true,
            ..Self::new(placeholder, cx)
        }
    }

    fn keep_plain_keys(&mut self, held: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.masked {
            return;
        }
        if self.watching.is_empty() {
            let focus = self.focus_handle.clone();
            self.watching = vec![
                cx.on_focus(&focus, window, |input, window, cx| {
                    input.keep_plain_keys(true, window, cx)
                }),
                cx.on_blur(&focus, window, |input, window, cx| {
                    input.keep_plain_keys(false, window, cx)
                }),
            ];
        }
        if !held {
            self.plain_keys = None;
        } else if self.plain_keys.is_none() {
            self.plain_keys = plain_keys(window, cx);
        }
    }

    fn refuses(&mut self, text: &str) -> bool {
        if !self.masked || !text.chars().any(written_by_input_method) {
            return false;
        }
        if let Some(marked) = self.marked_range.take() {
            self.content =
                (self.content[..marked.start].to_owned() + &self.content[marked.end..]).into();
            self.selected_range = marked.start..marked.start;
        }
        true
    }

    fn dotted(&self) -> bool {
        self.masked && !self.revealed
    }

    fn shown(&self, index: usize) -> usize {
        if self.dotted() {
            self.content[..index.min(self.content.len())]
                .chars()
                .count()
                * DOT.len_utf8()
        } else {
            index
        }
    }

    fn hidden(&self, shown: usize) -> usize {
        if !self.dotted() {
            return shown;
        }
        self.content
            .char_indices()
            .nth(shown / DOT.len_utf8())
            .map_or(self.content.len(), |(at, _)| at)
    }

    /// A field that grows to several lines as the text wraps, and takes a line break on
    /// Shift+Enter.
    pub(crate) fn multiline(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            multiline: true,
            ..Self::new(placeholder, cx)
        }
    }

    /// A pasted picture is handed on as [`PastedPicture`] rather than dropped.
    pub(crate) fn taking_pictures(self) -> Self {
        Self {
            pictures: true,
            ..self
        }
    }

    pub(crate) fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// A field of several lines that grows with its text without a limit, on a page that
    /// scrolls with `page`, which it scrolls to keep the caret in view.
    pub(crate) fn growing(page: ScrollHandle, cx: &mut Context<Self>) -> Self {
        Self {
            multiline: true,
            grows: true,
            scroll: Wheel::over(page),
            ..Self::new("", cx)
        }
    }

    /// Shows `placeholder` while the field is empty, from now on.
    pub(crate) fn set_placeholder(&mut self, placeholder: SharedString, cx: &mut Context<Self>) {
        if self.placeholder != placeholder {
            self.placeholder = placeholder;
            cx.notify();
        }
    }

    /// Holds the text as it is while `locked`, so neither typing nor pasting changes it.
    pub(crate) fn set_locked(&mut self, locked: bool, cx: &mut Context<Self>) {
        if self.locked != locked {
            self.locked = locked;
            self.marked_range = None;
            cx.notify();
        }
    }

    /// Whether some of the text is selected.
    pub(crate) fn has_selection(&self) -> bool {
        !self.selected_range.is_empty()
    }

    pub(crate) fn text(&self) -> &str {
        &self.content
    }

    pub(crate) fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.reset();
        self.content = SharedString::from(text.to_owned());
        self.selected_range = text.len()..text.len();
        cx.notify();
    }

    /// Puts the caret at the start of the text, with nothing selected.
    pub(crate) fn caret_to_start(&mut self, cx: &mut Context<Self>) {
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.held = Held::default();
        cx.notify();
    }

    /// Whether an input method is still composing text in the field.
    pub(crate) fn composing(&self) -> bool {
        self.marked_range.is_some()
    }

    pub(crate) fn take(&mut self, cx: &mut Context<Self>) -> String {
        let text = self.content.to_string();
        self.reset();
        cx.notify();
        text
    }

    fn reset(&mut self) {
        self.content = "".into();
        self.selected_range = 0..0;
        self.selection_reversed = false;
        self.marked_range = None;
        self.last_layout = None;
        self.last_bounds = None;
        self.is_selecting = false;
        self.undo.clear();
        self.redo.clear();
        self.run = None;
        self.revealed = false;
        self.held = Held::default();
    }

    fn eye(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = Theme::of(window);
        let said = &words().common;
        let (id, icon, tip_words, ink) = if self.revealed {
            ("eye-open", EYE_OFF_ICON, said.hide_typed, theme.text)
        } else {
            ("eye-shut", EYE_ICON, said.show_typed, theme.muted)
        };
        div()
            .id(id)
            .debug_selector(|| String::from("field-eye"))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(window.line_height())
            .rounded_md()
            .cursor_pointer()
            .hover(|eye| eye.bg(theme.bubble))
            .child(svg().path(icon).size(px(EYE_ICON_SIZE)).text_color(ink))
            .tooltip(tip(vec![SharedString::new_static(tip_words)]))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|input, _, window, cx| {
                    cx.stop_propagation();
                    input.revealed = !input.revealed;
                    window.focus(&input.focus_handle);
                    cx.notify();
                }),
            )
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        if self.masked {
            return Some(
                self.content[range]
                    .chars()
                    .flat_map(|c| std::iter::repeat_n(DOT, c.len_utf16()))
                    .collect(),
            );
        }
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.locked || self.refuses(new_text) {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        if self.marked_range.is_some() {
            self.run = Some((Change::Typing, range.start + new_text.len()));
        } else if range.is_empty() && new_text.is_empty() {
            return;
        } else {
            self.record(&range, new_text);
        }
        self.held = Held::default();
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.marked_range.take();
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.locked {
            return;
        }
        if self.refuses(new_text) {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        if self.marked_range.is_none() && !new_text.is_empty() {
            self.record(&range, new_text);
        }
        self.held = Held::default();
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        self.selected_range = new_selected_range_utf16
            .as_ref()
            .map(|range_utf16| {
                let start = utf16_to_byte(new_text, range_utf16.start);
                let end = utf16_to_byte(new_text, range_utf16.end);
                range.start + start..range.start + end
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());

        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let shaped = self.last_layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let start = shaped.position(self.shown(range.start), self.lean_at(range.start));
        let end = if range.is_empty() {
            start
        } else {
            shaped.position(self.shown(range.end), Lean::Up)
        };
        let origin = bounds.origin - point(self.shift, Pixels::ZERO);
        Some(Bounds::from_corners(
            origin + start,
            origin + point(end.x.max(start.x), start.y + shaped.line_height),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let inside = self.last_bounds?.localize(&point)? + gpui::point(self.shift, Pixels::ZERO);
        let shaped = self.last_layout.as_ref()?;
        Some(self.offset_to_utf16(self.within(self.hidden(shaped.index(inside).0))))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

#[derive(Clone)]
struct Shaped {
    lines: Vec<WrappedLine>,
    starts: Vec<usize>,
    line_height: Pixels,
}

impl Shaped {
    fn new(
        text: &SharedString,
        runs: &[TextRun],
        font_size: Pixels,
        wrap: Option<Pixels>,
        line_height: Pixels,
        window: &Window,
    ) -> Self {
        let lines: Vec<WrappedLine> = window
            .text_system()
            .shape_text(text.clone(), font_size, runs, wrap, None)
            .map(|lines| lines.into_vec())
            .unwrap_or_default();
        let mut starts = Vec::with_capacity(lines.len());
        let mut start = 0;
        for line in &lines {
            starts.push(start);
            start += line.len() + 1;
        }
        Self {
            lines,
            starts,
            line_height,
        }
    }

    fn height(&self) -> Pixels {
        self.lines
            .iter()
            .map(|line| line.size(self.line_height).height)
            .fold(Pixels::ZERO, |sum, height| sum + height)
            .max(self.line_height)
    }

    fn position(&self, index: usize, lean: Lean) -> Point<Pixels> {
        let mut top = Pixels::ZERO;
        for (n, line) in self.lines.iter().enumerate() {
            let start = self.starts[n];
            if index <= start + line.len() {
                let local = index.saturating_sub(start);
                let at = line
                    .position_for_index(local, self.line_height)
                    .unwrap_or_else(|| point(line.width(), Pixels::ZERO));
                if lean == Lean::Down && starts_row(line, local) {
                    return point(Pixels::ZERO, top + at.y + self.line_height);
                }
                return point(at.x, top + at.y);
            }
            top += line.size(self.line_height).height;
        }
        point(Pixels::ZERO, top)
    }

    fn index(&self, at: Point<Pixels>) -> (usize, Lean) {
        let mut top = Pixels::ZERO;
        let last = self.lines.len().saturating_sub(1);
        for (n, line) in self.lines.iter().enumerate() {
            let height = line.size(self.line_height).height;
            if at.y < top + height || n == last {
                let inside = point(
                    at.x.max(Pixels::ZERO),
                    (at.y - top).clamp(Pixels::ZERO, height - px(1.)),
                );
                let found = line
                    .closest_index_for_position(inside, self.line_height)
                    .unwrap_or_else(|edge| edge);
                let row = (inside.y / self.line_height).floor();
                let upper = line
                    .position_for_index(found, self.line_height)
                    .is_some_and(|at| at.y / self.line_height == row);
                let lean = if upper && starts_row(line, found) {
                    Lean::Up
                } else {
                    Lean::Down
                };
                return (self.starts[n] + found, lean);
            }
            top += height;
        }
        (0, Lean::Down)
    }

    fn rows(&self, range: &Range<usize>, width: Pixels) -> Vec<Bounds<Pixels>> {
        let from = self.position(range.start, Lean::Down);
        let to = self.position(range.end, Lean::Up);
        let height = self.line_height;
        if from.y == to.y {
            return vec![Bounds::from_corners(from, point(to.x, to.y + height))];
        }
        let mut rows = vec![Bounds::from_corners(from, point(width, from.y + height))];
        if to.y > from.y + height {
            rows.push(Bounds::from_corners(
                point(Pixels::ZERO, from.y + height),
                point(width, to.y),
            ));
        }
        rows.push(Bounds::from_corners(
            point(Pixels::ZERO, to.y),
            point(to.x, to.y + height),
        ));
        rows
    }
}

fn starts_row(line: &WrappedLine, index: usize) -> bool {
    line.wrap_boundaries
        .iter()
        .any(|wrap| line.unwrapped_layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].index == index)
}

struct PrepaintState {
    shaped: Option<Shaped>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    shift: Pixels,
    cut: Option<Shaped>,
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl TextInput {
    fn display(&self, window: &Window) -> (SharedString, Vec<TextRun>, Pixels) {
        let style = window.text_style();
        let theme = Theme::of(window);
        let (text, color) = if self.content.is_empty() {
            (self.placeholder.clone(), theme.muted.into())
        } else if self.dotted() {
            (
                SharedString::from(DOT.to_string().repeat(self.content.chars().count())),
                style.color,
            )
        } else {
            (self.content.clone(), style.color)
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let marked = self
            .marked_range
            .as_ref()
            .map(|marked| self.shown(marked.start)..self.shown(marked.end));
        let runs = match marked.as_ref() {
            Some(marked) => [
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: text.len() - marked.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            None => vec![run],
        };
        (text, runs, style.font_size.to_pixels(window.rem_size()))
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.input.read(cx);
        if !input.multiline {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), ());
        }
        let (text, runs, font_size) = input.display(window);
        let line_height = window.line_height();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let shaped = Shaped::new(&text, &runs, font_size, width, line_height, window);
            size(width.unwrap_or_default(), shaped.height())
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let (text, runs, font_size) = input.display(window);
        let wrap = input.multiline.then_some(bounds.size.width);
        let shaped = Shaped::new(&text, &runs, font_size, wrap, window.line_height(), window);
        let held = input.focus_handle.is_focused(window) && window.is_window_active();
        let cut = match runs.first() {
            Some(run) if !input.multiline && !held => fitted(
                &text,
                run,
                font_size,
                bounds.size.width,
                input.elide,
                window,
            )
            .map(|cut| {
                let run = TextRun {
                    len: cut.len(),
                    ..run.clone()
                };
                Shaped::new(&cut, &[run], font_size, None, window.line_height(), window)
            }),
            _ => None,
        };
        let theme = Theme::of(window);
        let end = input.selected_range.end.min(input.content.len());
        let start = input.selected_range.start.min(end);
        let selected = start..end;
        let cursor = input.cursor_offset();
        let cursor_at = if input.content.is_empty() {
            shaped.position(0, Lean::Down)
        } else {
            shaped.position(input.shown(cursor), input.lean_at(cursor))
        };
        let shift = if input.multiline || cut.is_some() {
            Pixels::ZERO
        } else {
            let room = bounds.size.width - px(2.);
            let widest = shaped
                .lines
                .first()
                .map_or(Pixels::ZERO, |line| line.width());
            let mut shift = input.shift;
            if cursor_at.x - shift > room {
                shift = cursor_at.x - room;
            }
            if cursor_at.x < shift {
                shift = cursor_at.x;
            }
            shift
                .min((widest - room).max(Pixels::ZERO))
                .max(Pixels::ZERO)
        };
        let origin = bounds.origin - point(shift, Pixels::ZERO);
        let (selection, cursor) = if cut.is_some() {
            (Vec::new(), None)
        } else if selected.is_empty() || input.content.is_empty() {
            (
                Vec::new(),
                Some(fill(
                    Bounds::new(origin + cursor_at, size(px(1.5), shaped.line_height)),
                    theme.primary,
                )),
            )
        } else {
            (
                shaped
                    .rows(
                        &(input.shown(selected.start)..input.shown(selected.end)),
                        bounds.size.width,
                    )
                    .into_iter()
                    .map(|row| fill(Bounds::new(origin + row.origin, row.size), theme.selection))
                    .collect(),
                None,
            )
        };
        self.input.update(cx, |input, _| input.shift = shift);
        PrepaintState {
            shaped: Some(shaped),
            cursor,
            selection,
            shift,
            cut,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        let shown = focus_handle.is_focused(window) && window.is_window_active();
        self.input
            .update(cx, |input, cx| input.keep_plain_keys(shown, window, cx));
        let Some(shaped) = prepaint.shaped.take() else {
            return;
        };
        let mask = ContentMask {
            bounds: Bounds::new(
                bounds.origin - point(px(2.), Pixels::ZERO),
                size(bounds.size.width + px(4.), bounds.size.height),
            ),
        };
        window.with_content_mask(Some(mask), |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(selection)
            }
            let mut top = bounds.top();
            for line in &prepaint.cut.as_ref().unwrap_or(&shaped).lines {
                let _ = line.paint(
                    point(bounds.left() - prepaint.shift, top),
                    shaped.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                top += line.size(shaped.line_height).height;
            }
            if shown && let Some(cursor) = prepaint.cursor.take() {
                window.paint_quad(cursor);
            }
        });

        let followed = self.input.update(cx, |input, _cx| {
            let cursor = (
                input.content.clone(),
                input.cursor_offset(),
                bounds.size.width,
            );
            let moved = input.multiline
                && input.followed.as_ref() != Some(&cursor)
                && input.follow(&shaped, bounds);
            if moved {
                input.followed = Some(cursor);
            }
            input.last_layout = Some(shaped);
            input.last_bounds = Some(bounds);
            moved
        });
        if followed {
            window.request_animation_frame();
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let held = self.focus_handle.is_focused(window) && window.is_window_active();
        if self.content.is_empty() || !held {
            self.revealed = false;
        }
        let field = div()
            .flex()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::moved))
            .on_action(cx.listener(Self::select))
            .on_action(cx.listener(Self::erase))
            .on_action(cx.listener(Self::kill))
            .on_action(cx.listener(Self::yank))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .w_full()
            .child(TextElement { input: cx.entity() })
            .when(self.masked && !self.content.is_empty(), |field| {
                field.gap_1().child(self.eye(window, cx))
            });
        if !self.multiline || self.grows {
            return field.into_any_element();
        }
        scroller("field", &self.scroll)
            .w_full()
            .max_h(window.line_height() * MAX_ROWS)
            .child(field)
            .into_any_element()
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn written_by_input_method(c: char) -> bool {
    matches!(
        c,
        '\u{1100}'..='\u{11FF}'
            | '\u{2E80}'..='\u{2FDF}'
            | '\u{3000}'..='\u{31FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{A960}'..='\u{A97F}'
            | '\u{AC00}'..='\u{D7FF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FE30}'..='\u{FE4F}'
            | '\u{FF00}'..='\u{FFEF}'
            | '\u{20000}'..='\u{3FFFF}'
    )
}

fn utf16_to_byte(text: &str, offset: usize) -> usize {
    let mut utf8_offset = 0;
    let mut utf16_count = 0;
    for ch in text.chars() {
        if utf16_count >= offset {
            break;
        }
        utf16_count += ch.len_utf16();
        utf8_offset += ch.len_utf8();
    }
    utf8_offset
}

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

fn word_at(text: &str, at: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .map(|(start, piece)| start..start + piece.len())
        .find(|piece| at < piece.end || piece.end == text.len())
        .unwrap_or(0..0)
}

fn paragraph_edge(text: &str, from: usize, reach: Reach) -> usize {
    match reach {
        Reach::Back => text[..from].rfind('\n').map_or(0, |at| at + 1),
        Reach::Forward => text[from..].find('\n').map_or(text.len(), |at| from + at),
    }
}

/// The keys a platform's text fields answer to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keys {
    Mac,
    Pc,
}

impl Keys {
    pub(crate) const HERE: Keys = if cfg!(target_os = "macos") {
        Keys::Mac
    } else {
        Keys::Pc
    };
}

type Keymap = Vec<(&'static str, Box<dyn Action>)>;

fn motions(keymap: &mut Keymap, keys: &[(&'static str, &'static str, Unit, Reach)]) {
    for &(plain, shifted, unit, reach) in keys {
        keymap.push((plain, Box::new(Move(Motion(unit, reach)))));
        keymap.push((shifted, Box::new(Select(Motion(unit, reach)))));
    }
}

fn erasures(keymap: &mut Keymap, keys: &[(&'static str, Unit, Reach)]) {
    for &(key, unit, reach) in keys {
        keymap.push((key, Box::new(Erase(Motion(unit, reach)))));
    }
}

fn keymap(keys: Keys) -> Keymap {
    use Reach::Back;
    use Reach::Forward;
    use Unit::*;
    let mut keymap: Keymap = vec![
        ("up", Box::new(Up)),
        ("down", Box::new(Down)),
        ("shift-up", Box::new(SelectUp)),
        ("shift-down", Box::new(SelectDown)),
        ("enter", Box::new(Submit)),
        ("shift-enter", Box::new(Newline)),
        ("escape", Box::new(Cancel)),
    ];
    match keys {
        Keys::Mac => {
            motions(
                &mut keymap,
                &[
                    ("left", "shift-left", Grapheme, Back),
                    ("right", "shift-right", Grapheme, Forward),
                    ("alt-left", "alt-shift-left", Word, Back),
                    ("alt-right", "alt-shift-right", Word, Forward),
                    ("cmd-left", "cmd-shift-left", Row, Back),
                    ("cmd-right", "cmd-shift-right", Row, Forward),
                    ("home", "shift-home", Row, Back),
                    ("end", "shift-end", Row, Forward),
                    ("ctrl-a", "ctrl-shift-a", Paragraph, Back),
                    ("ctrl-e", "ctrl-shift-e", Paragraph, Forward),
                    ("alt-up", "alt-shift-up", ParagraphOver, Back),
                    ("alt-down", "alt-shift-down", ParagraphOver, Forward),
                    ("cmd-up", "cmd-shift-up", Text, Back),
                    ("cmd-down", "cmd-shift-down", Text, Forward),
                    ("ctrl-b", "ctrl-shift-b", Grapheme, Back),
                    ("ctrl-f", "ctrl-shift-f", Grapheme, Forward),
                ],
            );
            erasures(
                &mut keymap,
                &[
                    ("backspace", Grapheme, Back),
                    ("shift-backspace", Grapheme, Back),
                    ("ctrl-h", Grapheme, Back),
                    ("delete", Grapheme, Forward),
                    ("ctrl-d", Grapheme, Forward),
                    ("alt-backspace", Word, Back),
                    ("alt-delete", Word, Forward),
                    ("cmd-backspace", Row, Back),
                    ("cmd-delete", Row, Forward),
                ],
            );
            keymap.extend::<Keymap>(vec![
                ("ctrl-p", Box::new(Up)),
                ("ctrl-n", Box::new(Down)),
                ("ctrl-k", Box::new(Kill)),
                ("ctrl-y", Box::new(Yank)),
                ("cmd-a", Box::new(SelectAll)),
                ("cmd-c", Box::new(Copy)),
                ("cmd-x", Box::new(Cut)),
                ("cmd-v", Box::new(Paste)),
                ("cmd-s", Box::new(Save)),
                ("cmd-z", Box::new(Undo)),
                ("cmd-shift-z", Box::new(Redo)),
                ("ctrl-cmd-space", Box::new(ShowCharacterPalette)),
            ]);
        }
        Keys::Pc => {
            motions(
                &mut keymap,
                &[
                    ("left", "shift-left", Grapheme, Back),
                    ("right", "shift-right", Grapheme, Forward),
                    ("ctrl-left", "ctrl-shift-left", Word, Back),
                    ("ctrl-right", "ctrl-shift-right", Word, Forward),
                    ("home", "shift-home", Row, Back),
                    ("end", "shift-end", Row, Forward),
                    ("ctrl-home", "ctrl-shift-home", Text, Back),
                    ("ctrl-end", "ctrl-shift-end", Text, Forward),
                ],
            );
            erasures(
                &mut keymap,
                &[
                    ("backspace", Grapheme, Back),
                    ("shift-backspace", Grapheme, Back),
                    ("delete", Grapheme, Forward),
                    ("ctrl-backspace", Word, Back),
                    ("ctrl-delete", Word, Forward),
                ],
            );
            keymap.extend::<Keymap>(vec![
                ("ctrl-a", Box::new(SelectAll)),
                ("ctrl-c", Box::new(Copy)),
                ("ctrl-insert", Box::new(Copy)),
                ("ctrl-x", Box::new(Cut)),
                ("shift-delete", Box::new(Cut)),
                ("ctrl-v", Box::new(Paste)),
                ("shift-insert", Box::new(Paste)),
                ("ctrl-s", Box::new(Save)),
                ("ctrl-z", Box::new(Undo)),
                ("ctrl-y", Box::new(Redo)),
                ("ctrl-shift-z", Box::new(Redo)),
            ]);
        }
    }
    keymap
}

/// The keys every text field answers on `keys`'s platform, as its own text fields do there.
pub(crate) fn bindings_for(keys: Keys) -> Vec<KeyBinding> {
    let field = KeyBindingContextPredicate::parse("TextInput")
        .ok()
        .map(Rc::new);
    keymap(keys)
        .into_iter()
        .map(|(key, action)| {
            KeyBinding::load(
                key,
                action,
                field.clone(),
                false,
                None,
                &DummyKeyboardMapper,
            )
            .expect("a key the table spells right")
        })
        .collect()
}

/// The keys every text field answers to on this platform.
pub(crate) fn bindings() -> Vec<KeyBinding> {
    bindings_for(Keys::HERE)
}

#[cfg(test)]
#[path = "input.test.rs"]
mod tests;
