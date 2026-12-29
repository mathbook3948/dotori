//! The card on which the owner writes what the assistant keeps in one channel, after the
//! instructions it keeps everywhere.

use std::rc::Rc;

use dotori_link::window::FromWindow;
use gpui::Context;
use gpui::Div;
use gpui::Focusable;
use gpui::MouseButton;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::instructions::MAX_LENGTH;
use crate::instructions::Refused;
use crate::window::input::Submit;
use crate::window::modal;
use crate::window::parts::prose;
use crate::window::theme::Theme;
use crate::window::tokens::FIELD_TALL;
use crate::words::words;

use super::ChatView;
use super::LinkState;
use super::Showing;
use super::topic_menu::MD;

/// The channel whose instructions the owner is writing, and what it kept when they began.
pub(super) struct Instructing {
    id: Option<String>,
    name: String,
    before: String,
}

impl ChatView {
    pub(super) fn start_instructing(
        &mut self,
        id: Option<String>,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = match &id {
            None => self.default_instructions.clone(),
            Some(id) => self
                .topics
                .iter()
                .find(|topic| topic.id == *id)
                .map(|topic| topic.instructions.clone())
                .unwrap_or_default(),
        };
        self.shut_drawer(cx);
        self.focus_composer = false;
        self.topic_instructions
            .update(cx, |field, cx| field.set_text(&before, cx));
        window.focus(&self.topic_instructions.focus_handle(cx), cx);
        self.topic_instructing = Some(Instructing { id, name, before });
        cx.notify();
    }

    fn stop_instructing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.topic_instructing = None;
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    fn keep_instructions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.topic_instructions.read(cx).text().trim().to_owned();
        if !matches!(self.link, LinkState::Connected) || written.chars().count() > MAX_LENGTH {
            return;
        }
        let Some(Instructing { id, before, .. }) = &self.topic_instructing else {
            return;
        };
        if written != *before {
            let _ = self.say.send(FromWindow::InstructTopic {
                id: id.clone(),
                instructions: written,
            });
        }
        self.stop_instructing(window, cx);
    }

    pub(super) fn topic_instructions_modal(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let Instructing { name, before, .. } = self
            .topic_instructing
            .as_ref()
            .filter(|_| self.showing == Showing::Chat)?;
        let written = self.topic_instructions.read(cx).text();
        let edited = written != before;
        let too_long = written.trim().chars().count() > MAX_LENGTH;
        let ready = !too_long && matches!(self.link, LinkState::Connected);
        let field = div()
            .id("topic-instructions-field")
            .debug_selector(|| String::from("topic-instructions-field"))
            .pl_3()
            .py_2()
            .min_h(px(FIELD_TALL))
            .rounded(px(MD))
            .bg(theme.canvas)
            .cursor_text()
            .on_action(cx.listener(|view, _: &Submit, window, cx| {
                cx.stop_propagation();
                view.topic_instructions
                    .update(cx, |field, cx| field.line_break(window, cx));
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    window.focus(&view.topic_instructions.focus_handle(cx), cx);
                    cx.stop_propagation();
                }),
            )
            .child(self.topic_instructions.clone());
        let refused = too_long.then(|| {
            div()
                .text_xs()
                .text_color(theme.danger)
                .child(prose(&Refused::TooLong.worded()))
        });
        Some(modal::prompt(
            "topic-instructions",
            (words().chat.topic_instructions)(name),
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(field)
                .children(refused),
            (
                words().chat.cancel,
                edited,
                Rc::new(cx.listener(|view, _, window, cx| view.stop_instructing(window, cx))),
            ),
            (
                words().settings.save,
                ready,
                Rc::new(cx.listener(|view, _, window, cx| view.keep_instructions(window, cx))),
            ),
            &self.topic_instructions_focus,
            theme,
        ))
    }
}
