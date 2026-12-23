//! The owner's mouse, keys, wheel and typed text, passed on to the page once they take the
//! browser over.

use std::ops::Range;

use dotori_link::screen::ScreenLine;
use gpui::Bounds;
use gpui::Context;
use gpui::EntityInputHandler;
use gpui::KeyDownEvent;
use gpui::Modifiers;
use gpui::MouseButton;
use gpui::Pixels;
use gpui::Point;
use gpui::ScrollDelta;
use gpui::ScrollWheelEvent;
use gpui::UTF16Selection;
use gpui::Window;
use gpui::px;
use serde_json::json;

use super::Mode;
use super::ScreenView;
use super::fitted;

const ENTER: &str = "Enter";

pub(super) fn bits(modifiers: Modifiers) -> i64 {
    i64::from(modifiers.alt)
        | i64::from(modifiers.control) << 1
        | i64::from(modifiers.platform) << 2
        | i64::from(modifiers.shift) << 3
}

/// The DOM key, its Windows key code, and the text it types, for a GPUI key name.
pub(crate) fn dom_key(key: &str) -> Option<(String, i64, Option<String>)> {
    let named = match key {
        "enter" => (ENTER, 13, Some("\r")),
        "tab" => ("Tab", 9, None),
        "escape" => ("Escape", 27, None),
        "backspace" => ("Backspace", 8, None),
        "delete" => ("Delete", 46, None),
        "left" => ("ArrowLeft", 37, None),
        "right" => ("ArrowRight", 39, None),
        "up" => ("ArrowUp", 38, None),
        "down" => ("ArrowDown", 40, None),
        "home" => ("Home", 36, None),
        "end" => ("End", 35, None),
        "pageup" => ("PageUp", 33, None),
        "pagedown" => ("PageDown", 34, None),
        "space" => (" ", 32, Some(" ")),
        _ => {
            let mut chars = key.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else {
                return None;
            };
            let code = i64::from(u32::from(c.to_ascii_uppercase()));
            return Some((c.to_string(), code, Some(c.to_string())));
        }
    };
    Some((named.0.to_owned(), named.1, named.2.map(str::to_owned)))
}

impl EntityInputHandler for ScreenView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composing.then_some(0..0)
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.composing = false;
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if self.mode != Mode::Owner {
            return;
        }
        self.composing = false;
        if text == "\r" || text == "\n" {
            return;
        }
        self.type_text(text);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if self.mode != Mode::Owner {
            return;
        }
        self.composing = !text.is_empty();
        self.say(ScreenLine::Compose.line(json!({ "text": text })));
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(bounds.origin, gpui::size(px(1.), px(20.))))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl ScreenView {
    fn on_page(&self, at: Point<Pixels>) -> Option<(f64, f64)> {
        let shown = fitted(self.area.get(), self.page);
        let x =
            f64::from(f32::from(at.x - shown.origin.x)) / f64::from(f32::from(shown.size.width));
        let y =
            f64::from(f32::from(at.y - shown.origin.y)) / f64::from(f32::from(shown.size.height));
        ((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y))
            .then_some((x * self.page.0, y * self.page.1))
    }

    pub(super) fn mouse(
        &self,
        event: &str,
        at: Point<Pixels>,
        button: MouseButton,
        clicks: usize,
        modifiers: Modifiers,
    ) {
        if self.mode != Mode::Owner {
            return;
        }
        let Some((x, y)) = self.on_page(at) else {
            return;
        };
        let button = match button {
            MouseButton::Right => "right",
            MouseButton::Middle => "middle",
            _ => "left",
        };
        self.say(ScreenLine::Mouse.line(json!({
            "event": event, "x": x, "y": y, "button": button,
            "clicks": clicks, "modifiers": bits(modifiers)
        })));
    }

    fn type_text(&self, text: &str) {
        for line in ScreenLine::texts(text) {
            self.say(line);
        }
    }

    pub(super) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mode != Mode::Owner || self.composing || !self.focus.is_focused(window) {
            return;
        }
        let stroke = &event.keystroke;
        let held = stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform;
        if held && stroke.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                self.type_text(&text);
            }
            cx.stop_propagation();
            return;
        }
        let Some((key, code, typed)) = dom_key(&stroke.key) else {
            return;
        };
        let written = typed.is_some() && key != ENTER;
        if written && !held {
            return;
        }
        let modifiers = bits(stroke.modifiers);
        let text = if held { None } else { typed };
        self.say(ScreenLine::Key.line(json!({ "event": "down", "key": key, "code": code, "text": text.unwrap_or_default(), "modifiers": modifiers })));
        self.say(
            ScreenLine::Key
                .line(json!({ "event": "up", "key": key, "code": code, "modifiers": modifiers })),
        );
        cx.stop_propagation();
    }

    pub(super) fn wheel(
        &mut self,
        event: &ScrollWheelEvent,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if self.mode != Mode::Owner {
            return;
        }
        let Some((x, y)) = self.on_page(event.position) else {
            return;
        };
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(delta) => (delta.x * 40.0, delta.y * 40.0),
        };
        self.say(ScreenLine::Wheel.line(json!({ "x": x, "y": y, "dx": -dx, "dy": -dy })));
    }
}
