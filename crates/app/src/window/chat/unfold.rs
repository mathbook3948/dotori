//! What a card shows of a long text: its first rows, with a button that opens all of it in place
//! and folds it back.

use dotori_link::window::ToWindow;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::Pixels;
use gpui::Rgba;
use gpui::SharedString;
use gpui::Stateful;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;

use super::ChatView;
use super::Follow;
use super::HEAD;
use crate::asked;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::CHEVRON_UP_ICON;
use crate::window::long::Face;
use crate::window::long::first_rows;
use crate::window::select::Pen;
use crate::window::theme::Theme;
use crate::words::words;

/// Which long text of the conversation: the line whose card holds it and its name there.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub(super) line: usize,
    pub(super) name: &'a str,
}

impl Place<'_> {
    fn key(self) -> SharedString {
        SharedString::from(format!("{}-{}", self.line, self.name))
    }
}

pub(super) fn face_of(field: &str) -> Face {
    if asked::is_code(field) {
        Face::Code
    } else {
        Face::Prose
    }
}

impl ChatView {
    /// `text`, whole when it is short. A longer one shows its first rows until the owner opens
    /// it.
    pub(super) fn long(
        &self,
        theme: &Theme,
        place: Place<'_>,
        (face, text): (Face, &str),
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = div().min_w_0().flex().flex_col().gap_1p5();
        let Some(first) = first_rows(text) else {
            return shown.child(face.body(text, pen));
        };
        let key = place.key();
        let folded = self.long_open.find(&key, cx);
        let opens = folded.as_ref().is_some_and(|folded| folded.opens());
        let body = match folded {
            Some(folded) => face.unfolding(text, folded.shown(), pen),
            None => face.body(first, pen),
        };
        let hidden = px(if opens { face.hidden(text) } else { 0. });
        let whole = hidden + px(face.folded());
        let toggle = toggle(theme, &key, opens)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                if view.long_open.opens(&key) {
                    view.fold_long(&key, hidden, event.position().y - whole, cx);
                } else {
                    view.wheel.stop();
                    view.follow = Follow::Off;
                    view.long_open.open(key.clone(), (), cx);
                }
                cx.notify();
            }));
        shown.child(body).child(div().flex().child(toggle))
    }

    fn fold_long(&mut self, key: &str, hidden: Pixels, top: Pixels, cx: &mut Context<Self>) {
        if top >= self.feed().bounds().top() + px(HEAD) {
            self.long_open.close(key, cx);
            return;
        }
        self.wheel.stop();
        self.long_open.shut(key);
        self.feed().scroll_by(-hidden);
    }

    /// Keeps what is under the card of the call `id` where it is as the owner's answer folds the
    /// card's long texts, when the card starts over the view. A card that fills the view is
    /// shown from its top instead.
    pub(super) fn hold_under(&self, id: u64) {
        if self.follow != Follow::Off || self.earlier.is_some() || self.decided.contains_key(&id) {
            return;
        }
        let Some(card) = self.lines.iter().position(
            |line| matches!(line.itself(), ToWindow::Ask { id: asked, .. } if *asked == id),
        ) else {
            return;
        };
        let view = self.scroll.bounds();
        let over = self.scroll.top() == card + 1
            && self
                .scroll
                .bounds_for_item(card + 1)
                .is_some_and(|card| card.top() < view.top());
        if !over {
            return;
        }
        match self.scroll.bounds_for_item(card + 2) {
            Some(next) if next.top() < view.bottom() => {
                self.scroll.show_line(card + 1, next.top() - view.top());
            }
            _ => self.scroll.show_line(card, px(HEAD)),
        }
    }

    /// `output` on a fill of its own, as what a command printed.
    pub(super) fn output_box(
        &self,
        theme: &Theme,
        fill: Rgba,
        place: Place<'_>,
        output: &str,
        pen: &Pen,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .debug_selector({
                let key = place.key();
                move || format!("output-{key}")
            })
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(fill)
            .child(self.long(theme, place, (Face::Code, output), pen, cx))
    }
}

fn toggle(theme: &Theme, key: &SharedString, opens: bool) -> Stateful<Div> {
    let id = SharedString::from(format!("long-{key}"));
    let (label, icon) = if opens {
        (words().chat.show_less, CHEVRON_UP_ICON)
    } else {
        (words().chat.show_whole, CHEVRON_ICON)
    };
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .flex()
        .items_center()
        .gap_1()
        .ml(px(-6.))
        .px_1p5()
        .py_0p5()
        .rounded_md()
        .text_xs()
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(|more| more.bg(theme.selection))
        .child(label)
        .child(
            svg()
                .path(icon)
                .flex_none()
                .size(px(12.))
                .text_color(theme.muted),
        )
}
