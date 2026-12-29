//! A modal that floats over the window and waits for the owner: one plain card on a scrim, which
//! the owner allows or turns down. What opens one holds the answers, so this part draws the ask
//! and the ways to answer it.

use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use gpui::AnimationExt;
use gpui::App;
use gpui::ClickEvent;
use gpui::Div;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::SharedString;
use gpui::Window;
use gpui::WindowId;
use gpui::div;
use gpui::prelude::*;

use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::motion::MESSAGE_ENTER;
use crate::window::motion::RISE;
use crate::window::parts::prose;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::FORM;
use gpui::px;

#[cfg(test)]
#[path = "modal.test.rs"]
mod tests;

/// What the owner's answer does, as a listener of the view that opened the modal.
pub(crate) type Answer = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

thread_local! {
    static OPEN: RefCell<Vec<WindowId>> = const { RefCell::new(Vec::new()) };
}

/// Whether a modal is waiting for the owner in `window`. A tooltip that gets occluded after it
/// was asked for is never taken back by GPUI, so the tooltips read this and draw nothing
/// meanwhile. Other windows of the process keep theirs.
pub(crate) fn is_open(window: &Window) -> bool {
    let id = window.window_handle().window_id();
    OPEN.with(|open| open.borrow().contains(&id))
}

struct Waiting {
    window: Cell<Option<WindowId>>,
}

impl Waiting {
    fn drawn_in(&self, window: &Window) {
        if self.window.get().is_none() {
            let id = window.window_handle().window_id();
            self.window.set(Some(id));
            OPEN.with(|open| open.borrow_mut().push(id));
        }
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(id) = self.window.get() {
            OPEN.with(|open| {
                let mut open = open.borrow_mut();
                if let Some(at) = open.iter().position(|shown| *shown == id) {
                    open.swap_remove(at);
                }
            });
        }
    }
}

/// A modal: one card over a scrim, in the owner's way until they answer.
pub(crate) struct Modal {
    title: SharedString,
    lines: Vec<SharedString>,
    decline: Option<(SharedString, Answer)>,
    allow: (SharedString, Answer),
    focus: FocusHandle,
    _waiting: Waiting,
}

impl Modal {
    /// A modal that holds the window's focus while it waits, so its keys answer it and not
    /// what is under it.
    pub(crate) fn new(title: SharedString, allow: (SharedString, Answer), cx: &mut App) -> Self {
        Self {
            title,
            lines: Vec::new(),
            decline: None,
            allow,
            focus: cx.focus_handle(),
            _waiting: Waiting {
                window: Cell::new(None),
            },
        }
    }

    /// A thing the card shows on its own, such as what would be erased.
    pub(crate) fn line(mut self, line: SharedString) -> Self {
        self.lines.push(line);
        self
    }

    /// The quiet button that turns the ask down. A click on the scrim turns it down too.
    pub(crate) fn decline(mut self, decline: (SharedString, Answer)) -> Self {
        self.decline = Some(decline);
        self
    }

    /// Where the modal takes the window's focus.
    pub(crate) fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    pub(crate) fn render(&self, window: &Window, theme: &Theme) -> impl IntoElement + use<> {
        self._waiting.drawn_in(window);
        let (allow_label, allow) = self.allow.clone();
        let decline = self.decline.clone().map(|(label, answer)| {
            div()
                .id("modal-decline")
                .debug_selector(|| "modal-decline".to_owned())
                .px_4()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .bg(theme.bubble)
                .text_color(theme.text)
                .hover(|button| button.bg(theme.selection))
                .child(label)
                .in_tab_order(theme)
                .on_click(move |event, window, cx| answer(event, window, cx))
        });
        let allow = div()
            .id("modal-allow")
            .debug_selector(|| "modal-allow".to_owned())
            .px_4()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .main_button(theme)
            .hover(|button| button.opacity(0.9))
            .child(allow_label)
            .in_tab_order(theme)
            .on_click(move |event, window, cx| allow(event, window, cx));
        let lines = self.lines.iter().map(|line| {
            div()
                .text_sm()
                .line_height(px(21.))
                .text_color(theme.muted)
                .child(prose(line))
        });
        let turn_down = self.decline.clone().map(|(_, answer)| answer);
        let on_out = turn_down.clone();
        let card = div()
            .id("modal-card")
            .debug_selector(|| "modal-card".to_owned())
            .flex()
            .flex_col()
            .gap_2()
            .w(px(FORM))
            .p_5()
            .rounded_xl()
            .card(theme)
            .text_color(theme.text)
            .track_focus(&self.focus)
            .holds_tabs(&self.focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if let Some(answer) = &turn_down {
                        answer(&ClickEvent::default(), window, cx);
                    }
                    cx.stop_propagation();
                }
            })
            .on_mouse_down_out(move |_, window, cx| {
                if let Some(answer) = &on_out {
                    answer(&ClickEvent::default(), window, cx);
                }
            })
            .child(
                div()
                    .text_base()
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .children(lines)
            .child(
                div()
                    .pt_3()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .children(decline)
                    .child(allow),
            );
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("modal-scrim")
                    .debug_selector(|| "modal-scrim".to_owned())
                    .occlude()
                    .absolute()
                    .inset_0()
                    .bg(theme.scrim)
                    .with_animation("modal-scrim", MESSAGE_ENTER.animation(), |scrim, t| {
                        scrim.opacity(t)
                    }),
            )
            .child(
                card.with_animation("modal-card", MESSAGE_ENTER.animation(), |card, t| {
                    card.opacity(t).top(px(RISE * (1. - t)))
                }),
            )
    }
}

