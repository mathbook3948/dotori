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

use gpui::Action;
use gpui::App;
use gpui::Bounds;
use gpui::Context;
use gpui::CursorStyle;
use gpui::EntityInputHandler;
use gpui::EventEmitter;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::Image;
use gpui::MouseButton;
use gpui::Pixels;
use gpui::ScrollHandle;
use gpui::SharedString;
use gpui::Subscription;
use gpui::Window;
use gpui::actions;
use gpui::div;
use gpui::prelude::*;
use gpui::svg;
use unicode_segmentation::UnicodeSegmentation;

use crate::window::compose;
use crate::window::icons::EYE_ICON;
use crate::window::icons::EYE_OFF_ICON;
use crate::window::line::Elide;
use crate::window::parts::tip;
use crate::window::password::PlainKeys;
use crate::window::password::plain_keys;
use crate::window::theme::Theme;
use crate::window::wheel::BAR_TRACK;
use crate::window::wheel::Wheel;
use crate::window::wheel::scroller;
use crate::words::words;
use element::Shaped;
use element::TextElement;
use gpui::px;
use ime::written_by_input_method;

#[cfg(test)]
pub(crate) use keys::Keys;
pub(crate) use keys::bindings;
#[cfg(test)]
pub(crate) use keys::bindings_for;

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

/// Where in the field the words being dictated are, once there are any.
#[derive(Debug, Default)]
pub(crate) struct Dictated(Option<Range<usize>>);

impl TextInput {
    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        self.line_break(window, cx);
    }

    /// Takes a line break at the cursor, as Enter does in a field that holds several lines.
    pub(crate) fn line_break(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.multiline && self.marked_range.is_none() {
            self.replace_text_in_range(None, "\n", window, cx);
        }
    }

    fn lean_at(&self, offset: usize) -> Lean {
        if self.held.leaning == Some(offset) {
            Lean::Up
        } else {
            Lean::Down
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

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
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

    fn follow_focus(&mut self, held: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching.is_empty() {
            let focus = self.focus_handle.clone();
            self.watching = vec![
                cx.on_focus(&focus, window, |input, window, cx| {
                    input.keep_plain_keys(true, window, cx)
                }),
                cx.on_blur(&focus, window, |input, window, cx| {
                    input.settle(window, cx);
                    input.keep_plain_keys(false, window, cx)
                }),
            ];
        }
        self.keep_plain_keys(held, window, cx);
    }

    fn keep_plain_keys(&mut self, held: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.masked {
            return;
        }
        if !held {
            self.plain_keys = None;
        } else if self.plain_keys.is_none() {
            self.plain_keys = plain_keys(window, cx);
        }
    }

    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(marked) = self.marked_range.take() {
            compose::forget(self.content[marked].to_owned(), window, cx);
            cx.notify();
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
    /// Shift+Enter. It keeps room for its scroll bar at its right edge, so what holds it adds no
    /// padding of its own there.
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

    /// Whether the field holds several lines.
    pub(crate) fn is_multiline(&self) -> bool {
        self.multiline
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

    fn place(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        self.held = Held::default();
        self.content =
            (self.content[0..range.start].to_owned() + text + &self.content[range.end..]).into();
        self.selected_range = range.start + text.len()..range.start + text.len();
        self.marked_range.take();
        cx.notify();
    }

    /// Puts what the owner is dictating in place of what `dictated` put before, or of the
    /// selection at first, a space apart from the words around it. All of it is one change to
    /// undo.
    pub(crate) fn put_dictated(
        &mut self,
        dictated: &mut Dictated,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if self.locked || self.composing() || (text.is_empty() && dictated.0.is_none()) {
            return;
        }
        let first = dictated.0.is_none();
        let range = dictated
            .0
            .take()
            .unwrap_or_else(|| self.selected_range.clone());
        let apart = |next: Option<char>| {
            let near = next.is_some_and(|next| !next.is_whitespace());
            if near && !text.is_empty() { " " } else { "" }
        };
        let text = format!(
            "{}{text}{}",
            apart(self.content[..range.start].chars().next_back()),
            apart(self.content[range.end..].chars().next()),
        );
        if first {
            self.run = None;
            self.record(&range, &text);
        }
        let start = range.start;
        self.place(range, &text, cx);
        self.run = None;
        dictated.0 = Some(start..start + text.len());
    }

    /// Takes what `dictated` put back out, as if it had never been said.
    pub(crate) fn take_back(&mut self, dictated: Dictated, cx: &mut Context<Self>) {
        if dictated.0.is_some()
            && let Some(before) = self.undo.pop()
        {
            self.restore(before, cx);
        }
    }

    /// Puts the caret at the start of the text, with nothing selected.
    pub(crate) fn select_whole(&mut self, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx)
    }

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
                    window.focus(&input.focus_handle, cx);
                    cx.notify();
                }),
            )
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
            .child(field.pr(px(BAR_TRACK)))
            .into_any_element()
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

mod caret;
mod clipboard;
mod element;
mod history;
mod ime;
mod keys;
mod mouse;

#[cfg(test)]
#[path = "input.test.rs"]
mod tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "input/typed.test.rs"]
mod typed_tests;
