//! The input method handler: text and ranges in UTF-16, marked text while composing.

use std::ops::Range;

use gpui::Bounds;
use gpui::Context;
use gpui::EntityInputHandler;
use gpui::Pixels;
use gpui::UTF16Selection;
use gpui::Window;
use gpui::point;

use crate::window::compose;

use super::Change;
use super::DOT;
use super::Held;
use super::Lean;
use super::TextInput;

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
        eprintln!("LOG writes {new_text:?} marked {:?} masked {}", self.marked_range, self.masked);
        let late = compose::came_late(new_text, cx);
        if self.locked || self.refuses(new_text) || (late && self.marked_range.is_none()) {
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
        self.place(range, new_text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        eprintln!("LOG marks {new_text:?} marked {:?} masked {}", self.marked_range, self.masked);
        compose::came_late(new_text, cx);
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

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        !self.masked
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

pub(super) fn written_by_input_method(c: char) -> bool {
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

impl TextInput {
    fn offset_from_utf16(&self, offset: usize) -> usize {
        utf16_to_byte(&self.content, offset)
    }

    pub(super) fn offset_to_utf16(&self, offset: usize) -> usize {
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

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }
}
