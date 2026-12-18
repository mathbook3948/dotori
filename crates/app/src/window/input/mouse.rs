//! Placing the caret and stretching the selection with the mouse.

use gpui::Context;
use gpui::MouseDownEvent;
use gpui::MouseMoveEvent;
use gpui::MouseUpEvent;
use gpui::Pixels;
use gpui::Point;
use gpui::Window;
use gpui::point;

use super::Held;
use super::Lean;
use super::Reach;
use super::ShowCharacterPalette;
use super::TextInput;
use super::caret::paragraph_edge;
use super::caret::word_at;

impl TextInput {
    pub(super) fn on_mouse_down(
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

    pub(super) fn on_mouse_up(
        &mut self,
        _: &MouseUpEvent,
        _window: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.is_selecting = false;
    }

    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let place = self.index_for_mouse_position(event.position);
            self.select_to(place.0, cx);
            self.lean(place);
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

    pub(super) fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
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

    pub(super) fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }
}