impl Focusable for Modal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Renders a centered modal dialog containing `body` (such as a text field) with cancel and
/// submit actions, reusing [`Modal`]'s card, scrim, focus-trap, and enter motion. A click outside
/// the card cancels too, unless `cancel` says that something typed would be lost.
pub(crate) fn prompt(
    id: &'static str,
    title: impl Into<SharedString>,
    body: impl IntoElement,
    cancel: (&'static str, bool, Answer),
    submit: (&'static str, bool, Answer),
    focus: &FocusHandle,
    theme: &Theme,
) -> Div {
    let (cancel_label, loses, on_cancel) = cancel;
    let (submit_label, ready, on_submit) = submit;
    let esc_cancel = on_cancel.clone();
    let out_cancel = on_cancel.clone();
    let cancel_id = SharedString::from(format!("{id}-cancel"));
    let cancel_selector = format!("{id}-cancel");
    let submit_id = SharedString::from(format!("{id}-submit"));
    let submit_selector = format!("{id}-submit");
    let scrim_id = SharedString::from(format!("{id}-scrim"));
    let scrim_selector = format!("{id}-scrim");
    let card_id = SharedString::from(format!("{id}-modal"));
    let card_selector = format!("{id}-modal");
    let cancel_button = div()
        .id(cancel_id)
        .debug_selector(move || cancel_selector.clone())
        .px_4()
        .py_1p5()
        .rounded_md()
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .bg(theme.bubble)
        .text_color(theme.text)
        .hover(|button| button.bg(theme.selection))
        .child(cancel_label)
        .in_tab_order(theme)
        .on_click(move |event, window, cx| on_cancel(event, window, cx));
    let submit_button = div()
        .id(submit_id)
        .debug_selector(move || submit_selector.clone())
        .px_4()
        .py_1p5()
        .rounded_md()
        .font_weight(FontWeight::SEMIBOLD)
        .when(ready, |button| {
            button
                .cursor_pointer()
                .main_button(theme)
                .hover(|button| button.opacity(0.9))
        })
        .when(!ready, |button| {
            button.bg(theme.bubble).text_color(theme.muted)
        })
        .child(submit_label)
        .in_tab_order(theme)
        .on_click(move |event, window, cx| on_submit(event, window, cx));
    let card = div()
        .id(card_id.clone())
        .debug_selector(move || card_selector.clone())
        .flex()
        .flex_col()
        .gap_3()
        .w(px(FORM))
        .p_5()
        .rounded_xl()
        .card(theme)
        .text_color(theme.text)
        .track_focus(focus)
        .holds_tabs(focus)
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" {
                esc_cancel(&ClickEvent::default(), window, cx);
                cx.stop_propagation();
            }
        })
        .when(!loses, |card| {
            card.on_mouse_down_out(move |_, window, cx| {
                out_cancel(&ClickEvent::default(), window, cx);
            })
        })
        .child(
            div()
                .text_base()
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(body)
        .child(
            div()
                .pt_1()
                .flex()
                .justify_end()
                .gap_2()
                .child(cancel_button)
                .child(submit_button),
        );
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id(scrim_id.clone())
                .debug_selector(move || scrim_selector.clone())
                .occlude()
                .absolute()
                .inset_0()
                .bg(theme.scrim)
                .with_animation(scrim_id, MESSAGE_ENTER.animation(), |scrim, t| {
                    scrim.opacity(t)
                }),
        )
        .child(
            card.with_animation(card_id, MESSAGE_ENTER.animation(), |card, t| {
                card.opacity(t).top(px(RISE * (1. - t)))
            }),
        )
}
